/* @ts-self-types="./stm32_periph_wasm.d.ts" */

/**
 * Flat module + block table (driver diagnostics: the driver stashes the
 * block list on the emulator object for coverage probes).
 */
export class TbFlatOut {
    static __wrap(ptr) {
        const obj = Object.create(TbFlatOut.prototype);
        obj.__wbg_ptr = ptr;
        TbFlatOutFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        TbFlatOutFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_tbflatout_free(ptr, 0);
    }
    /**
     * @returns {Uint32Array}
     */
    get blocks() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.__wbg_get_tbflatout_blocks(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @returns {Uint8Array}
     */
    get bytes() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.__wbg_get_tbflatout_bytes(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU8FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 1, 1);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @param {Uint32Array} arg0
     */
    set blocks(arg0) {
        const ptr0 = passArray32ToWasm0(arg0, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.__wbg_set_tbflatout_blocks(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * @param {Uint8Array} arg0
     */
    set bytes(arg0) {
        const ptr0 = passArray8ToWasm0(arg0, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.__wbg_set_tbflatout_bytes(this.__wbg_ptr, ptr0, len0);
    }
}
if (Symbol.dispose) TbFlatOut.prototype[Symbol.dispose] = TbFlatOut.prototype.free;

export class WasmCpu {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        WasmCpuFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_wasmcpu_free(ptr, 0);
    }
    /**
     * CPU2-memory read (private copy when enabled, shared otherwise).
     * @param {number} addr
     * @returns {number}
     */
    cpu2_read32(addr) {
        const ret = wasm.wasmcpu_cpu2_read32(this.__wbg_ptr, addr);
        return ret >>> 0;
    }
    /**
     * Create/reset CPU2 at (pc, sp) — the M0+ reset vector, read by the
     * driver from its image's vector table. Argument order is (pc, sp)
     * to mirror `cpu2_step` naming; the Thumb bit on pc is OR'd in.
     * CPU2 starts M0-strict (see `cpu2_m0_strict`) with exception
     * delivery mirroring CPU1's mode, selecting nvic2/SCB2/SysTick2
     * via its `core_id` (phase 2). Idempotent: a second call resets
     * the existing CPU2.
     * @param {number} pc
     * @param {number} sp
     */
    cpu2_set_pc_sp(pc, sp) {
        wasm.wasmcpu_cpu2_set_pc_sp(this.__wbg_ptr, pc, sp);
    }
    /**
     * Run CPU2 for up to `budget` instructions against the shared
     * memory; returns executed instructions (0 when CPU2 was never
     * created). Sets `current_core()==1` around the slice so NVIC
     * MMIO dispatches to CPU2's view, then restores 0. The run
     * publishes to the shared INSTRUCTION_COUNT itself (Cpu::run), so
     * callers must NOT tick_n the returned count (same rule as step()).
     * @param {number} budget
     * @returns {number}
     */
    cpu2_step(budget) {
        const ret = wasm.wasmcpu_cpu2_step(this.__wbg_ptr, budget);
        return ret >>> 0;
    }
    /**
     * CPU2-memory write (see `cpu2_read32`).
     * @param {number} addr
     * @param {number} v
     */
    cpu2_write32(addr, v) {
        wasm.wasmcpu_cpu2_write32(this.__wbg_ptr, addr, v);
    }
    /**
     * Breakpoints or watchpoints armed (translated-block stand-down
     * predicate for the JS driver; halted is checked separately).
     * @returns {boolean}
     */
    debug_armed() {
        const ret = wasm.wasmcpu_debug_armed(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * @param {number} slot
     * @returns {boolean}
     */
    debug_clear_breakpoint(slot) {
        const ret = wasm.wasmcpu_debug_clear_breakpoint(this.__wbg_ptr, slot);
        return ret !== 0;
    }
    /**
     * @param {number} slot
     * @returns {boolean}
     */
    debug_clear_watchpoint(slot) {
        const ret = wasm.wasmcpu_debug_clear_watchpoint(this.__wbg_ptr, slot);
        return ret !== 0;
    }
    /**
     * Halt the core at the next instruction boundary (the run loop
     * stops before executing the instruction at the live PC; guest
     * registers stay readable). Also drives the DBGMCU halt flag, so
     * freeze-bit clocks actually hold while halted.
     */
    debug_halt() {
        wasm.wasmcpu_debug_halt(this.__wbg_ptr);
    }
    /**
     * @returns {boolean}
     */
    debug_halted() {
        const ret = wasm.wasmcpu_debug_halted(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * Resume execution, stepping over a breakpoint at the resume PC.
     */
    debug_run() {
        wasm.wasmcpu_debug_run(this.__wbg_ptr);
    }
    /**
     * Host breakpoint at `addr` (halfword-exact). Returns the slot id.
     * @param {number} addr
     * @returns {number}
     */
    debug_set_breakpoint(addr) {
        const ret = wasm.wasmcpu_debug_set_breakpoint(this.__wbg_ptr, addr);
        return ret >>> 0;
    }
    /**
     * Watchpoint over `[addr, addr+len)`; kind mask 1=read, 2=write,
     * 3=both (0 maps to both). Returns the slot id.
     * @param {number} kind
     * @param {number} addr
     * @param {number} len
     * @returns {number}
     */
    debug_set_watchpoint(kind, addr, len) {
        const ret = wasm.wasmcpu_debug_set_watchpoint(this.__wbg_ptr, kind, addr, len);
        return ret >>> 0;
    }
    /**
     * Execute exactly one instruction (fusions stand down), stepping
     * over a breakpoint at the current PC. Returns instructions run.
     * @returns {number}
     */
    debug_step() {
        const ret = wasm.wasmcpu_debug_step(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Drain the trip log: flat `[code, addr, pc]` triples (codes in
     * debug_fabric.rs: 1 host-BP, 2 FPB-BP, 3 watch-R, 4 watch-W).
     * @returns {Uint32Array}
     */
    debug_take_trips() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_debug_take_trips(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @returns {number}
     */
    fault_len() {
        const ret = wasm.wasmcpu_fault_len(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Packed fault detail: op1 | op2<<16 | len<<... (see fault_op2/fault_len).
     * @returns {number}
     */
    fault_op1() {
        const ret = wasm.wasmcpu_fault_op1(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    fault_op2() {
        const ret = wasm.wasmcpu_fault_op2(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Fault program counter, or 0xFFFF_FFFF when running clean.
     * @returns {number}
     */
    fault_pc() {
        const ret = wasm.wasmcpu_fault_pc(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Fill a flash range with 0xFF (erase applied by the JS flash driver
     * after `flash_take_erase`; clamped to mapped flash, then completed
     * with `flash_erase_applied`). Debugger/firmware images use `load_firmware`.
     * @param {number} start
     * @param {number} len
     */
    flash_fill_erase(start, len) {
        wasm.wasmcpu_flash_fill_erase(this.__wbg_ptr, start, len);
    }
    /**
     * Program one word into mapped flash with NOR semantics (applied by
     * the JS flash driver after `flash_take_program`; clamped).
     * @param {number} addr
     * @param {number} word
     */
    flash_program_word(addr, word) {
        wasm.wasmcpu_flash_program_word(this.__wbg_ptr, addr, word);
    }
    /**
     * ART-lite buffered/prefetched flash line ids (pc>>4;
     * 0xFFFF_FFFF = none). The TB driver seeds translated modules
     * with these and writes the post-run state back, so TB and
     * interpreter fetches share one ART state machine.
     * @returns {Uint32Array}
     */
    get_art_state() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_get_art_state(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @returns {number}
     */
    get_basepri() {
        const ret = wasm.wasmcpu_get_basepri(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_control() {
        const ret = wasm.wasmcpu_get_control(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_exc_depth() {
        const ret = wasm.wasmcpu_get_exc_depth(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Diagnostic: recent take/chain/return event ring (see `Cpu::dbg_exc_log`).
     * @returns {Uint32Array}
     */
    get_exc_log() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_get_exc_log(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @returns {number}
     */
    get_faultmask() {
        const ret = wasm.wasmcpu_get_faultmask(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Current DP profile state (driver/board wiring readback).
     * @returns {boolean}
     */
    get_fp_dp() {
        const ret = wasm.wasmcpu_get_fp_dp(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * Current CPU2 DP profile state (driver/board wiring readback).
     * Mirrors `get_fp_dp` for CPU1; reports the pending flag before
     * CPU2 creation, the live instance value afterwards.
     * @returns {boolean}
     */
    get_fp_dp2() {
        const ret = wasm.wasmcpu_get_fp_dp2(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * FPSCR (cumulative flags, RMode, FZ/DN).
     * @returns {number}
     */
    get_fpscr() {
        const ret = wasm.wasmcpu_get_fpscr(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Diagnostic: packed last-INVPC record (see `Cpu::invpc_diag`).
     * @returns {number}
     */
    get_invpc_diag() {
        const ret = wasm.wasmcpu_get_invpc_diag(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_ipsr() {
        const ret = wasm.wasmcpu_get_ipsr(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_ipsr_val() {
        const ret = wasm.wasmcpu_get_ipsr_val(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Active IT-block length (0 = no predicated instructions pending).
     * The TB driver only submits it_n==0 stretches (predicated flag
     * semantics live in the interpreter).
     * @returns {number}
     */
    get_it_n() {
        const ret = wasm.wasmcpu_get_it_n(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Diagnostic: live IT-block state packed [n:(idx<<8)|(cond<<12)|(mask<<16)]
     * (arduhunt2 svc-in-IT wedge discrimination; permanent diag export).
     * @returns {number}
     */
    get_it_state() {
        const ret = wasm.wasmcpu_get_it_state(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_msp() {
        const ret = wasm.wasmcpu_get_msp(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_pc() {
        const ret = wasm.wasmcpu_get_pc(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * CPU2's live program counter (Thumb bit set), or 0xFFFF_FFFF
     * when CPU2 was never created. Probes assert each core executes
     * inside its own flash bank (CM7 bank1 / CM4 bank2 on H745).
     * @returns {number}
     */
    get_pc2() {
        const ret = wasm.wasmcpu_get_pc2(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_primask() {
        const ret = wasm.wasmcpu_get_primask(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {number}
     */
    get_psp() {
        const ret = wasm.wasmcpu_get_psp(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {Uint32Array}
     */
    get_regs() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_get_regs(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * CPU2's live register file (r0-r15; empty when never created) —
     * dual-core fault-frame evidence (mirrors `get_regs` for CPU1).
     * @returns {Uint32Array}
     */
    get_regs2() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_get_regs2(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * Bulk snapshot for the miss path (mirrors set_regs_bulk layout).
     * @returns {Uint32Array}
     */
    get_regs_bulk() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_get_regs_bulk(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @returns {number}
     */
    get_sp() {
        const ret = wasm.wasmcpu_get_sp(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Raw S0-S31 file (f32 bits; Dd aliases S(2d)/S(2d+1)). Debugger and
     * driver visibility for the VFPv4-SP unit (nothing else reads these).
     * @returns {Uint32Array}
     */
    get_sregs() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_get_sregs(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * Diagnostic: last fmuv3 trampoline-svc gate snapshot (see
     * `Cpu::dbg_svc_tramp`): [it_n, it_idx, it_cond, it_mask, basepri,
     * svc_group, masked, taken, faulted, svc_prio_byte].
     * @returns {Uint32Array}
     */
    get_svc_tramp_diag() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_get_svc_tramp_diag(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * Diagnostic: tail-chain frame mismatches (see `Cpu::tail_diag`).
     * @returns {number}
     */
    get_tail_diag() {
        const ret = wasm.wasmcpu_get_tail_diag(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Current CPU2 v8M state (pending flag before creation, live
     * instance value afterwards — mirrors `get_fp_dp2`).
     * @returns {boolean}
     */
    get_v8m2() {
        const ret = wasm.wasmcpu_get_v8m2(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * @returns {number}
     */
    get_xpsr() {
        const ret = wasm.wasmcpu_get_xpsr(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Buffer-stability key for translated-block caches (bumped only when
     * a region buffer can move, i.e. load()/map_extra() growth).
     * @returns {number}
     */
    layout_version() {
        const ret = wasm.wasmcpu_layout_version(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Load firmware bytes (writes through flash protection).
     * @param {Uint8Array} data
     * @param {number} base
     */
    load_firmware(data, base) {
        const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.wasmcpu_load_firmware(this.__wbg_ptr, ptr0, len0, base);
    }
    /**
     * Load firmware into CPU2's private memory (creating the clone
     * first when private mode is on; the shared memory otherwise).
     * @param {Uint8Array} data
     * @param {number} base
     */
    load_firmware2(data, base) {
        const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.wasmcpu_load_firmware2(this.__wbg_ptr, ptr0, len0, base);
    }
    /**
     * Explicitly map a zero-filled RAM region (the JS driver's
     * `extra_ram`): unlike load(), this creates the region even
     * inside a peripheral-numbered range (STM32N6 AXI SRAM at
     * 0x62000000..0x63400000 sits in the FSMC window, where load()'s
     * new-region creation is blocked by the never-load-into-MMIO
     * guard). Driver intent is explicit here, so mapped RAM wins
     * over MMIO routing for exactly this span (periph_routed).
     * @param {number} base
     * @param {number} size
     */
    map_extra_ram(base, size) {
        wasm.wasmcpu_map_extra_ram(this.__wbg_ptr, base, size);
    }
    /**
     * Last unmapped-memory access address, or 0xFFFF_FFFF when none.
     * @returns {number}
     */
    mem_fault() {
        const ret = wasm.wasmcpu_mem_fault(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @param {number} addr
     * @param {number} len
     * @returns {Uint8Array}
     */
    mem_read(addr, len) {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_mem_read(retptr, this.__wbg_ptr, addr, len);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU8FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 1, 1);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @param {number} addr
     * @param {Uint8Array} data
     */
    mem_write(addr, data) {
        const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.wasmcpu_mem_write(this.__wbg_ptr, addr, ptr0, len0);
    }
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
     * @param {Uint32Array} pairs
     * @param {Uint8Array} data
     */
    mem_write_multi(pairs, data) {
        const ptr0 = passArray32ToWasm0(pairs, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.wasmcpu_mem_write_multi(this.__wbg_ptr, ptr0, len0, ptr1, len1);
    }
    /**
     * Store sequence counter (see FlatMemory::write_seq): sampled around
     * native chunks so writeless fragments skip mirror invalidation.
     * @returns {bigint}
     */
    mem_write_seq() {
        const ret = wasm.wasmcpu_mem_write_seq(this.__wbg_ptr);
        return BigInt.asUintN(64, ret);
    }
    /**
     * @param {number} sp
     * @param {number} pc
     * @param {number} flash_size
     * @param {number} ram_size
     */
    constructor(sp, pc, flash_size, ram_size) {
        const ret = wasm.wasmcpu_new(sp, pc, flash_size, ram_size);
        this.__wbg_ptr = ret;
        WasmCpuFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * Non-consuming: the core would take an exception at the next
     * instruction boundary (enabled + unmasked + preempting). Translated
     * blocks never touch the NVIC, so the TB driver checks this between
     * runs and lets the interpreter deliver. See Cpu::pending_ready.
     * @returns {boolean}
     */
    pending_exception_ready() {
        const ret = wasm.wasmcpu_pending_exception_ready(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * @param {number} addr
     * @returns {number}
     */
    read32(addr) {
        const ret = wasm.wasmcpu_read32(this.__wbg_ptr, addr);
        return ret >>> 0;
    }
    /**
     * @param {number} addr
     * @returns {number}
     */
    read8(addr) {
        const ret = wasm.wasmcpu_read8(this.__wbg_ptr, addr);
        return ret;
    }
    /**
     * Region table for shared-memory translation: flat [guest_base,
     * buffer_ptr_offset, len] triples (flash first). See
     * FlatMemory::region_offsets.
     * @returns {Uint32Array}
     */
    region_offsets() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_region_offsets(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * @param {number} sp
     * @param {number} pc
     */
    reset_cpu(sp, pc) {
        wasm.wasmcpu_reset_cpu(this.__wbg_ptr, sp, pc);
    }
    /**
     * Boot-alias DATA window below 0x10000 (see FlatMemory::alias_data_low):
     * true (default) on F4/WB, false on H7 (ITCM). The JS driver sets it
     * from the SVD/chip hint at emulator creation.
     * @param {boolean} v
     */
    set_alias_data_low(v) {
        wasm.wasmcpu_set_alias_data_low(this.__wbg_ptr, v);
    }
    /**
     * Boot-alias DATA exclusion bound (default 0x10000; STM32N6
     * ITCM needs 0x40000). See FlatMemory::alias_data_top.
     * @param {number} top
     */
    set_alias_data_top(top) {
        wasm.wasmcpu_set_alias_data_top(this.__wbg_ptr, top);
    }
    /**
     * Restore ART-lite line state after a translated run.
     * @param {number} line
     * @param {number} next
     */
    set_art_state(line, next) {
        wasm.wasmcpu_set_art_state(this.__wbg_ptr, line, next);
    }
    /**
     * Opt-in functional I/D cache model (Cortex-M7 class): when on, the
     * memory path consults line-buffered I/D caches and SCB maintenance
     * (MMIO + cp15) actually cleans/invalidates; DMA paths bypass (no
     * snoop), so missing maintenance reproduces the silicon stale-data
     * failure. Off by default (byte-identical coherent path).
     * @param {boolean} v
     */
    set_caches_enabled(v) {
        wasm.wasmcpu_set_caches_enabled(this.__wbg_ptr, v);
    }
    /**
     * Enable CPU2 private memory (see the `cpu2_private_mem` field).
     * Call before `cpu2_set_pc_sp`; the clone happens there (images
     * must already be loaded into the shared memory). Disabling after
     * creation keeps the existing copy (cpu2_step keeps using it).
     * @param {boolean} v
     */
    set_cpu2_private_mem(v) {
        wasm.wasmcpu_set_cpu2_private_mem(this.__wbg_ptr, v);
    }
    /**
     * Enable/disable inline guest exception delivery (NVIC SysTick, ETH,
     * USART RX, SVC, PendSV...). Off by default (polling-only: pending
     * model IRQs never stop execution).
     * @param {boolean} v
     */
    set_deliver_irqs(v) {
        wasm.wasmcpu_set_deliver_irqs(this.__wbg_ptr, v);
    }
    /**
     * Move the flash window before `load_firmware` (default
     * 0x08000000): STM32N6 XSPI flash @0x80000000 sits inside the
     * FSMC/peripheral range, so without this every loaded byte
     * drops. See FlatMemory::set_flash_base.
     * @param {number} base
     */
    set_flash_base(base) {
        wasm.wasmcpu_set_flash_base(this.__wbg_ptr, base);
    }
    /**
     * Enable the double-precision FPU profile (Cortex-M7 class: DP
     * arithmetic + D16-D31 file, fpv5-d16). Off by default (M4F
     * single-precision profile — DP instructions fault loudly);
     * the H7 board wiring turns it on per chip. Survives `reset`
     * like `m0_strict`.
     * @param {boolean} v
     */
    set_fp_dp(v) {
        wasm.wasmcpu_set_fp_dp(this.__wbg_ptr, v);
    }
    /**
     * Set CPU2's double-precision FPU profile (mirror of
     * `set_m0_strict2` / CPU1's `set_fp_dp`). May be called before
     * `cpu2_set_pc_sp` (applied at creation) or after (applies live).
     * Default false (M4F single-precision profile).
     * @param {boolean} v
     */
    set_fp_dp2(v) {
        wasm.wasmcpu_set_fp_dp2(this.__wbg_ptr, v);
    }
    /**
     * Debugger poke for FPSCR, under the same write mask the guest VMSR
     * uses (NZCVQC + AHP/DN/FZ/RMode + enables/flags; STRIDE/LEN/reserved
     * stay zero).
     * @param {number} v
     */
    set_fpscr(v) {
        wasm.wasmcpu_set_fpscr(this.__wbg_ptr, v);
    }
    /**
     * STM32F7 ITCM flash alias at [0x0020_0000, +flash.len()) (see
     * FlatMemory::itcm_flash_alias): the JS driver sets it from the
     * stm32f7 chip hint at emulator creation.
     * @param {boolean} v
     */
    set_itcm_flash_alias(v) {
        wasm.wasmcpu_set_itcm_flash_alias(this.__wbg_ptr, v);
    }
    /**
     * @param {boolean} v
     */
    set_m0_strict(v) {
        wasm.wasmcpu_set_m0_strict(this.__wbg_ptr, v);
    }
    /**
     * Set CPU2's M0-strict mode (independent of CPU1's `set_m0_strict`).
     * May be called before `cpu2_set_pc_sp` (the value is applied at
     * creation) or after (applies live). Default true.
     * @param {boolean} v
     */
    set_m0_strict2(v) {
        wasm.wasmcpu_set_m0_strict2(this.__wbg_ptr, v);
    }
    /**
     * Cortex-M3 strict mode (ARMv7-M base profile: no VFP, no
     * TBB/TBH, no DSP-extension multiplies; decoder faults take the
     * UsageFault ladder). Default false (M4F profile). Survives
     * `reset` like `m0_strict`; CPU1 only, mirroring `set_m0_strict`.
     * @param {boolean} v
     */
    set_m3_strict(v) {
        wasm.wasmcpu_set_m3_strict(this.__wbg_ptr, v);
    }
    /**
     * Write PC (TB-driver fallthrough advance; Thumb bit preserved).
     * @param {number} v
     */
    set_pc(v) {
        wasm.wasmcpu_set_pc(this.__wbg_ptr, v);
    }
    /**
     * Write one low register (r0-r12 only; r13-r15 via reset_cpu).
     * TB-driver sync-back for translated blocks (their subset provably
     * touches nothing else — see tb_xlate). Covers r0-r12 + lr; SP/PC
     * go through reset_cpu/set_pc (the translator never writes them).
     * @param {number} i
     * @param {number} v
     */
    set_reg(i, v) {
        wasm.wasmcpu_set_reg(this.__wbg_ptr, i, v);
    }
    /**
     * Bulk TB-driver sync-back: r0-r12 + lr + xpsr in ONE call (15
     * per-reg crossings dominate the translated-run fixed cost).
     * Layout: [r0..r12, lr, xpsr] (15 entries; short slices set what
     * fits, SP/PC untouched — the translator never writes them).
     * @param {Uint32Array} v
     */
    set_regs_bulk(v) {
        const ptr0 = passArray32ToWasm0(v, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.wasmcpu_set_regs_bulk(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * SecureOnly tier (S3): the Security Extension is present and the
     * PE stays Secure — SAU storage feeds `TT`'s security half and
     * EXC_RETURN carries S/ES; nothing is enforced (no SecureFault,
     * which is the S4 full-TrustZone tier). Implies being an ARMv8-M
     * part (pair with `set_v8m(true)`); only consulted inside the v8m
     * paths. Also latches the model-side SAU gate (system atomic).
     * CPU1 only, mirroring `set_v8m`.
     * @param {boolean} v
     */
    set_secure_only(v) {
        wasm.wasmcpu_set_secure_only(this.__wbg_ptr, v);
    }
    /**
     * Write the live SP (r13). Needed by the flat translator, whose
     * PUSH/POP decomposition moves SP inside a translated run; the
     * interpreter re-syncs the MSP/PSP bank on its next dispatch.
     * @param {number} v
     */
    set_sp(v) {
        wasm.wasmcpu_set_sp(this.__wbg_ptr, v);
    }
    /**
     * Debugger poke for one S register (out of range is ignored).
     * @param {number} i
     * @param {number} v
     */
    set_sreg(i, v) {
        wasm.wasmcpu_set_sreg(this.__wbg_ptr, i, v);
    }
    /**
     * TB-active fusion gate: while translated blocks are enabled, the
     * interpreter's stack-counter fusion stands down so chunk-end PCs
     * land on loop boundaries where TB submits engage (see cpu::TB_ACTIVE).
     * @param {boolean} v
     */
    set_tb_active(v) {
        wasm.wasmcpu_set_tb_active(this.__wbg_ptr, v);
    }
    /**
     * TrustZone present (S4): full dual-state Security Extension —
     * banked registers, SAU/IDAU attribution enforcement, SecureFault,
     * SG/BXNS/BLXNS/FNC_RETURN, callee-saved frames, ITNS/PRIS/
     * BFHFNMINS. Implies ARMv8-M (pair with `set_v8m(true)`). CPU1 only.
     * Also latches the model-side tz gate (system atomic).
     * @param {boolean} v
     */
    set_tz(v) {
        wasm.wasmcpu_set_tz(this.__wbg_ptr, v);
    }
    /**
     * GTZC TZEN option-bit state (RM0456 §5.4.6): true (default) is
     * the TF-M target — MPCBB SEC/PRIV reset to all-set and the
     * security half of the §5.4.2 judge live; false clears the
     * MPCBB reset fill (direct-NS demo lane: privilege half only).
     * Re-seeds the MPCBB fills when called after init_svd.
     * @param {boolean} v
     */
    set_tzen(v) {
        wasm.wasmcpu_set_tzen(this.__wbg_ptr, v);
    }
    /**
     * Cortex-M33 (ARMv8-M Mainline, NS subset) mode: SG/TT/TTT,
     * LDAx/STLx (+exclusive forms), MSPLIM/PSPLIM + STKOF, v8-M
     * EXC_RETURN format. Default false (ARMv7-M profile). Survives
     * `reset` like `m3_strict`; CPU1 only, mirroring `set_m3_strict`.
     * Also latches the SCB CCR RES1 composition (system atomic).
     * @param {boolean} v
     */
    set_v8m(v) {
        wasm.wasmcpu_set_v8m(this.__wbg_ptr, v);
    }
    /**
     * Set CPU2's ARMv8-M mode (mirror of `set_v8m` / `set_fp_dp2`).
     * May be called before `cpu2_set_pc_sp` (applied at creation) or
     * after (applies live). Default false.
     * @param {boolean} v
     */
    set_v8m2(v) {
        wasm.wasmcpu_set_v8m2(this.__wbg_ptr, v);
    }
    /**
     * Write xPSR (TB-driver sync-back; translated flag writes are exact).
     * @param {number} v
     */
    set_xpsr(v) {
        wasm.wasmcpu_set_xpsr(this.__wbg_ptr, v);
    }
    /**
     * True while halted in WFI/WFE (low-power). The driver advances virtual
     * time and calls `wake()` once an interrupt is pending.
     * @returns {boolean}
     */
    sleeping() {
        const ret = wasm.wasmcpu_sleeping(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * @param {number} budget
     * @returns {number}
     */
    step(budget) {
        const ret = wasm.wasmcpu_step(this.__wbg_ptr, budget);
        return ret >>> 0;
    }
    /**
     * AP read for the selected AP (DP SELECT APSEL). Only AP0 exists:
     * bank 0 CSW(0x00)/TAR(0x04)/DRW(0x08)/BASE(0xF8)/IDR(0xFC); DRW
     * reads guest memory at TAR (32-bit, CSW AddrInc single steps
     * TAR by 4) and mirrors into DP RDBUFF like every AP read. Other
     * APs/banks read 0 (no AP fabric — documented subset).
     * @param {number} bank
     * @param {number} reg
     * @returns {number}
     */
    swd_ap_read(bank, reg) {
        const ret = wasm.wasmcpu_swd_ap_read(this.__wbg_ptr, bank, reg);
        return ret >>> 0;
    }
    /**
     * AP write (subset mirror of `swd_ap_read`; DRW writes guest
     * memory at TAR with the same AddrInc rule).
     * @param {number} bank
     * @param {number} reg
     * @param {number} v
     */
    swd_ap_write(bank, reg, v) {
        wasm.wasmcpu_swd_ap_write(this.__wbg_ptr, bank, reg, v);
    }
    /**
     * DP register read (byte offset: 0x00 DPIDR (= live DBGMCU
     * IDCODE), 0x04 ABORT, 0x08 CTRL/STAT, 0x0C RDBUFF, 0x10 SELECT
     * readback — see debug_fabric::dp_read).
     * @param {number} addr
     * @returns {number}
     */
    swd_dp_read(addr) {
        const ret = wasm.wasmcpu_swd_dp_read(this.__wbg_ptr, addr);
        return ret >>> 0;
    }
    /**
     * @param {number} addr
     * @param {number} v
     */
    swd_dp_write(addr, v) {
        wasm.wasmcpu_swd_dp_write(this.__wbg_ptr, addr, v);
    }
    /**
     * DCRSR-style core register write (0-12, 13 SP, 14 LR, 15 PC,
     * 16 xPSR). Like silicon, writes land only while the core is
     * halted; returns true when applied.
     * @param {number} idx
     * @param {number} v
     * @returns {boolean}
     */
    swd_reg_write(idx, v) {
        const ret = wasm.wasmcpu_swd_reg_write(this.__wbg_ptr, idx, v);
        return ret !== 0;
    }
    /**
     * Stored DP SELECT word (host convenience; silicon reads RDBUFF
     * at the SELECT address instead).
     * @returns {number}
     */
    swd_select() {
        const ret = wasm.wasmcpu_swd_select(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * @returns {Uint32Array}
     */
    take_trace() {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            wasm.wasmcpu_take_trace(retptr, this.__wbg_ptr);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v1 = getArrayU32FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 4, 4);
            return v1;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * Generalized latch snapshot (§332): earliest-due periodic source
     * (SysTick/TIM) would deliver if it pended now.
     * @returns {boolean}
     */
    tb_due_deliverable() {
        const ret = wasm.wasmcpu_tb_due_deliverable(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * TB latch delivery snapshot: would SysTick deliver if due right
     * now (armed + TICKINT + unmasked + priority beats current)?
     * The driver seeds this + systick_next_delta() into TB module
     * globals at run entry; in-module latch checks exit kind-4
     * exactly at the tick boundary when set (Wall 1, §320).
     * @returns {boolean}
     */
    tb_systick_deliverable() {
        const ret = wasm.wasmcpu_tb_systick_deliverable(this.__wbg_ptr);
        return ret !== 0;
    }
    /**
     * Leaf-inline translation (driver methods): peek every BL target
     * in the submitted window (plus its tail target, one level) from
     * live memory via peek16 (side-effect-free) and translate with
     * validated leaves expanded inline — the Arduino delay() shape
     * (BL yield / BL getCurrentMillis inside a counted loop). The
     * pure free-fn forms (bindings.tb_translate_*) stay leaf-blind
     * for the synthetic test harnesses.
     * @param {Uint16Array} ops
     * @param {Uint32Array} segs
     * @param {number} base_pc
     * @param {number} entry_pc
     * @param {boolean} direct
     * @returns {Uint8Array}
     */
    tb_translate_leaf(ops, segs, base_pc, entry_pc, direct) {
        try {
            const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
            const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
            const len0 = WASM_VECTOR_LEN;
            const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
            const len1 = WASM_VECTOR_LEN;
            wasm.wasmcpu_tb_translate_leaf(retptr, this.__wbg_ptr, ptr0, len0, ptr1, len1, base_pc, entry_pc, direct);
            var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
            var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
            var v3 = getArrayU8FromWasm0(r0, r1).slice();
            wasm.__wbindgen_export(r0, r1 * 1, 1);
            return v3;
        } finally {
            wasm.__wbindgen_add_to_stack_pointer(16);
        }
    }
    /**
     * Packed region shape for tb_translate_leaf (bit0 = is_loop,
     * exit_off << 1). Must agree with tb_translate_leaf (same peek).
     * @param {Uint16Array} ops
     * @param {Uint32Array} segs
     * @param {number} base_pc
     * @param {number} entry_pc
     * @param {boolean} direct
     * @returns {number}
     */
    tb_translate_leaf_meta(ops, segs, base_pc, entry_pc, direct) {
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        const ret = wasm.wasmcpu_tb_translate_leaf_meta(this.__wbg_ptr, ptr0, len0, ptr1, len1, base_pc, entry_pc, direct);
        return ret >>> 0;
    }
    /**
     * PC-trace control for differential debugging (see cpu::trace_*).
     */
    trace_start() {
        wasm.wasmcpu_trace_start(this.__wbg_ptr);
    }
    trace_stop() {
        wasm.wasmcpu_trace_stop(this.__wbg_ptr);
    }
    wake() {
        wasm.wasmcpu_wake(this.__wbg_ptr);
    }
    /**
     * @param {number} addr
     * @param {number} v
     */
    write32(addr, v) {
        wasm.wasmcpu_write32(this.__wbg_ptr, addr, v);
    }
    /**
     * @param {number} addr
     * @param {number} v
     */
    write8(addr, v) {
        wasm.wasmcpu_write8(this.__wbg_ptr, addr, v);
    }
}
if (Symbol.dispose) WasmCpu.prototype[Symbol.dispose] = WasmCpu.prototype.free;

/**
 * Remove a channel override, reverting it to the synthetic default.
 * @param {string} peripheral
 * @param {number} channel
 */
export function adc_clear_channel_value(peripheral, channel) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.adc_clear_channel_value(ptr0, len0, channel);
}

/**
 * Whether the last ADC CDR read returned a latched simultaneous pair
 * (dual regular-simultaneous mode with both sides conversion-ready).
 * Harness scope probe for dual-mode simultaneity.
 * @returns {boolean}
 */
export function adc_dual_latched() {
    const ret = wasm.adc_dual_latched();
    return ret !== 0;
}

/**
 * Force an ADC channel's next conversion(s) to return `value` (clamped to
 * 12-bit) instead of the synthetic temp/vref/vbat/random default. Unlike
 * spi_tap/i2c_register_slave this can be called any time, including after
 * init() — it's a global override table, not per-instance device wiring
 * (see docs/components.md).
 * @param {string} peripheral
 * @param {number} channel
 * @param {number} value
 */
export function adc_set_channel_value(peripheral, channel, value) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.adc_set_channel_value(ptr0, len0, channel, value);
}

/**
 * Drain ADC samples staged by EOC-triggered DMA requests (CR2 DMA bit).
 * Each entry is one 12-bit conversion result, oldest first; empty when no
 * conversion with DMA enabled has completed since the last drain. The JS
 * DMA driver calls this after servicing a DMA stream aimed at an ADC DR.
 * @returns {Uint16Array}
 */
export function adc_take_dma() {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.adc_take_dma(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU16FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 2, 2);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @param {string} peripheral
 * @param {number} address
 * @param {Uint8Array} data
 */
export function add_i2c_eeprom(peripheral, address, data) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.add_i2c_eeprom(ptr0, len0, address, ptr1, len1);
}

/**
 * Register a software SPI device. Must be called before init().
 * @param {string} name
 * @param {string | null | undefined} cs
 * @param {string} clk
 * @param {string} miso
 * @param {string} mosi
 */
export function add_software_spi(name, cs, clk, miso, mosi) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    var ptr1 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len1 = WASM_VECTOR_LEN;
    const ptr2 = passStringToWasm0(clk, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len2 = WASM_VECTOR_LEN;
    const ptr3 = passStringToWasm0(miso, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len3 = WASM_VECTOR_LEN;
    const ptr4 = passStringToWasm0(mosi, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len4 = WASM_VECTOR_LEN;
    wasm.add_software_spi(ptr0, len0, ptr1, len1, ptr2, len2, ptr3, len3, ptr4, len4);
}

/**
 * Add an SPI flash device. Must be called before init().
 * @param {string} peripheral
 * @param {number} jedec_id
 * @param {Uint8Array} data
 * @param {string | null} [cs]
 */
export function add_spi_flash(peripheral, jedec_id, data, cs) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    var ptr2 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len2 = WASM_VECTOR_LEN;
    wasm.add_spi_flash(ptr0, len0, jedec_id, ptr1, len1, ptr2, len2);
}

/**
 * Add an FM25V RAMTRON FRAM peer with an explicit part profile:
 * `addr_len` address bytes per READ/WRITE (2 for FM25V02-class, 3 for
 * FM25V10-class) and the 9 RDID data bytes clocked after cmd 0x9F
 * (bytes [7..8] are the capacity/part match key table drivers check —
 * FM25V02A: [.., 0xC2, 0x22, 0x08]). `init` seeds the flat image
 * (pass 0xFF-filled for erased FRAM). Must be called before init().
 * @param {string} peripheral
 * @param {string | null | undefined} cs
 * @param {number} size
 * @param {Uint8Array} init
 * @param {number} addr_len
 * @param {Uint8Array} rdid
 */
export function add_spi_ramtron(peripheral, cs, size, init, addr_len, rdid) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    var ptr1 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len1 = WASM_VECTOR_LEN;
    const ptr2 = passArray8ToWasm0(init, wasm.__wbindgen_export2);
    const len2 = WASM_VECTOR_LEN;
    const ptr3 = passArray8ToWasm0(rdid, wasm.__wbindgen_export2);
    const len3 = WASM_VECTOR_LEN;
    wasm.add_spi_ramtron(ptr0, len0, ptr1, len1, size, ptr2, len2, addr_len, ptr3, len3);
}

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
 * @param {string} peripheral
 * @param {string | null | undefined} cs
 * @param {number} size
 * @param {Uint8Array} init
 * @param {number} status
 * @param {number} framing
 */
export function add_spi_regfile(peripheral, cs, size, init, status, framing) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    var ptr1 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len1 = WASM_VECTOR_LEN;
    const ptr2 = passArray8ToWasm0(init, wasm.__wbindgen_export2);
    const len2 = WASM_VECTOR_LEN;
    wasm.add_spi_regfile(ptr0, len0, ptr1, len1, size, ptr2, len2, status, framing);
}

/**
 * Like `add_spi_regfile`, plus a per-register read-only mask
 * (`ro_mask[i] != 0` = writes to register i are ignored). Parts
 * whose status bits share an address the guest writes (MAX7456
 * VM0/VP) need seeded RO bits to survive the guest's own writes.
 * @param {string} peripheral
 * @param {string | null | undefined} cs
 * @param {number} size
 * @param {Uint8Array} init
 * @param {number} status
 * @param {number} framing
 * @param {Uint8Array} ro_mask
 */
export function add_spi_regfile_masked(peripheral, cs, size, init, status, framing, ro_mask) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    var ptr1 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len1 = WASM_VECTOR_LEN;
    const ptr2 = passArray8ToWasm0(init, wasm.__wbindgen_export2);
    const len2 = WASM_VECTOR_LEN;
    const ptr3 = passArray8ToWasm0(ro_mask, wasm.__wbindgen_export2);
    const len3 = WASM_VECTOR_LEN;
    wasm.add_spi_regfile_masked(ptr0, len0, ptr1, len1, size, ptr2, len2, status, framing, ptr3, len3);
}

/**
 * Add an SD card in SPI mode (synchronous model-side protocol engine).
 * Must be called before init(). `blocks` = 512-byte blocks (erased 0xFF);
 * the card answers CMD0/8/55/41/58/16/13/9/10/17/18/24 synchronously per
 * byte, so CMD17 block reads land in the same transfer (the JS tap
 * round-trip is structurally one transfer late — see sd_card.rs).
 * `cs` optionally names the GPIO chip-select ("PA4").
 * @param {string} peripheral
 * @param {number} blocks
 * @param {string | null} [cs]
 */
export function add_spi_sd_card(peripheral, blocks, cs) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    var ptr1 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len1 = WASM_VECTOR_LEN;
    wasm.add_spi_sd_card(ptr0, len0, blocks, ptr1, len1);
}

/**
 * Reset the audio source and capture FIFO.
 */
export function audio_clear() {
    wasm.audio_clear();
}

/**
 * Load a WAV file (PCM 16-bit) as the I2S/SAI sample source. DR reads then
 * consume samples from it. Returns an error string on malformed input.
 * @param {Uint8Array} bytes
 */
export function audio_load_wav(bytes) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.audio_load_wav(retptr, ptr0, len0);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        if (r1) {
            throw takeObject(r0);
        }
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Remaining source samples (0 when no WAV is loaded or it is exhausted).
 * @returns {number}
 */
export function audio_source_remaining() {
    const ret = wasm.audio_source_remaining();
    return ret >>> 0;
}

/**
 * Drain the I2S/SAI TX capture FIFO (all DR writes since the last call).
 * @returns {Uint16Array}
 */
export function audio_take_capture() {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.audio_take_capture(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU16FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 2, 2);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Read one CAN FD payload byte for (`base`, `fifo`, `slot`, `idx`) —
 * the harness path into the FD window (firmware uses the MMIO window).
 * @param {number} base
 * @param {number} fifo
 * @param {number} slot
 * @param {number} idx
 * @returns {number}
 */
export function can_fd_byte(base, fifo, slot, idx) {
    const ret = wasm.can_fd_byte(base, fifo, slot, idx);
    return ret;
}

/**
 * FDCAN wire-time cost (virtual instructions) for a frame: arbitration
 * at the nominal rate, FD payload at the data rate iff BRS. Firmware
 * pacing TX-to-TX gaps observes exactly this contract.
 * @param {number} base
 * @param {boolean} fd
 * @param {boolean} brs
 * @param {number} payload_bytes
 * @returns {bigint}
 */
export function can_fd_cost(base, fd, brs, payload_bytes) {
    const ret = wasm.can_fd_cost(base, fd, brs, payload_bytes);
    return BigInt.asUintN(64, ret);
}

/**
 * Valid CAN FD payload length for (`base`, `fifo`, `slot`).
 * @param {number} base
 * @param {number} fifo
 * @param {number} slot
 * @returns {number}
 */
export function can_fd_len(base, fifo, slot) {
    const ret = wasm.can_fd_len(base, fifo, slot);
    return ret;
}

/**
 * Inject a CAN frame from an external transmitter onto the shared bus. The
 * frame is delivered to every CAN node (CAN1/CAN2) whose accept filters pass
 * it, so the guest sees it exactly as if another node sent it. `data` is up
 * to 8 bytes; `dlc` caps the length. Standard 11-bit frames.
 * @param {number} id
 * @param {number} dlc
 * @param {Uint8Array} data
 */
export function can_inject(id, dlc, data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.can_inject(id, dlc, ptr0, len0);
}

/**
 * Inject a CAN FD frame (FDF set, up to 64 bytes) from an external
 * transmitter. Same filter + FIFO path as classic (arbitration on the ID
 * is identical); the payload lands in the FD window (`can_fd_read`),
 * TDTR reports DLC + FDF. `brs` marks bit-rate-switch (flag only).
 * @param {number} id
 * @param {Uint8Array} data
 * @param {boolean} brs
 */
export function can_inject_fd(id, data, brs) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.can_inject_fd(id, ptr0, len0, brs);
}

/**
 * Harness = the wire fault: one error event on the CAN node at `base`
 * (TEC +8, LEC latched 0-7; BOFF at TEC > 255). `recover=true` models
 * 128x11 recessive bits (counters + LEC cleared, bus recovered).
 * @param {number} base
 * @param {number} lec
 * @param {boolean} recover
 */
export function can_note_error(base, lec, recover) {
    wasm.can_note_error(base, lec, recover);
}

/**
 * Harness = a bus collision on CEC: abort any in-flight
 * transmission (ARBLOST + TXERR latch, TXSOM cleared).
 */
export function cec_abort_tx() {
    wasm.cec_abort_tx();
}

/**
 * Harness = the HDMI-CEC peer: feed one received frame (header +
 * data bytes) into the CEC RX queue. Bytes land in RXDR one per
 * CEC bit period with RXP/RXEND flags (see cec.rs). Returns the
 * number of bytes accepted (0 while CECEN=0 or no CEC present).
 * @param {Uint8Array} bytes
 * @returns {number}
 */
export function cec_feed_frame(bytes) {
    const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.cec_feed_frame(ptr0, len0);
    return ret >>> 0;
}

export function clear_watchdog_reset_flags() {
    wasm.clear_watchdog_reset_flags();
}

/**
 * @returns {number}
 */
export function clock_ppm() {
    const ret = wasm.clock_ppm();
    return ret;
}

/**
 * Forget any fed CSI frame (model falls back to its gradient).
 */
export function csi_clear() {
    wasm.csi_clear();
}

/**
 * Provide frame bytes to the Alif CSI capture model (raw pixel bytes,
 * tiled/truncated to the programmed frame size at each CR start).
 * AE3 stand-in maps only (peripherals/alif_csi.rs).
 * @param {Uint8Array} pixels
 */
export function csi_feed_frame(pixels) {
    const ptr0 = passArray8ToWasm0(pixels, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.csi_feed_frame(ptr0, len0);
}

/**
 * Harness = a trigger arrival on DAC channel `ch` from source `src`
 * (0..7 = TIM6/TIM8/TIM7/TIM5/TIM2/TIM4/EXTI9/SW). With DMAEN set and
 * no fresh sample staged, latches DMAUDR; otherwise loads DOR.
 * @param {number} ch
 * @param {number} src
 * @param {boolean} dma_staged
 */
export function dac_hw_trigger(ch, src, dma_staged) {
    wasm.dac_hw_trigger(ch, src, dma_staged);
}

/**
 * DMAUDR underrun latched for DAC channel `ch` (scope probe).
 * @param {number} ch
 * @returns {boolean}
 */
export function dac_underrun(ch) {
    const ret = wasm.dac_underrun(ch);
    return ret !== 0;
}

/**
 * Forget any fed frame (stop the camera).
 */
export function dcmi_clear() {
    wasm.dcmi_clear();
}

/**
 * Provide the next camera frame to the DCMI controller (8-bit pixels,
 * row-major, width x height). The next CAPTURE start consumes it.
 * @param {number} w
 * @param {number} h
 * @param {Uint8Array} pixels
 */
export function dcmi_feed_frame(w, h, pixels) {
    const ptr0 = passArray8ToWasm0(pixels, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.dcmi_feed_frame(w, h, ptr0, len0);
}

/**
 * Harness = the camera sync lines: drive VSYNC/HSYNC levels and the PCLK
 * divider. A rising VSYNC edge loads an armed capture (CAPTURE set, frame
 * fed); HSYNC low holds pixels (horizontal blanking); PCLK div scales
 * pixels-per-tick (16/div, min 1). Defaults (true, true, 1) = free-run.
 * @param {boolean} vsync
 * @param {boolean} hsync
 * @param {number} pclk_div
 */
export function dcmi_set_sync(vsync, hsync, pclk_div) {
    wasm.dcmi_set_sync(vsync, hsync, pclk_div);
}

/**
 * Host/JS-driven DFSDM modulator feed: push up to 64 serialized
 * bits (LSB first) onto DFSDM channel `channel` (0..8),
 * mirroring `spdifrx_feed_bits`. Filters decimate per FCR.
 * @param {number} channel
 * @param {bigint} bits
 * @param {number} n
 */
export function dfsdm_feed_bits(channel, bits, n) {
    wasm.dfsdm_feed_bits(channel, bits, n);
}

/**
 * Blend FG over BG ("over" operator) into the output mode. `fg_alpha`
 * supplies the alpha for formats without one (FGPFCCR.ALPHA).
 * @param {number} fg_cm
 * @param {number} bg_cm
 * @param {number} out_cm
 * @param {number} _w
 * @param {number} _h
 * @param {number} fg_alpha
 * @param {Uint8Array} fg
 * @param {Uint8Array} bg
 * @returns {Uint8Array}
 */
export function dma2d_blend(fg_cm, bg_cm, out_cm, _w, _h, fg_alpha, fg, bg) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray8ToWasm0(fg, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray8ToWasm0(bg, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.dma2d_blend(retptr, fg_cm, bg_cm, out_cm, _w, _h, fg_alpha, ptr0, len0, ptr1, len1);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Convert a line-packed pixel buffer between color modes
 * (0 ARGB8888, 1 RGB888, 2 RGB565). Pure function of its inputs.
 * @param {number} fg_cm
 * @param {number} out_cm
 * @param {number} _w
 * @param {number} _h
 * @param {Uint8Array} px
 * @returns {Uint8Array}
 */
export function dma2d_convert(fg_cm, out_cm, _w, _h, px) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray8ToWasm0(px, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        wasm.dma2d_convert(retptr, fg_cm, out_cm, _w, _h, ptr0, len0);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v2 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v2;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Complete the staged DMA2D transfer (TCIF + IRQ56 when TCIE is set).
 */
export function dma2d_job_done() {
    wasm.dma2d_job_done();
}

/**
 * Take the staged DMA2D transfer for the JS driver: 16 words
 * [mode, w, h, fg_addr, fg_cm, fg_off, bg_addr, bg_cm, bg_off,
 *  out_addr, out_cm, out_off, ocolr, 0, 0, 0], or empty when idle.
 * The driver gathers source lines, converts/blends them, scatters the
 * output lines (honoring the OR line offsets), then calls dma2d_job_done.
 * @returns {Uint32Array}
 */
export function dma2d_take_job() {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.dma2d_take_job(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @param {number} index
 * @returns {Uint32Array}
 */
export function dma_get_pending(index) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.dma_get_pending(retptr, index);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @returns {number}
 */
export function dma_get_pending_count() {
    const ret = wasm.dma_get_pending_count();
    return ret >>> 0;
}

/**
 * Like `dma_get_pending` but leaves the entry staged (driver peek for
 * readiness-gated completions, e.g. UART RX DMA).
 * @param {number} index
 * @returns {Uint32Array}
 */
export function dma_peek_pending(index) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.dma_peek_pending(retptr, index);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * DMA peripheral-side chunked read: read `size` bytes from peripheral
 * `addr` (4-byte-aligned, tail chunk partial). Replaces the JS per-chunk
 * periph_read loop (one WASM call instead of size/4).
 * @param {number} addr
 * @param {number} size
 * @param {boolean} pinc
 * @param {number} psize
 * @returns {Uint8Array}
 */
export function dma_periph_read(addr, size, pinc, psize) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.dma_periph_read(retptr, addr, size, pinc, psize);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * DMA peripheral-side chunked write: write `bytes` to peripheral `addr` in
 * PSIZE beats (tail beat partial). Replaces the JS per-chunk periph_write
 * loop (one WASM call instead of size/4). Beats follow the guest's DMA
 * PSIZE, like the read path: an 8-bit beat clocks ONE byte at SPI/USART
 * DR (the old fixed 4-byte chunking clocked only the low byte per chunk,
 * silently dropping 3/4 of DMA-driven SPI — ArduPilot's ChibiOS DMA SPI
 * RDID never reached the peer), while 32-bit beats keep SDIO FIFO word
 * writes intact.
 * @param {number} addr
 * @param {Uint8Array} bytes
 * @param {boolean} pinc
 * @param {number} psize
 */
export function dma_periph_write(addr, bytes, pinc, psize) {
    const ptr0 = passArray8ToWasm0(bytes, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.dma_periph_write(addr, ptr0, len0, pinc, psize);
}

/**
 * @param {number} stream_idx
 * @param {boolean} success
 */
export function dma_set_completed(stream_idx, success) {
    wasm.dma_set_completed(stream_idx, success);
}

/**
 * CT (current double-buffer target) on DMA stream `stream` of
 * controller `dma` (scope probe for the DBM flip contract).
 * @param {string} dma
 * @param {number} stream
 * @returns {boolean}
 */
export function dma_stream_ct(dma, stream) {
    const ptr0 = passStringToWasm0(dma, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.dma_stream_ct(ptr0, len0, stream);
    return ret !== 0;
}

/**
 * FEIF (FIFO error) on DMA stream `stream` of controller `dma`.
 * @param {string} dma
 * @param {number} stream
 * @returns {boolean}
 */
export function dma_stream_feif(dma, stream) {
    const ptr0 = passStringToWasm0(dma, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.dma_stream_feif(ptr0, len0, stream);
    return ret !== 0;
}

/**
 * FCR FIFO threshold in words on DMA stream `stream` of controller
 * `dma` (1/2/3/4-word contract probe).
 * @param {string} dma
 * @param {number} stream
 * @returns {number}
 */
export function dma_stream_fifo_threshold(dma, stream) {
    const ptr0 = passStringToWasm0(dma, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.dma_stream_fifo_threshold(ptr0, len0, stream);
    return ret >>> 0;
}

/**
 * Drain every protocol-tap queue (I2C TX/RX, SPI events/MISO) plus the
 * deferred fault channels, keeping device registrations. Reset hygiene
 * for `emu.reset()`: no stale bus event or latched fault may survive it.
 */
export function drain_tap_queues() {
    wasm.drain_tap_queues();
}

/**
 * Arm a single-node collision for the next TX completion (consumed once;
 * the driver reports EC + CC=15 when the MAC is half-duplex).
 */
export function eth_arm_collision() {
    wasm.eth_arm_collision();
}

/**
 * Single-node CSMA/CD backoff probe: deterministic slot count for
 * attempt `n` (1..16) under harness `seed` (truncated binary exponential).
 * @param {number} attempt
 * @param {number} seed
 * @returns {number}
 */
export function eth_backoff_slots(attempt, seed) {
    const ret = wasm.eth_backoff_slots(attempt, seed);
    return ret >>> 0;
}

/**
 * Wake-on-LAN inspection of a received frame. Returns bit 0 on a magic
 * packet (latches MPR when MPE is set, pends IRQ 62 when PMTIM is set).
 * Wakeup-frame CRC matching is not modeled (RWKPR never sets).
 * @param {Uint8Array} frame
 * @returns {number}
 */
export function eth_check_wol(frame) {
    const ptr0 = passArray8ToWasm0(frame, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.eth_check_wol(ptr0, len0);
    return ret >>> 0;
}

/**
 * Clear the RX poll flag (call after processing descriptors).
 */
export function eth_clear_rx_poll() {
    wasm.eth_clear_rx_poll();
}

/**
 * Clear the TX poll flag (call after processing descriptors).
 */
export function eth_clear_tx_poll() {
    wasm.eth_clear_tx_poll();
}

/**
 * Descriptor-chain step: next address after `desc` (TCH/TER or RCH/RER
 * in `ctrl`, else desc+stride; ring wraps to `base`).
 * @param {boolean} is_tx
 * @param {number} ctrl
 * @param {number} desc
 * @param {number} next_ptr
 * @param {number} base
 * @param {number} stride
 * @returns {number}
 */
export function eth_desc_next(is_tx, ctrl, desc, next_ptr, base, stride) {
    const ret = wasm.eth_desc_next(is_tx, ctrl, desc, next_ptr, base, stride);
    return ret >>> 0;
}

/**
 * Enhanced-descriptor format enabled (DMABMR EDFE, SVD bit 7)?
 * @returns {boolean}
 */
export function eth_enhanced_desc() {
    const ret = wasm.eth_enhanced_desc();
    return ret !== 0;
}

/**
 * Forward checksum-bad frames (FEF) or drop-disable (DTCEFD); else drop.
 * @returns {boolean}
 */
export function eth_fwd_csum_bad() {
    const ret = wasm.eth_fwd_csum_bad();
    return ret !== 0;
}

/**
 * Current MACCR (FES/DM/LM/ROD checks for pacing + loopback).
 * @returns {number}
 */
export function eth_get_maccr() {
    const ret = wasm.eth_get_maccr();
    return ret >>> 0;
}

/**
 * Get the RX descriptor list address for the current poll.
 * @returns {number}
 */
export function eth_get_rx_desc_addr() {
    const ret = wasm.eth_get_rx_desc_addr();
    return ret >>> 0;
}

/**
 * Get the TX descriptor list address for the current poll.
 * @returns {number}
 */
export function eth_get_tx_desc_addr() {
    const ret = wasm.eth_get_tx_desc_addr();
    return ret >>> 0;
}

/**
 * IPCO (MACCR[10]) gates the RX checksum status.
 * @returns {boolean}
 */
export function eth_ipco_on() {
    const ret = wasm.eth_ipco_on();
    return ret !== 0;
}

/**
 * Check if an Ethernet RX poll is pending (firmware wants to receive a packet).
 * @returns {boolean}
 */
export function eth_is_rx_poll() {
    const ret = wasm.eth_is_rx_poll();
    return ret !== 0;
}

/**
 * Check if an Ethernet TX poll is pending (firmware wants to send a packet).
 * @returns {boolean}
 */
export function eth_is_tx_poll() {
    const ret = wasm.eth_is_tx_poll();
    return ret !== 0;
}

/**
 * Wire link currently up.
 * @returns {boolean}
 */
export function eth_link_up() {
    const ret = wasm.eth_link_up();
    return ret !== 0;
}

/**
 * Loopback active (MACCR LM). The driver re-injects TX into RX.
 * @returns {boolean}
 */
export function eth_loopback_tx() {
    const ret = wasm.eth_loopback_tx();
    return ret !== 0;
}

/**
 * MAC accept filtering for a received frame (perfect slots + hash table +
 * broadcast/multicast/promiscuous + VLAN tag). The driver drops rejected
 * frames before writing any descriptor.
 * @param {Uint8Array} frame
 * @returns {boolean}
 */
export function eth_mac_accept(frame) {
    const ptr0 = passArray8ToWasm0(frame, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.eth_mac_accept(ptr0, len0);
    return ret !== 0;
}

/**
 * TX jabber completion (over the WD limit): TJTS.
 */
export function eth_note_jabber() {
    wasm.eth_note_jabber();
}

/**
 * RX queue-full drop: missed-frame counter + ROS.
 */
export function eth_note_missed() {
    wasm.eth_note_missed();
}

/**
 * Accepted-RX delivery for the MMC good-unicast counter.
 * @param {Uint8Array} frame
 */
export function eth_note_rx(frame) {
    const ptr0 = passArray8ToWasm0(frame, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.eth_note_rx(ptr0, len0);
}

/**
 * Delivery deferred on a CPU-owned head (silicon RBUS).
 */
export function eth_note_rx_stall() {
    wasm.eth_note_rx_stall();
}

/**
 * MMC counting hooks for TX completions / accepted RX / queue-full
 * drops, plus RX-stall (RBUS) and jabber (TJTS) status.
 * @param {boolean} collided
 */
export function eth_note_tx(collided) {
    wasm.eth_note_tx(collided);
}

/**
 * RX flow-control step: true when the frame is a pause frame for us
 * (arms the stall, terminates the frame — never delivered/counted).
 * @param {Uint8Array} frame
 * @returns {boolean}
 */
export function eth_pause_rx(frame) {
    const ptr0 = passArray8ToWasm0(frame, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.eth_pause_rx(ptr0, len0);
    return ret !== 0;
}

/**
 * PPS edge count: the observable sink for the PPS output pin (frequency
 * 2^n Hz from PTPPPSCR, gated by TSE). Test harnesses read this like a
 * scope probe; the guest itself cannot see it, like silicon.
 * @returns {number}
 */
export function eth_pps_count() {
    const ret = wasm.eth_pps_count();
    return ret >>> 0;
}

/**
 * PPS pin level (square wave at the PTPPPSCR rate, 50% duty). The
 * readable model of the PPS output — sample it like a logic analyzer.
 * @returns {boolean}
 */
export function eth_pps_level() {
    const ret = wasm.eth_pps_level();
    return ret !== 0;
}

/**
 * PTP current seconds / subseconds for TDES6/7 + RDES6/7 snapshots.
 * @returns {number}
 */
export function eth_ptp_sec() {
    const ret = wasm.eth_ptp_sec();
    return ret >>> 0;
}

/**
 * @returns {number}
 */
export function eth_ptp_sub() {
    const ret = wasm.eth_ptp_sub();
    return ret >>> 0;
}

/**
 * PTP timestamping enabled (PTPTSCR TSE). Gates RX/TX snapshots.
 * @returns {boolean}
 */
export function eth_ptp_tse() {
    const ret = wasm.eth_ptp_tse();
    return ret !== 0;
}

/**
 * RX checksum status for descriptor bits: bit 0 = has IPv4, bit 1 = IP
 * header OK, bit 2 = has TCP/UDP/ICMP, bit 3 = L4 OK. Maps to RDES0
 * IPHCE (bit 7) / PCE (bit 0).
 * @param {Uint8Array} frame
 * @returns {number}
 */
export function eth_rx_csum_status(frame) {
    const ptr0 = passArray8ToWasm0(frame, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.eth_rx_csum_status(ptr0, len0);
    return ret >>> 0;
}

/**
 * Signal to the peripheral that RX descriptor processing is complete.
 * Call this after writing received data into RX buffers.
 */
export function eth_rx_done() {
    wasm.eth_rx_done();
}

/**
 * RDES4 extended status word for a delivered frame (HAL ETH_DMAPTPRXDESC_*
 * @param {Uint8Array} frame
 * @returns {number}
 */
export function eth_rx_ext_status(frame) {
    const ptr0 = passArray8ToWasm0(frame, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.eth_rx_ext_status(ptr0, len0);
    return ret >>> 0;
}

/**
 * Clear a latched RX stall (delivery succeeded).
 */
export function eth_rx_stall_clear() {
    wasm.eth_rx_stall_clear();
}

/**
 * Arm RX wire pacing for a delivered frame (RS waits the wire time).
 * @param {number} len
 */
export function eth_rx_wire_busy(len) {
    wasm.eth_rx_wire_busy(len);
}

/**
 * Set the wire link state (test-harness peer control).
 * @param {boolean} up
 */
export function eth_set_link(up) {
    wasm.eth_set_link(up);
}

/**
 * Re-arm the RX poll flag from JS (used when more packets are pending in gwRxQueue).
 * @param {number} desc_addr
 */
export function eth_signal_rx_poll(desc_addr) {
    wasm.eth_signal_rx_poll(desc_addr);
}

/**
 * Re-arm the TX poll flag from JS (used when more TX descriptors are pending).
 * @param {number} desc_addr
 */
export function eth_signal_tx_poll(desc_addr) {
    wasm.eth_signal_tx_poll(desc_addr);
}

/**
 * Station address (MACA0) packed as u64 (48 bits used) for SARC insert.
 * @returns {bigint}
 */
export function eth_station_addr() {
    const ret = wasm.eth_station_addr();
    return BigInt.asUintN(64, ret);
}

/**
 * Take a pending armed collision (one-shot, false when none armed).
 * @returns {boolean}
 */
export function eth_take_collision() {
    const ret = wasm.eth_take_collision();
    return ret !== 0;
}

/**
 * Take a pending pause-frame emission ((1<<31)|quanta, 0 when none).
 * @returns {number}
 */
export function eth_take_pause_tx() {
    const ret = wasm.eth_take_pause_tx();
    return ret >>> 0;
}

/**
 * True when a TX completing now must report deferral (half-duplex while
 * a receive still occupies the wire).
 * @returns {boolean}
 */
export function eth_tx_deferred() {
    const ret = wasm.eth_tx_deferred();
    return ret !== 0;
}

/**
 * Signal to the peripheral that TX descriptor processing is complete.
 * Call this after walking TX descriptors and sending the packet.
 */
export function eth_tx_done() {
    wasm.eth_tx_done();
}

/**
 * Immediate error completion (dead-wire NC / jabber JT): TS raises on
 * the next tick with no wire wait (the driver already wrote the error
 * status into the descriptor).
 */
export function eth_tx_done_now() {
    wasm.eth_tx_done_now();
}

/**
 * TX jabber limit from MACCR WD (2048, or 16383 with WD set).
 * @returns {number}
 */
export function eth_tx_jabber_limit() {
    const ret = wasm.eth_tx_jabber_limit();
    return ret >>> 0;
}

/**
 * SARC mode (MACCR[29:28]): 0/1 off, 2 insert-if-present, 3 replace.
 * @returns {number}
 */
export function eth_tx_sarc() {
    const ret = wasm.eth_tx_sarc();
    return ret >>> 0;
}

/**
 * Arm TX wire pacing for a `len`-byte frame: TS completion waits until the
 * frame has left the wire at the MACCR FES speed (168 MHz virtual clock).
 * @param {number} len
 */
export function eth_tx_wire_busy(len) {
    wasm.eth_tx_wire_busy(len);
}

/**
 * Inject an FDCAN frame from an external transmitter into one node
 * (`node` 1/2; 0 = all FDCAN nodes), through the real filter+FIFO
 * path (can_inject analogue). Classic frames carry up to 8 bytes;
 * `fd=true` frames up to 64 with `brs` marking the data rate.
 * @param {number} node
 * @param {number} id
 * @param {Uint8Array} data
 * @param {boolean} ext
 * @param {boolean} rtr
 * @param {boolean} fd
 * @param {boolean} brs
 */
export function fdcan_inject(node, id, data, ext, rtr, fd, brs) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.fdcan_inject(node, id, ptr0, len0, ext, rtr, fd, brs);
}

/**
 * Harness error event on FDCAN node `node` (1/2): TEC+8, LEC latched
 * (DLEC when `data_phase`); `recover=true` models bus-off recovery.
 * @param {number} node
 * @param {number} lec
 * @param {boolean} data_phase
 * @param {boolean} recover
 */
export function fdcan_note_error(node, lec, data_phase, recover) {
    wasm.fdcan_note_error(node, lec, data_phase, recover);
}

/**
 * Stored FLASH_ACR mirror (LATENCY[3:0] | PRFTEN<<8 | ICEN<<9 |
 * DCEN<<10), published by the flash peripheral on every ACR write.
 * The TB driver seeds each translated module's ART globals from this
 * plus the CPU's buffered/prefetched line state, so translated runs
 * charge the same fetch stalls as interpreted ones. 0 = reset state.
 * @returns {number}
 */
export function flash_acr() {
    const ret = wasm.flash_acr();
    return ret >>> 0;
}

/**
 * Called by the JS driver after it applied the queued erase to guest memory;
 * clears BSY/EOP so the firmware's busy-wait can proceed.
 */
export function flash_erase_applied() {
    wasm.flash_erase_applied();
}

/**
 * True when the FLASH peripheral is unlocked with PG set and !BSY — the
 * JS driver applies program writes to guest memory when this is true.
 * @returns {boolean}
 */
export function flash_is_programming() {
    const ret = wasm.flash_is_programming();
    return ret !== 0;
}

/**
 * Called by the JS driver after it applied the queued program words to
 * guest memory; completes the WB0 command (CMDDONE) for the poller.
 */
export function flash_program_applied() {
    wasm.flash_program_applied();
}

/**
 * FLASH readout-protection level from OPTCR RDP (0/1/2).
 * @returns {number}
 */
export function flash_rdp_level() {
    const ret = wasm.flash_rdp_level();
    return ret;
}

/**
 * Harness = the option-byte programmer: set the RDP byte (respects
 * OPTLOCK like the register path).
 * @param {number} level_byte
 */
export function flash_set_rdp(level_byte) {
    wasm.flash_set_rdp(level_byte);
}

/**
 * Consume a completed erase request (start, len) the JS driver must apply
 * to guest memory (all bytes 0xFF). Empty vec = nothing pending.
 * @returns {Uint32Array}
 */
export function flash_take_erase() {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.flash_take_erase(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Consume a queued WB0 FLASH_CTRL program request the JS driver must apply
 * to guest memory with NOR semantics: [addr, count, w0, w1, w2, w3].
 * Empty vec = nothing pending.
 * @returns {Uint32Array}
 */
export function flash_take_program() {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.flash_take_program(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Harness = the NAND flash array: bind an erased (0xFF) backing array of
 * `size` bytes to FSMC bank `bank` (0-3). Untapped data accesses go to
 * this array (program clears bits, reads return stored bytes).
 * @param {number} bank
 * @param {number} size
 */
export function fsmc_bind_nand(bank, size) {
    wasm.fsmc_bind_nand(bank, size);
}

/**
 * Erase `len` bytes at `offset` in FSMC bank `bank` (restore 0xFF) —
 * the silicon block-erase firmware runs before reprogram.
 * @param {number} bank
 * @param {number} offset
 * @param {number} len
 */
export function fsmc_nand_erase(bank, offset, len) {
    wasm.fsmc_nand_erase(bank, offset, len);
}

/**
 * Queue values the JS device answers on subsequent bank reads, oldest
 * first. An exhausted queue reads back 0.
 * @param {number} bank
 * @param {Uint32Array} values
 */
export function fsmc_push_data(bank, values) {
    const ptr0 = passArray32ToWasm0(values, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.fsmc_push_data(bank, ptr0, len0);
}

/**
 * Drain all FSMC tap events for a bank since the last call (2 words per
 * access, see `fsmc_tap`).
 * @param {number} bank
 * @returns {Uint32Array}
 */
export function fsmc_take_events(bank) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.fsmc_take_events(retptr, bank);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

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
 * @param {number} bank
 */
export function fsmc_tap(bank) {
    wasm.fsmc_tap(bank);
}

/**
 * @returns {number}
 */
export function get_next_pending_interrupt() {
    const ret = wasm.get_next_pending_interrupt();
    return ret;
}

/**
 * Collect UART output since last call.
 * @returns {string}
 */
export function get_uart_output() {
    let deferred1_0;
    let deferred1_1;
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.get_uart_output(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        deferred1_0 = r0;
        deferred1_1 = r1;
        return getStringFromWasm0(r0, r1);
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
        wasm.__wbindgen_export(deferred1_0, deferred1_1, 1);
    }
}

/**
 * Packed GPIO input snapshot for reset carve-outs (see
 * `GpioPorts::input_snapshot`): low16 = driven levels, high16 =
 * driven mask. The JS watchdog-reboot restore replays only driven
 * pins so undriven pull-up/down pins keep their PUPDR resolution.
 * @param {number} port
 * @returns {number}
 */
export function gpio_input_snapshot(port) {
    const ret = wasm.gpio_input_snapshot(port);
    return ret >>> 0;
}

/**
 * @param {number} port
 * @param {number} pin
 * @returns {boolean}
 */
export function gpio_read_input(port, pin) {
    const ret = wasm.gpio_read_input(port, pin);
    return ret !== 0;
}

/**
 * @param {number} port
 * @param {number} pin
 * @returns {boolean}
 */
export function gpio_read_output(port, pin) {
    const ret = wasm.gpio_read_output(port, pin);
    return ret !== 0;
}

/**
 * @param {number} port
 * @param {number} pin
 * @param {boolean} value
 */
export function gpio_set_input(port, pin, value) {
    wasm.gpio_set_input(port, pin, value);
}

/**
 * DMA-master GTZC judge for one transfer side (JS drain mirror of
 * the Rust sync drain in cpu/mem.rs `service_sync_dma`): judges with
 * the stage-time snapshot attrs and raises the TZIC flag on denial.
 * Returns 0 = pass, 1 = silent (RAZ/WI), 2 = denied (flag raised).
 * Fast-paths to 0 when enforcement is off.
 * @param {number} addr
 * @param {number} len
 * @param {boolean} write
 * @param {boolean} secure
 * @param {boolean} privileged
 * @returns {number}
 */
export function gtzc_judge_dma(addr, len, write, secure, privileged) {
    const ret = wasm.gtzc_judge_dma(addr, len, write, secure, privileged);
    return ret >>> 0;
}

/**
 * Check if any interrupt is pending (non-consuming).
 * @returns {boolean}
 */
export function has_pending_interrupt() {
    const ret = wasm.has_pending_interrupt();
    return ret !== 0;
}

/**
 * Harness HRTIM fault input pin (flt 0..5 = FLT1..6 level).
 * @param {number} flt
 * @param {boolean} level
 */
export function hrtim_fault_input(flt, level) {
    wasm.hrtim_fault_input(flt, level);
}

/**
 * Harness = the EEFx pin: fire HRTIM external event `ev` (1..=10) on
 * `timer` (0=A..5=F) so capture units with EXEVnCPT enabled latch CNT
 * (tim_inject_capture analogue — the model has no EEFx pin layer).
 * Returns true iff a capture fired. See peripherals/hrtim.rs.
 * @param {number} timer
 * @param {number} ev
 * @returns {boolean}
 */
export function hrtim_inject_event(timer, ev) {
    const ret = wasm.hrtim_inject_event(timer, ev);
    return ret !== 0;
}

/**
 * Physical HRTIM output level (timer 0=A..5=F, out 0/1) after
 * enable/deadtime/fault/polarity — the scope probe (no MMIO exists).
 * @param {number} timer
 * @param {number} out
 * @returns {number}
 */
export function hrtim_output(timer, out) {
    const ret = wasm.hrtim_output(timer, out);
    return ret >>> 0;
}

/**
 * Harness = the other master: arm arbitration loss on the next address
 * phase of the I2C block at `base` (one-shot; ARLO latches, bus lost).
 * @param {number} base
 */
export function i2c_arm_arb_loss(base) {
    wasm.i2c_arm_arb_loss(base);
}

/**
 * Harness = the SMBus alerting device (host-notify source): arm the
 * address returned in DR on the next Alert-Response-Address read.
 * @param {number} base
 * @param {number} addr
 */
export function i2c_arm_smbus_alert(base, addr) {
    wasm.i2c_arm_smbus_alert(base, addr);
}

/**
 * Current PEC accumulator of the I2C block at `base` (scope probe).
 * @param {number} base
 * @returns {number}
 */
export function i2c_pec(base) {
    const ret = wasm.i2c_pec(base);
    return ret;
}

/**
 * Queue bytes the tapped I2C slave answers on master reads.
 * @param {string} peripheral
 * @param {Uint8Array} bytes
 */
export function i2c_push_rx(peripheral, bytes) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(bytes, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.i2c_push_rx(ptr0, len0, ptr1, len1);
}

/**
 * Queue bytes for ONE tapped slave address on a shared bus (the slave at
 * `address` pops these first; the legacy `i2c_push_rx` queue is the
 * fallback). Multi-slave buses must use this (or the facade's demuxed
 * push) or one slave's chunk fill is served to another.
 * @param {string} peripheral
 * @param {number} address
 * @param {Uint8Array} bytes
 */
export function i2c_push_rx_addr(peripheral, address, bytes) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(bytes, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.i2c_push_rx_addr(ptr0, len0, address, ptr1, len1);
}

/**
 * Read one register of the first matching regfile on a peripheral.
 * @param {string} peripheral
 * @param {number} offset
 * @returns {number}
 */
export function i2c_regfile_get(peripheral, offset) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.i2c_regfile_get(ptr0, len0, offset);
    return ret;
}

/**
 * Write one register of the first matching regfile on a peripheral
 * (JS-side poke, e.g. temperature coming from outside the guest).
 * @param {string} peripheral
 * @param {number} offset
 * @param {number} value
 */
export function i2c_regfile_set(peripheral, offset, value) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.i2c_regfile_set(ptr0, len0, offset, value);
}

/**
 * Register a pointer-addressed register file (DS3231 RTC style) on an I2C
 * peripheral. Must be called before init(). The first write byte of each
 * transaction is the register pointer, subsequent bytes land at `ptr++`;
 * reads return `regs[ptr++]` (pointer persists across address matches).
 * @param {string} peripheral
 * @param {number} address
 * @param {number} size
 * @param {Uint8Array} init
 */
export function i2c_register_regfile(peripheral, address, size, init) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(init, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.i2c_register_regfile(ptr0, len0, address, size, ptr1, len1);
}

/**
 * Like `i2c_register_regfile`, plus per-register clear-on-read masks
 * (self-clearing bits, e.g. LSM6DS3TR-C CTRL3 SW_RESET at 0x12 mask 0x01)
 * and the register-pointer width (`ptr_bytes`: 1 = DS3231 style,
 * 2 = SCCB camera sensors with 16-bit BE register addresses).
 * @param {string} peripheral
 * @param {number} address
 * @param {number} size
 * @param {Uint8Array} init
 * @param {Uint8Array} clear_on_read
 * @param {number} ptr_bytes
 */
export function i2c_register_regfile_ex(peripheral, address, size, init, clear_on_read, ptr_bytes) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(init, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    const ptr2 = passArray8ToWasm0(clear_on_read, wasm.__wbindgen_export2);
    const len2 = WASM_VECTOR_LEN;
    wasm.i2c_register_regfile_ex(ptr0, len0, address, size, ptr1, len1, ptr2, len2, ptr_bytes);
}

/**
 * Register a protocol-agnostic I2C slave on a peripheral. Must be called
 * before init(). The address is ACKed like any other registered slave;
 * master writes queue for JS (`i2c_take_tx`) and JS-pushed bytes are
 * returned on master reads (`i2c_push_rx`).
 * @param {string} peripheral
 * @param {number} address
 */
export function i2c_register_slave(peripheral, address) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.i2c_register_slave(ptr0, len0, address);
}

/**
 * I2C RX-DMA readiness iff `addr` is an I2C RX data seat on this map
 * (classic DR@+0x10, WB RXDR@+0x24), else -1. The JS DMA drain's
 * I2C gate keys on this so a transfer staged at DMA_Cmd (before
 * START/DMAEN) cannot phantom-drain stale DR at the first step
 * boundary — the Rust memory owner drains ready transfers in-step
 * (see Peripherals::i2c_dr_seat_ready).
 * @param {number} addr
 * @returns {number}
 */
export function i2c_rx_dma_ready_at(addr) {
    const ret = wasm.i2c_rx_dma_ready_at(addr);
    return ret;
}

/**
 * Harness = the external master putting OUR address on the wire of the
 * I2C block at `base` (slave-mode entry). Returns true on a match.
 * @param {number} base
 * @param {number} addr
 * @param {boolean} is_read
 * @returns {boolean}
 */
export function i2c_slave_address(base, addr, is_read) {
    const ret = wasm.i2c_slave_address(base, addr, is_read);
    return ret !== 0;
}

/**
 * Harness = the external master reading a byte FROM us
 * (slave-transmitter): the guest-staged byte (0xFF when empty).
 * @param {number} base
 * @returns {number}
 */
export function i2c_slave_read(base) {
    const ret = wasm.i2c_slave_read(base);
    return ret;
}

/**
 * Slave status probe (0 idle / 1 rx-addressed / 2 tx-addressed /
 * 3 RX pending) for the I2C block at `base`.
 * @param {number} base
 * @returns {number}
 */
export function i2c_slave_status(base) {
    const ret = wasm.i2c_slave_status(base);
    return ret;
}

/**
 * Harness = the external master's STOP (releases slave state).
 * @param {number} base
 */
export function i2c_slave_stop(base) {
    wasm.i2c_slave_stop(base);
}

/**
 * Harness = the external master writing a byte TO us (slave-receiver).
 * @param {number} base
 * @param {number} byte
 */
export function i2c_slave_write(base, byte) {
    wasm.i2c_slave_write(base, byte);
}

/**
 * Drain all events for a tapped I2C slave since the last call. Each entry
 * is a u32: bit31 = START/STOP boundary event (bit30 = 1 START / 0 STOP);
 * bit30 WITHOUT bit31 = master-read request `(1<<30)|addr7`, pushed at the
 * address phase of a read from a tapped slave (parseI2c dispatches onRead
 * on it); otherwise the low byte is one byte the master wrote.
 * @param {string} peripheral
 * @returns {Uint32Array}
 */
export function i2c_take_events(peripheral) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
        const len0 = WASM_VECTOR_LEN;
        wasm.i2c_take_events(retptr, ptr0, len0);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v2 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v2;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Initialize the emulator with hardcoded peripheral map.
 * Must be called after adding all ext devices (add_spi_flash, add_i2c_eeprom).
 */
export function init() {
    wasm.init();
}

/**
 * Initialize the emulator from an SVD XML string (e.g., STM32F407.svd).
 * Must be called after adding all ext devices (add_spi_flash, add_i2c_eeprom).
 * @param {string} svd_xml
 */
export function init_svd(svd_xml) {
    const ptr0 = passStringToWasm0(svd_xml, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.init_svd(ptr0, len0);
}

/**
 * Initialize from SVD + chip name for per-chip identity (DBGMCU IDCODE
 * DEV_ID: pass 'stm32f401' | 'stm32f411' | 'stm32f407' | 'stm32f429' |
 * 'stm32f746'; unknown names keep the F407 default). Must be called after
 * adding all ext devices, like init_svd.
 * @param {string} svd_xml
 * @param {string} chip
 */
export function init_svd_chip(svd_xml, chip) {
    const ptr0 = passStringToWasm0(svd_xml, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passStringToWasm0(chip, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len1 = WASM_VECTOR_LEN;
    wasm.init_svd_chip(ptr0, len0, ptr1, len1);
}

/**
 * Published virtual-cycle clock (INSTRUCTION_COUNT): executed
 * instructions + ART stalls, ppm-scaled. The TB/fetch pin reads it
 * to compare TB-on vs TB-off cycle deltas at LATENCY>0.
 * @returns {bigint}
 */
export function instruction_count() {
    const ret = wasm.instruction_count();
    return BigInt.asUintN(64, ret);
}

/**
 * MPU enable state for drivers (translated-block submission rule: only
 * MPU-clean stretches run translated; guarded RAM stays interpreted).
 * @returns {boolean}
 */
export function is_mpu_enabled() {
    const ret = wasm.is_mpu_enabled();
    return ret !== 0;
}

/**
 * @returns {boolean}
 */
export function is_watchdog_reset_requested() {
    const ret = wasm.is_watchdog_reset_requested();
    return ret !== 0;
}

/**
 * Queued backlog (bytes) for one ITM stimulus port.
 * @param {number} port
 * @returns {number}
 */
export function itm_port_pending(port) {
    const ret = wasm.itm_port_pending(port);
    return ret >>> 0;
}

/**
 * Drain one ITM stimulus port's queued trace bytes (oldest first).
 * Port 0 sinks into the UART console instead and always drains empty here;
 * ports 1-31 queue per-port streams for the JS driver.
 * @param {number} port
 * @returns {Uint8Array}
 */
export function itm_take_port(port) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.itm_take_port(retptr, port);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @returns {boolean}
 */
export function iwdg_reset_flag() {
    const ret = wasm.iwdg_reset_flag();
    return ret !== 0;
}

/**
 * Host/JS-driven LPTIM external pulse: one CK1 (counter mode,
 * CKSEL=1) or encoder (ENC=1) step on LPTIM `name` ("LPTIM1"/
 * "LPTIM2"). `dir` >= 0 counts up, < 0 down (encoder mode;
 * counter mode counts up regardless). PRESC divides the train.
 * Mirrors `tim_encoder_step`.
 * @param {string} name
 * @param {number} dir
 */
export function lptim_ext_pulse(name, dir) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.lptim_ext_pulse(ptr0, len0, dir);
}

/**
 * CLUT entry (scope probe for the LTDC LUT-indexed render path).
 * @param {number} layer
 * @param {number} idx
 * @returns {number}
 */
export function ltdc_clut_entry(layer, idx) {
    const ret = wasm.ltdc_clut_entry(layer, idx);
    return ret >>> 0;
}

/**
 * Frames completed by the LTDC scanout since enable.
 * @returns {number}
 */
export function ltdc_get_frame_count() {
    const ret = wasm.ltdc_get_frame_count();
    return ret >>> 0;
}

/**
 * Current LTDC scanline (0xFFFF when the controller is disabled).
 * @returns {number}
 */
export function ltdc_get_scanline() {
    const ret = wasm.ltdc_get_scanline();
    return ret >>> 0;
}

/**
 * Indexed framebuffer byte → ARGB8888 through the layer CLUT.
 * @param {number} layer
 * @param {number} pf
 * @param {number} byte
 * @returns {number}
 */
export function ltdc_lut_pixel(layer, pf, byte) {
    const ret = wasm.ltdc_lut_pixel(layer, pf, byte);
    return ret >>> 0;
}

/**
 * MCO output level (n=1: MCO1/PA8, n=2: MCO2/PC9): the square wave
 * the RCC CFGR MCO select + prescaler produces from the
 * instruction-count clock (nominal source rates — silicon tolerances
 * approximated). Scope probe like eth_pps_level: ungated by pin mux
 * (the GPIO IDR mirror is the gated, guest-visible path).
 * @param {number} n
 * @returns {boolean}
 */
export function mco_level(n) {
    const ret = wasm.mco_level(n);
    return ret !== 0;
}

/**
 * Harness = the requesting peripheral: assert an MDMA hardware
 * request on `channel` (the TSEL-selected source fired; the harness
 * IS the request mux — no fabric exists between peripherals).
 * Returns true iff a block was staged. No-op when the channel is
 * disabled, in SWRM=1 software mode, busy, or awaiting a linked-list
 * descriptor fetch. See peripherals/mdma.rs.
 * @param {number} channel
 * @returns {boolean}
 */
export function mdma_trigger(channel) {
    const ret = wasm.mdma_trigger(channel);
    return ret !== 0;
}

/**
 * As `mdma_trigger`, but only fires when `tsel` equals the channel's
 * programmed TBR.TSEL (the mux decode pin).
 * @param {number} channel
 * @param {number} tsel
 * @returns {boolean}
 */
export function mdma_trigger_source(channel, tsel) {
    const ret = wasm.mdma_trigger_source(channel, tsel);
    return ret !== 0;
}

/**
 * MHU diagnostic counters ([sent HP->SE, HP->HE, HE->SE, HE->HP,
 * se_replies HP, se_replies HE]); zeros when unclaimed.
 * @returns {Uint32Array}
 */
export function mhu_stats() {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.mhu_stats(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Register an external OCTOSPI flash image for the named OCTOSPI1/
 * OCTOSPI2 peripheral. Must be called before init() (same binding
 * rule as QSPI above); indirect read/write/erase and the
 * memory-mapped window are serviced from `data`.
 * @param {string} name
 * @param {Uint8Array} data
 */
export function octospi_register_flash(name, data) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.octospi_register_flash(ptr0, len0, ptr1, len1);
}

/**
 * @param {number} addr
 * @param {number} width
 * @returns {number}
 */
export function periph_read(addr, width) {
    const ret = wasm.periph_read(addr, width);
    return ret >>> 0;
}

/**
 * @param {number} addr
 * @param {number} width
 * @param {number} value
 */
export function periph_write(addr, width, value) {
    wasm.periph_write(addr, width, value);
}

/**
 * Record STANDBY entry (PDDS=1 + SLEEPDEEP WFI): sets SBF (CSR bit 1).
 * The driver calls this when it observes the guest enter WFI sleep with
 * PDDS set, before advancing virtual time.
 */
export function pwr_enter_standby() {
    wasm.pwr_enter_standby();
}

/**
 * Mark the PWR peripheral as having woken from a low-power (WFI/WFE) state.
 * The emulator calls this when the core resumes after a sleep halt so firmware
 * can read PWR->CSR WUF to confirm the wakeup source.
 */
export function pwr_wakeup() {
    wasm.pwr_wakeup();
}

/**
 * Wakeup from STANDBY: set WUF (CSR bit 0), keep SBF until the guest
 * clears it via CR CSBF.
 */
export function pwr_wakeup_standby() {
    wasm.pwr_wakeup_standby();
}

/**
 * QSPI memory-mapped window live (scope probe: FMODE=11 switch settled).
 * @returns {boolean}
 */
export function qspi_mmap_live() {
    const ret = wasm.qspi_mmap_live();
    return ret !== 0;
}

/**
 * QSPI memory-mapped window word read (AHB byte offset into the image).
 * @param {number} offset
 * @returns {number}
 */
export function qspi_mmap_read(offset) {
    const ret = wasm.qspi_mmap_read(offset);
    return ret >>> 0;
}

/**
 * Register an external QSPI flash image for the named QUADSPI peripheral.
 * Must be called before init(): the model binds its flash backend once at
 * construction and never rescans. `data` is the raw flash contents (e.g. a
 * W25Q-style image); indirect read/write transfers are serviced from it.
 * @param {string} name
 * @param {Uint8Array} data
 */
export function qspi_register_flash(name, data) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.qspi_register_flash(ptr0, len0, ptr1, len1);
}

/**
 * Harness = the failing oscillator: mark RCC HSE (bit 0) / PLL (bit 1)
 * dead or alive. Dead sources read RDY 0 and SWS falls back to HSI.
 * @param {number} src_mask
 * @param {boolean} dead
 */
export function rcc_inject_failure(src_mask, dead) {
    wasm.rcc_inject_failure(src_mask, dead);
}

/**
 * Clear all process-lifetime globals so a NEW emulator instance starts
 * clean.  Must be called before registering that instance's devices.
 * Without it, `ExtDevices` accumulates and a second instance silently binds
 * to the FIRST instance's devices (see system::reset_globals).
 */
export function reset_state() {
    wasm.reset_state();
}

/**
 * Host entropy words currently pooled (0 = LCG fallback active).
 * @returns {number}
 */
export function rng_entropy_avail() {
    const ret = wasm.rng_entropy_avail();
    return ret >>> 0;
}

/**
 * Push host entropy words into the RNG pool (true-noise samples from JS
 * `crypto.getRandomValues` or equivalent). Consumed FIFO, one word per
 * regen; when the pool drains the model falls back to the deterministic
 * LCG (SR SECS reports fallback-active).
 * @param {Uint32Array} words
 */
export function rng_seed_entropy(words) {
    const ptr0 = passArray32ToWasm0(words, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.rng_seed_entropy(ptr0, len0);
}

/**
 * Harness = the tamper pin: latch RTC TAMP1F (IRQ 2 when TAMPIE).
 */
export function rtc_tamper() {
    wasm.rtc_tamper();
}

/**
 * Harness = the tamper pin with physics (TAMP1E/TRG/FLT-gated, erases
 * backup registers, optional timestamp via TAMPTS).
 * @param {boolean} level
 */
export function rtc_tamper_pin(level) {
    wasm.rtc_tamper_pin(level);
}

/**
 * Harness = the timestamp pin event: capture TR/DR/SSR, latch TSF.
 */
export function rtc_timestamp() {
    wasm.rtc_timestamp();
}

/**
 * Bind an SD-card image of `blocks` 512-byte blocks (erased 0xFF) for
 * CMD17/18 reads and CMD24 writes. Call AFTER init on the live model
 * (emulator.js binds after init_svd and re-binds after every model
 * reset): the card lives in the SDIO peripheral, so a bind before init
 * is lost when init installs the fresh tree. The model boots slot-empty
 * (card_blocks() == 0, reads erased) like silicon with no card.
 * @param {number} blocks
 */
export function sdio_bind_card(blocks) {
    wasm.sdio_bind_card(blocks);
}

/**
 * Current SDIO bus-width select (0 = 1-bit, 1 = 4-bit, 2 = 8-bit).
 * @returns {number}
 */
export function sdio_bus_width() {
    const ret = wasm.sdio_bus_width();
    return ret;
}

/**
 * Bound card block count, 0 = unbound (scope probe).
 * @returns {number}
 */
export function sdio_card_blocks() {
    const ret = wasm.sdio_card_blocks();
    return ret >>> 0;
}

/**
 * Harness = the card's DAT1 interrupt line: latch/clear SDIOIT.
 * @param {boolean} set
 */
export function sdio_card_irq(set) {
    wasm.sdio_card_irq(set);
}

/**
 * Harness = the bad card: next CMD17/18 completion latches DCRCFAIL.
 */
export function sdio_fault_data_crc() {
    wasm.sdio_fault_data_crc();
}

/**
 * Read one 512-byte card block (scope probe for the CMD24 round-trip).
 * @param {number} block
 * @returns {Uint8Array}
 */
export function sdio_read_block(block) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.sdio_read_block(retptr, block);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * SDIO TX-FIFO DMA readiness iff `addr` is an SDIO/SDMMC FIFO port on
 * this map, else -1: 0 = wire window open (hold staged), 1 = window
 * elapsed (drain fallback), 2 = legacy not-armed/timed-out (drain).
 * The JS DMA drain's SDIO gate keys on this so it cannot complete a
 * TX transfer before wire time — the Rust memory owner drains at the
 * window in-step (see Peripherals::sdio_fifo_tx_state_at).
 * @param {number} addr
 * @returns {number}
 */
export function sdio_tx_dma_ready_at(addr) {
    const ret = wasm.sdio_tx_dma_ready_at(addr);
    return ret;
}

/**
 * Oscillator tolerance in ppm, applied only to the cycle publication
 * in the CPU run loop (INSTRUCTION_COUNT): +100000 = virtual clock
 * runs 10% fast vs instruction pace, -100000 = 10% slow. 0 (default,
 * and per-instance reset) is the exact nominal clock. Scales every
 * cycle-derived model as a group; executed-instruction budgets and
 * the JS pace gate (instruction-based) are unaffected.
 * @param {number} ppm
 */
export function set_clock_ppm(ppm) {
    wasm.set_clock_ppm(ppm);
}

/**
 * Set a pending interrupt in the NVIC. Negative `irq` values select system
 * exceptions (SVC = -5, PENDSV = -2, SYSTICK = -1) and are always deliverable.
 * Used by the FreeRTOS path: the Rust core synthesizes these exceptions
 * with exact inline entry/return.
 * @param {number} irq
 */
export function set_intr_pending(irq) {
    wasm.set_intr_pending(irq);
}

/**
 * Harness = the S/PDIF source: feed up to 64 biphase-mark line
 * samples (bit 0 first, 2 per bit cell) into the SPDIFRX decoder.
 * Longer streams are fed in successive calls.
 * @param {bigint} bits
 * @param {number} n
 */
export function spdifrx_feed_bits(bits, n) {
    wasm.spdifrx_feed_bits(bits, n);
}

/**
 * Drop stale queued MISO bytes for one peripheral (F1 `clearRx` parity).
 * Pair with `spi_push_miso`: clear at transfer start, then prefill the
 * computed response. See `system::spi_tap_miso_clear` for the structural
 * limit (single-step transactions need a model-side device instead).
 * @param {string} peripheral
 */
export function spi_clear_miso(peripheral) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.spi_clear_miso(ptr0, len0);
}

/**
 * Harness = the faulty peer: corrupt the RX CRC so the next CRCNEXT
 * compare on the SPI block at `base` mismatches (latches CRCERR).
 * @param {number} base
 */
export function spi_fault_crc(base) {
    wasm.spi_fault_crc(base);
}

/**
 * Harness = the NSS pin fault: latch MODF on the SPI block at `base`.
 * @param {number} base
 */
export function spi_fault_modf(base) {
    wasm.spi_fault_modf(base);
}

/**
 * Debug: flash state summary [wel, status1, cs_state, dummy_pending, pending_program_len]
 * @param {string} peripheral
 * @returns {Uint32Array}
 */
export function spi_flash_debug(peripheral) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
        const len0 = WASM_VECTOR_LEN;
        wasm.spi_flash_debug(retptr, ptr0, len0);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v2 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v2;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Push bytes the JS device answers on the MISO line (read transactions).
 * @param {string} peripheral
 * @param {Uint8Array} bytes
 */
export function spi_push_miso(peripheral, bytes) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(bytes, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.spi_push_miso(ptr0, len0, ptr1, len1);
}

/**
 * Attempt over-air transmission of queued NRF24 TX payloads on the
 * regfile registered on `peripheral` (optionally narrowed by `cs`,
 * for two NRF24s sharing one SPI bus): the modeled CE pulse. The
 * commit-time attempt already runs at W_TX_PAYLOAD CS-deassert;
 * this re-attempts a MAX_RT-retained head after the peer joined
 * the channel. Returns true if any payload left the TX FIFO.
 * Works before or after init() — mutates the registered device.
 * @param {string} peripheral
 * @param {string | null} [cs]
 * @returns {boolean}
 */
export function spi_regfile_air_flush(peripheral, cs) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    var ptr1 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len1 = WASM_VECTOR_LEN;
    const ret = wasm.spi_regfile_air_flush(ptr0, len0, ptr1, len1);
    return ret !== 0;
}

/**
 * Read one register of an SPI regfile on `peripheral` (harness probe;
 * 0xFF when no regfile is registered there).
 * @param {string} peripheral
 * @param {number} reg
 * @returns {number}
 */
export function spi_regfile_get(peripheral, reg) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.spi_regfile_get(ptr0, len0, reg);
    return ret;
}

/**
 * Queue an RX payload on an NRF24-framed regfile (host = the air
 * interface; STATUS RX_DR/RX_P_PIPE derive from the queue front).
 * Works before or after init() — mutates the registered device.
 * @param {string} peripheral
 * @param {number} pipe
 * @param {Uint8Array} data
 */
export function spi_regfile_push_payload(peripheral, pipe, data) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.spi_regfile_push_payload(ptr0, len0, pipe, ptr1, len1);
}

/**
 * Overwrite the SPI SD card image on `peripheral` with raw bytes
 * (filesystem seeding for FS-level tests). Truncates to the card size;
 * call after `add_spi_sd_card`, before or after init().
 * @param {string} peripheral
 * @param {Uint8Array} data
 */
export function spi_sd_load_image(peripheral, data) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    wasm.spi_sd_load_image(ptr0, len0, ptr1, len1);
}

/**
 * Harness = the SPI master clock: shift one frame through the slave at
 * `base` (returns the MISO word). No-op when the gate is closed.
 * @param {number} base
 * @param {number} mosi
 * @returns {number}
 */
export function spi_slave_clock(base, mosi) {
    const ret = wasm.spi_slave_clock(base, mosi);
    return ret >>> 0;
}

/**
 * Slave gate state of the SPI block at `base` (scope probe).
 * @param {number} base
 * @returns {boolean}
 */
export function spi_slave_gate(base) {
    const ret = wasm.spi_slave_gate(base);
    return ret !== 0;
}

/**
 * Harness = the SPI master: drive the slave's NSS level (true = asserted).
 * @param {number} base
 * @param {boolean} asserted
 */
export function spi_slave_select(base, asserted) {
    wasm.spi_slave_select(base, asserted);
}

/**
 * Drain all SPI tap events for a peripheral since the last call.
 * @param {string} peripheral
 * @returns {Uint32Array}
 */
export function spi_take_events(peripheral) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
        const len0 = WASM_VECTOR_LEN;
        wasm.spi_take_events(retptr, ptr0, len0);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v2 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v2;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Register a protocol-agnostic tap on an SPI peripheral. Must be called
 * before init(). `cs` optionally names the GPIO pin used as chip select
 * ("PA4"); when given, CS edges are reported in the event stream. `dc`
 * optionally names a data/command pin; its level is reported in bit 29 of
 * each byte event (1 = data) so the JS device can parse TFT-style traffic.
 * @param {string} peripheral
 * @param {string | null} [cs]
 * @param {string | null} [dc]
 */
export function spi_tap(peripheral, cs, dc) {
    const ptr0 = passStringToWasm0(peripheral, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    var ptr1 = isLikeNone(cs) ? 0 : passStringToWasm0(cs, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len1 = WASM_VECTOR_LEN;
    var ptr2 = isLikeNone(dc) ? 0 : passStringToWasm0(dc, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    var len2 = WASM_VECTOR_LEN;
    wasm.spi_tap(ptr0, len0, ptr1, len1, ptr2, len2);
}

/**
 * Host/JS-driven SWPMI wire peer: deliver one received byte to
 * SWPMI `name` ("SWPMI1") — the peer byte lands in the RX FIFO
 * (RFL/RDR), mirroring `lptim_ext_pulse`. Transmitted bytes are
 * drained with `swpmi_take_tx`.
 * @param {string} name
 * @param {number} byte
 */
export function swpmi_inject_byte(name, byte) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.swpmi_inject_byte(ptr0, len0, byte);
}

/**
 * Drain transmitted bytes queued by SWPMI `name` (the wire log).
 * @param {string} name
 * @returns {Uint8Array}
 */
export function swpmi_take_tx(name) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
        const len0 = WASM_VECTOR_LEN;
        wasm.swpmi_take_tx(retptr, ptr0, len0);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v2 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v2;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Instructions until the next SysTick fire, or -1 when SysTick is not
 * armed. 0 = due at the current count. The driver's WFI fast-forward
 * jumps the virtual clock straight to the tick instead of creeping
 * in fixed slices.
 * @returns {bigint}
 */
export function systick_next_delta() {
    const ret = wasm.systick_next_delta();
    return ret;
}

/**
 * Would fetching at `pc` be MPU-denied right now (execute check with
 * the current privilege)? Drivers decline the submit so the
 * interpreter raises the precise fetch fault itself.
 * @param {number} pc
 * @returns {boolean}
 */
export function tb_fetch_denied(pc) {
    const ret = wasm.tb_fetch_denied(pc);
    return ret !== 0;
}

/**
 * QSPI memory-mapped window live (scope probe: FMODE=11 switch settled).
 * Flat whole-program translation (pilot): build the module for `image`
 * against the driver's direct segment table. Returns None when the image
 * yields no blocks or exceeds the pilot bound.
 * @param {Uint8Array} image
 * @param {Uint32Array} segs
 * @returns {TbFlatOut | undefined}
 */
export function tb_flat_build(image, segs) {
    const ptr0 = passArray8ToWasm0(image, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    const ret = wasm.tb_flat_build(ptr0, len0, ptr1, len1);
    return ret === 0 ? undefined : TbFlatOut.__wrap(ret);
}

/**
 * TB publish-flush classification (§333): Timer CNT/SR registers
 * compose from INSTRUCTION_COUNT and need the pre-access flush.
 * @param {number} addr
 * @returns {boolean}
 */
export function tb_is_timer_time_reg(addr) {
    const ret = wasm.tb_is_timer_time_reg(addr);
    return ret !== 0;
}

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
 * @returns {boolean}
 */
export function tb_mem_clean() {
    const ret = wasm.tb_mem_clean();
    return ret !== 0;
}

/**
 * Classify an access for the translated-block device fallback.
 * 0 = not a peripheral/QSPI window (fall back to the interpreter, which
 *     either serves the mapped memory or raises the precise bus-fault),
 * 1 = peripheral-space access, served by the Rust model.
 * 2 = live QSPI memory-mapped flash image (reads have no model side
 *     effects; the caller deliberately falls back to the interpreter).
 * @param {number} addr
 * @returns {number}
 */
export function tb_mem_kind(addr) {
    const ret = wasm.tb_mem_kind(addr);
    return ret >>> 0;
}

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
 * @returns {number}
 */
export function tb_mode() {
    const ret = wasm.tb_mode();
    return ret;
}

/**
 * Merged data-deny ranges [start, end) flat pairs for the CURRENT
 * privilege (end == 2^32 wraps to 0). Empty when MPU off/absent.
 * @returns {Uint32Array}
 */
export function tb_mpu_deny_ranges() {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.tb_mpu_deny_ranges(retptr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Generalized latch threshold (§332): instructions until the next
 * periodic-source pend (SysTick/TIM argmin), -1 when none armed.
 * @returns {bigint}
 */
export function tb_next_due_delta() {
    const ret = wasm.tb_next_due_delta();
    return ret;
}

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
 * @param {number} delta
 */
export function tb_publish(delta) {
    wasm.tb_publish(delta);
}

/**
 * Mirror scratch reserve in bytes (dirty trailer + validity bitmap
 * live below it; segments start here). Exported so drivers and tests
 * share the exact layout instead of hardcoding it (a stale constant
 * silently desyncs every load — caught twice).
 * @returns {number}
 */
export function tb_scratch_bytes() {
    const ret = wasm.tb_scratch_bytes();
    return ret >>> 0;
}

/**
 * Fast time-register read for translated blocks (`env.tbtime`):
 * publish `delta` executed instructions (the driver-side flush
 * quantum), then compose the register read. CYCCNT/SysTick VAL
 * derive from INSTRUCTION_COUNT, so the published value is exact;
 * no status packing crosses the boundary (the block continues;
 * any latch the publish crossed surfaces at the run-exit sweep).
 * @param {number} addr
 * @param {number} delta
 * @returns {number}
 */
export function tb_time_read(addr, delta) {
    const ret = wasm.tb_time_read(addr, delta);
    return ret;
}

/**
 * Static-translation entry (test/driver helper, binary-translation
 * project): translate a halfword run into an executable module
 * (v1 ABI: r0-r7 + xpsr globals, 1-page memory, run()->consumed).
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @returns {Uint8Array}
 */
export function tb_translate(ops, segs, base_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate(retptr, ptr0, len0, ptr1, len1, base_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Mid-body entry variants (entry_pc inside the submitted window):
 * the region is translated with a partial first pass from the entry.
 * entry == base behaves exactly like the plain forms.
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @param {number} entry_pc
 * @returns {Uint8Array}
 */
export function tb_translate_at(ops, segs, base_pc, entry_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate_at(retptr, ptr0, len0, ptr1, len1, base_pc, entry_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @param {number} entry_pc
 * @returns {Uint8Array}
 */
export function tb_translate_at_direct(ops, segs, base_pc, entry_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate_at_direct(retptr, ptr0, len0, ptr1, len1, base_pc, entry_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Halfwords consumed by translating the same run (call alongside
 * tb_translate; translation is deterministic and cheap for blocks).
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @returns {number}
 */
export function tb_translate_consumed(ops, segs, base_pc) {
    const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    const ret = wasm.tb_translate_consumed(ptr0, len0, ptr1, len1, base_pc);
    return ret >>> 0;
}

/**
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @returns {Uint8Array}
 */
export function tb_translate_direct(ops, segs, base_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate_direct(retptr, ptr0, len0, ptr1, len1, base_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Static load slots for the driver mirror page-sync (see
 * tb_xlate::load_slots): base | off<<4 per LDR in the region.
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @returns {Uint32Array}
 */
export function tb_translate_loads(ops, segs, base_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate_loads(retptr, ptr0, len0, ptr1, len1, base_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @param {number} entry_pc
 * @returns {Uint32Array}
 */
export function tb_translate_loads_at(ops, segs, base_pc, entry_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate_loads_at(retptr, ptr0, len0, ptr1, len1, base_pc, entry_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Packed region shape for the driver: bit0 = is_loop, exit_off << 1
 * (resume pc = base + 2*exit_off; loop resume on fuel-out = base).
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @returns {number}
 */
export function tb_translate_meta(ops, segs, base_pc) {
    const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    const ret = wasm.tb_translate_meta(ptr0, len0, ptr1, len1, base_pc);
    return ret >>> 0;
}

/**
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @param {number} entry_pc
 * @returns {number}
 */
export function tb_translate_meta_at(ops, segs, base_pc, entry_pc) {
    const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    const ret = wasm.tb_translate_meta_at(ptr0, len0, ptr1, len1, base_pc, entry_pc);
    return ret >>> 0;
}

/**
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @param {number} entry_pc
 * @returns {number}
 */
export function tb_translate_meta_at_direct(ops, segs, base_pc, entry_pc) {
    const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    const ret = wasm.tb_translate_meta_at_direct(ptr0, len0, ptr1, len1, base_pc, entry_pc);
    return ret >>> 0;
}

/**
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @returns {number}
 */
export function tb_translate_meta_direct(ops, segs, base_pc) {
    const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
    const len1 = WASM_VECTOR_LEN;
    const ret = wasm.tb_translate_meta_direct(ptr0, len0, ptr1, len1, base_pc);
    return ret >>> 0;
}

/**
 * Static store slots for the driver mirror page-sync (same flat
 * [pack, off] layout as loads).
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @returns {Uint32Array}
 */
export function tb_translate_stores(ops, segs, base_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate_stores(retptr, ptr0, len0, ptr1, len1, base_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @param {Uint16Array} ops
 * @param {Uint32Array} segs
 * @param {number} base_pc
 * @param {number} entry_pc
 * @returns {Uint32Array}
 */
export function tb_translate_stores_at(ops, segs, base_pc, entry_pc) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        const ptr0 = passArray16ToWasm0(ops, wasm.__wbindgen_export2);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray32ToWasm0(segs, wasm.__wbindgen_export2);
        const len1 = WASM_VECTOR_LEN;
        wasm.tb_translate_stores_at(retptr, ptr0, len0, ptr1, len1, base_pc, entry_pc);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v3 = getArrayU32FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 4, 4);
        return v3;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Mirror validity-bitmap base (see tb_xlate BITBASE). Exported for the
 * same reason as tb_scratch_bytes (stale layout constants corrupt silently).
 * @returns {number}
 */
export function tb_valid_base() {
    const ret = wasm.tb_valid_base();
    return ret >>> 0;
}

export function tick() {
    wasm.tick();
}

/**
 * Same as tick() but accounts for `delta` instructions at once. Timer
 * peripherals are instruction-count driven, so batching ticks with a
 * delta is semantically identical to one tick per instruction.
 * @param {number} delta
 */
export function tick_n(delta) {
    wasm.tick_n(delta);
}

/**
 * Run one peripheral-model tick WITHOUT advancing the instruction clock.
 * The CPU core publishes its executed count itself while stepping, so the
 * post-step driver tick must not add the budget a second time.
 */
export function tick_peripherals() {
    wasm.tick_peripherals();
}

/**
 * Harness = the break input: drive the break line of timer `name`
 * (`asserted` = active break). With BKE set an active break clears MOE
 * at once and latches BIF (+ IRQ when BIE is set); with AOE, MOE re-arms
 * on the next update event. No-op on non-advanced timers / BKE clear.
 * @param {string} name
 * @param {boolean} asserted
 */
export function tim_break_input(name, asserted) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.tim_break_input(ptr0, len0, asserted);
}

/**
 * Host/JS-driven quadrature step on an encoder-mode timer: one TI edge
 * (`ti` 0 = TI1, 1 = TI2; `rising` = edge polarity). Counts per the
 * SMS/polarity rules; no-op outside encoder modes 1-3.
 * @param {string} name
 * @param {number} ti
 * @param {boolean} rising
 */
export function tim_encoder_step(name, ti, rising) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.tim_encoder_step(ptr0, len0, ti, rising);
}

/**
 * Host/JS-driven TIM input-capture edge. Simulate a TIx edge on timer `name`
 * channel `ch` and latch the live counter into its capture register (only if
 * the channel is configured for input capture via CCxS). Mirrors
 * `can_inject`: tests have no external signal source, so the edge is injected
 * from the driver. `name` is e.g. "TIM3"; `ch` is 0..3.
 * @param {string} name
 * @param {number} ch
 */
export function tim_inject_capture(name, ch) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    wasm.tim_inject_capture(ptr0, len0, ch);
}

/**
 * MOE (BDTR bit 15) of timer `name` (scope probe for the break path).
 * @param {string} name
 * @returns {boolean}
 */
export function tim_moe(name) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.tim_moe(ptr0, len0);
    return ret !== 0;
}

/**
 * Output-compare mode of channel `ch` (0-3) on timer `name` (6/7 = PWM).
 * @param {string} name
 * @param {number} ch
 * @returns {number}
 */
export function tim_oc_mode(name, ch) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.tim_oc_mode(ptr0, len0, ch);
    return ret >>> 0;
}

/**
 * Live PWM pulse width in microseconds for channel `ch` on timer `name`.
 * @param {string} name
 * @param {number} ch
 * @param {number} clock_hz
 * @returns {number}
 */
export function tim_pwm_pulse_us(name, ch, clock_hz) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.tim_pwm_pulse_us(ptr0, len0, ch, clock_hz);
    return ret;
}

/**
 * Live complementary (OCxN) PWM pulse width in microseconds for
 * channel `ch` on timer `name` (dead-time-shaped; 0 unless the
 * complementary output is enabled and MOE is set).
 * @param {string} name
 * @param {number} ch
 * @param {number} clock_hz
 * @returns {number}
 */
export function tim_pwm_pulse_us_n(name, ch, clock_hz) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.tim_pwm_pulse_us_n(ptr0, len0, ch, clock_hz);
    return ret;
}

/**
 * Whether a TX break is queued on the USART at `base` (scope probe).
 * @param {number} base
 * @returns {boolean}
 */
export function uart_break_pending(base) {
    const ret = wasm.uart_break_pending(base);
    return ret !== 0;
}

/**
 * Harness = queue a TX break on the USART at `base` (SBK semantics).
 * @param {number} base
 */
export function uart_break_tx(base) {
    wasm.uart_break_tx(base);
}

/**
 * Harness = the noisy wire: arm framing (FE) / parity (PE) faults on the
 * next received byte of the USART at `base`. PE needs PCE enabled.
 * @param {number} base
 * @param {boolean} fe
 * @param {boolean} pe
 */
export function uart_fault_rx(base, fe, pe) {
    wasm.uart_fault_rx(base, fe, pe);
}

/**
 * Harness = the idle line: latch IDLE on the USART at `base`.
 * @param {number} base
 */
export function uart_idle(base) {
    wasm.uart_idle(base);
}

/**
 * Harness = the IR transmitter: inject a byte with a pulse class
 * (low_power selects the 1.6µs class, else the 3/16 class).
 * @param {number} base
 * @param {number} byte
 * @param {boolean} low_power
 */
export function uart_irda_rx(base, byte, low_power) {
    wasm.uart_irda_rx(base, byte, low_power);
}

/**
 * Pulse class of the last TX byte (scope probe for IrDA mode).
 * @param {number} base
 * @returns {number}
 */
export function uart_irda_tx_class(base) {
    const ret = wasm.uart_irda_tx_class(base);
    return ret;
}

/**
 * Harness = the LIN master: deliver a break frame to the USART at `base`.
 * @param {number} base
 */
export function uart_lin_break(base) {
    wasm.uart_lin_break(base);
}

/**
 * Whether the USART receiver at `base` is muted (RWU set — scope probe
 * for the mute-mode path).
 * @param {number} base
 * @returns {boolean}
 */
export function uart_muted(base) {
    const ret = wasm.uart_muted(base);
    return ret !== 0;
}

/**
 * Queued RX bytes on the USART at `base` (0 when absent).
 * @param {number} base
 * @returns {number}
 */
export function uart_rx_available(base) {
    const ret = wasm.uart_rx_available(base);
    return ret >>> 0;
}

/**
 * Queued RX bytes iff `addr` is a USART RX data seat on this map
 * (DR+0x04 F4-layout, RDR+0x24 wb-layout), else -1. The JS DMA
 * drain's UART RX gate keys on this so wb-layout RX DMA cannot
 * phantom-complete (see Peripherals::uart_rx_available_at).
 * @param {number} addr
 * @returns {number}
 */
export function uart_rx_available_at(addr) {
    const ret = wasm.uart_rx_available_at(addr);
    return ret;
}

/**
 * Inject a received byte into the UART at the given peripheral base address.
 * Returns true if a peripheral was found at that address.
 * @param {number} addr
 * @param {number} byte
 * @returns {boolean}
 */
export function uart_rx_byte(addr, byte) {
    const ret = wasm.uart_rx_byte(addr, byte);
    return ret !== 0;
}

/**
 * Harness = the smartcard: NACK the next transmitted byte.
 * @param {number} base
 */
export function uart_sc_nack(base) {
    wasm.uart_sc_nack(base);
}

/**
 * Smartcard retry counter of the USART at `base` (scope probe).
 * @param {number} base
 * @returns {number}
 */
export function uart_sc_retries(base) {
    const ret = wasm.uart_sc_retries(base);
    return ret;
}

/**
 * Harness = the CTS peer: drive the CTS input of the USART at `base`.
 * With CTSE set, deasserted CTS holds TX (TXE/TC clear, byte dropped).
 * @param {number} base
 * @param {boolean} asserted
 */
export function uart_set_cts(base, asserted) {
    wasm.uart_set_cts(base, asserted);
}

/**
 * Cumulative emitted TX count of the USART at `base` (scope probe for
 * CTSE-hold deltas; bytes are not retained — see usart.rs).
 * @param {number} base
 * @returns {number}
 */
export function uart_tx_len(base) {
    const ret = wasm.uart_tx_len(base);
    return ret >>> 0;
}

/**
 * Internal-DMA progress on the FS block: [in_bytes, out_bytes] moved
 * while GAHBCFG DMAEN was set (firmware polls the EP DMA registers;
 * the harness reads these counters directly).
 * @param {number} ep
 * @returns {BigUint64Array}
 */
export function usb_dma_progress(ep) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.usb_dma_progress(retptr, ep);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU64FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 8, 8);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Simulate enumeration-done at full speed (ENUMDNE + FS speed in DSTS).
 */
export function usb_enumerated() {
    wasm.usb_enumerated();
}

/**
 * Harness: attach a device to the host port at `speed` (HPRT PRTSPD
 * encoding: 0=HS, 1=FS, 2=LS; other values clamp to FS). Sets PRTCONN;
 * the port enables after guest firmware drives HPRT PRTRST.
 * @param {number} speed
 */
export function usb_host_attach(speed) {
    wasm.usb_host_attach(speed);
}

/**
 * Harness: the attached device answers IN on `ep_addr` (USB endpoint
 * address: bit 7 = IN, bits 3:0 = EPNUM) with `data`. Completes the
 * armed matching channel (XFRSIZ residue, PID toggle, XFRC/CHHLT) or
 * queues until firmware arms it.
 * @param {number} ep_addr
 * @param {Uint8Array} data
 */
export function usb_host_in_data(ep_addr, data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.usb_host_in_data(ep_addr, ptr0, len0);
}

/**
 * Harness: arm/clear a STALL answer on `ep_addr`. The next completion
 * attempt in that direction reports HCINT STALL and moves nothing.
 * @param {number} ep_addr
 * @param {boolean} stall
 */
export function usb_host_stall(ep_addr, stall) {
    wasm.usb_host_stall(ep_addr, stall);
}

/**
 * Harness: drain guest-staged OUT bytes for `ep_addr` (bit 7 = 0) from
 * the armed OUT channel. Completes the channel (residue, PID toggle,
 * XFRC/CHHLT). Empty when nothing is armed.
 * @param {number} ep_addr
 * @returns {Uint8Array}
 */
export function usb_host_take_out(ep_addr) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.usb_host_take_out(retptr, ep_addr);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Internal-DMA progress on the HS block.
 * @param {number} ep
 * @returns {BigUint64Array}
 */
export function usb_hs_dma_progress(ep) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.usb_hs_dma_progress(retptr, ep);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU64FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 8, 8);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * Simulate enumeration-done on the HS block (ENUMDNE + HS speed in DSTS).
 */
export function usb_hs_enumerated() {
    wasm.usb_hs_enumerated();
}

/**
 * HS IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
 * @param {number} ep
 * @returns {number}
 */
export function usb_hs_in_status(ep) {
    const ret = wasm.usb_hs_in_status(ep);
    return ret >>> 0;
}

/**
 * Inject an OUT data packet to an HS endpoint.
 * @param {number} ep
 * @param {Uint8Array} data
 */
export function usb_hs_inject_out(ep, data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.usb_hs_inject_out(ep, ptr0, len0);
}

/**
 * Inject an 8-byte SETUP packet to HS EP0.
 * @param {Uint8Array} data
 */
export function usb_hs_inject_setup(data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.usb_hs_inject_setup(ptr0, len0);
}

/**
 * HS OUT transfer status: 0 none, 2 STALL handshake.
 * @param {number} ep
 * @returns {number}
 */
export function usb_hs_out_status(ep) {
    const ret = wasm.usb_hs_out_status(ep);
    return ret >>> 0;
}

/**
 * USB OTG HS (FS-mode personality) host-side test API: same semantics as
 * the FS exports above, driven against the HS block (0x40040000, IRQ 77).
 * Each falls back to the FS block when no HS slot exists.
 * Simulate a USB bus reset on the HS block.
 */
export function usb_hs_reset() {
    wasm.usb_hs_reset();
}

/**
 * Harness = the cable on the HS block.
 * @param {boolean} present
 */
export function usb_hs_set_vbus(present) {
    wasm.usb_hs_set_vbus(present);
}

/**
 * Drain a completed HS device-to-host IN blob.
 * @param {number} ep
 * @returns {Uint8Array}
 */
export function usb_hs_take_in(ep) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.usb_hs_take_in(retptr, ep);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * HS microframe index for the HS block.
 * @returns {number}
 */
export function usb_hs_uframe() {
    const ret = wasm.usb_hs_uframe();
    return ret >>> 0;
}

/**
 * ULPI rate for the HS block.
 * @returns {number}
 */
export function usb_hs_ulpi_rate() {
    const ret = wasm.usb_hs_ulpi_rate();
    return ret >>> 0;
}

/**
 * IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
 * @param {number} ep
 * @returns {number}
 */
export function usb_in_status(ep) {
    const ret = wasm.usb_in_status(ep);
    return ret >>> 0;
}

/**
 * Inject an OUT data packet to an endpoint.
 * @param {number} ep
 * @param {Uint8Array} data
 */
export function usb_inject_out(ep, data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.usb_inject_out(ep, ptr0, len0);
}

/**
 * Inject an 8-byte SETUP packet to EP0.
 * @param {Uint8Array} data
 */
export function usb_inject_setup(data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.usb_inject_setup(ptr0, len0);
}

/**
 * OUT transfer status: 0 none, 2 STALL handshake (OUT has no data-ready
 * slot — reception completes via the endpoint interrupt).
 * @param {number} ep
 * @returns {number}
 */
export function usb_out_status(ep) {
    const ret = wasm.usb_out_status(ep);
    return ret >>> 0;
}

/**
 * USB OTG FS host-side test API (the harness plays USB host; see
 * peripherals/usb.rs). Drive reset -> enum-done -> SETUP/OUT inject,
 * and drain device-to-host IN blobs with usb_take_in.
 * Simulate a USB bus reset: fresh device session, USBRST latched.
 */
export function usb_reset() {
    wasm.usb_reset();
}

/**
 * Harness = the cable: plug/unplug VBUS on the FS block (default present).
 * Unplug suspends the device, stops SOF, latches SEDET + BSVLD clear.
 * @param {boolean} present
 */
export function usb_set_vbus(present) {
    wasm.usb_set_vbus(present);
}

/**
 * Drain a completed device-to-host IN blob (empty = none pending;
 * check usb_in_status first to tell ZLP apart).
 * @param {number} ep
 * @returns {Uint8Array}
 */
export function usb_take_in(ep) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.usb_take_in(retptr, ep);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * HS microframe index (DSTS FNSOF low 3 bits, 0..7) for the FS block
 * (always 0 — FS has 1 ms frames, no microframes).
 * @returns {number}
 */
export function usb_uframe() {
    const ret = wasm.usb_uframe();
    return ret >>> 0;
}

/**
 * ULPI PHY packet wire rate in Mbit/s (480 HS / 12 FS) for the FS block.
 * @returns {number}
 */
export function usb_ulpi_rate() {
    const ret = wasm.usb_ulpi_rate();
    return ret >>> 0;
}

/**
 * Mark enumeration done on the WB block (FNR frame counter starts).
 */
export function usbwb_enumerated() {
    wasm.usbwb_enumerated();
}

/**
 * WB IN transfer status: 0 none, 1 data ready, 2 STALL handshake.
 * @param {number} ep
 * @returns {number}
 */
export function usbwb_in_status(ep) {
    const ret = wasm.usbwb_in_status(ep);
    return ret >>> 0;
}

/**
 * Inject an OUT data packet to a WB endpoint.
 * @param {number} ep
 * @param {Uint8Array} data
 */
export function usbwb_inject_out(ep, data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.usbwb_inject_out(ep, ptr0, len0);
}

/**
 * Inject an 8-byte SETUP packet to WB EP0.
 * @param {Uint8Array} data
 */
export function usbwb_inject_setup(data) {
    const ptr0 = passArray8ToWasm0(data, wasm.__wbindgen_export2);
    const len0 = WASM_VECTOR_LEN;
    wasm.usbwb_inject_setup(ptr0, len0);
}

/**
 * WB OUT transfer status: 0 none, 2 STALL handshake.
 * @param {number} ep
 * @returns {number}
 */
export function usbwb_out_status(ep) {
    const ret = wasm.usbwb_out_status(ep);
    return ret >>> 0;
}

/**
 * WB55 USB device (F1-style @0x40006800; see peripherals/usb_wb.rs)
 * host-side test API: the harness plays USB host exactly like `usb_*`
 * above, against the WB block instead of the DWC2 OTG block.
 * Simulate a USB bus reset on the WB block (ISTR.RESET latched).
 */
export function usbwb_reset() {
    wasm.usbwb_reset();
}

/**
 * Drain a completed WB device-to-host IN blob (empty = none pending;
 * check usbwb_in_status first to tell a ZLP apart).
 * @param {number} ep
 * @returns {Uint8Array}
 */
export function usbwb_take_in(ep) {
    try {
        const retptr = wasm.__wbindgen_add_to_stack_pointer(-16);
        wasm.usbwb_take_in(retptr, ep);
        var r0 = getDataViewMemory0().getInt32(retptr + 4 * 0, true);
        var r1 = getDataViewMemory0().getInt32(retptr + 4 * 1, true);
        var v1 = getArrayU8FromWasm0(r0, r1).slice();
        wasm.__wbindgen_export(r0, r1 * 1, 1);
        return v1;
    } finally {
        wasm.__wbindgen_add_to_stack_pointer(16);
    }
}

/**
 * @returns {boolean}
 */
export function wwdg_reset_flag() {
    const ret = wasm.wwdg_reset_flag();
    return ret !== 0;
}
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg___wbindgen_throw_344f42d3211c4765: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbg_error_a6fa202b58aa1cd3: function(arg0, arg1) {
            let deferred0_0;
            let deferred0_1;
            try {
                deferred0_0 = arg0;
                deferred0_1 = arg1;
                console.error(getStringFromWasm0(arg0, arg1));
            } finally {
                wasm.__wbindgen_export(deferred0_0, deferred0_1, 1);
            }
        },
        __wbg_new_227d7c05414eb861: function() {
            const ret = new Error();
            return addHeapObject(ret);
        },
        __wbg_stack_3b0d974bbf31e44f: function(arg0, arg1) {
            const ret = getObject(arg1).stack;
            const ptr1 = passStringToWasm0(ret, wasm.__wbindgen_export2, wasm.__wbindgen_export3);
            const len1 = WASM_VECTOR_LEN;
            getDataViewMemory0().setInt32(arg0 + 4 * 1, len1, true);
            getDataViewMemory0().setInt32(arg0 + 4 * 0, ptr1, true);
        },
        __wbindgen_cast_0000000000000001: function(arg0, arg1) {
            // Cast intrinsic for `Ref(String) -> Externref`.
            const ret = getStringFromWasm0(arg0, arg1);
            return addHeapObject(ret);
        },
        __wbindgen_object_drop_ref: function(arg0) {
            takeObject(arg0);
        },
    };
    return {
        __proto__: null,
        "./stm32_periph_wasm_bg.js": import0,
    };
}

const TbFlatOutFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_tbflatout_free(ptr, 1));
const WasmCpuFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_wasmcpu_free(ptr, 1));

function addHeapObject(obj) {
    if (heap_next === heap.length) heap.push(heap.length + 1);
    const idx = heap_next;
    heap_next = heap[idx];

    heap[idx] = obj;
    return idx;
}

function dropObject(idx) {
    if (idx < 1028) return;
    heap[idx] = heap_next;
    heap_next = idx;
}

function getArrayU16FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint16ArrayMemory0().subarray(ptr / 2, ptr / 2 + len);
}

function getArrayU32FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint32ArrayMemory0().subarray(ptr / 4, ptr / 4 + len);
}

function getArrayU64FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getBigUint64ArrayMemory0().subarray(ptr / 8, ptr / 8 + len);
}

function getArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

let cachedBigUint64ArrayMemory0 = null;
function getBigUint64ArrayMemory0() {
    if (cachedBigUint64ArrayMemory0 === null || cachedBigUint64ArrayMemory0.byteLength === 0) {
        cachedBigUint64ArrayMemory0 = new BigUint64Array(wasm.memory.buffer);
    }
    return cachedBigUint64ArrayMemory0;
}

let cachedDataViewMemory0 = null;
function getDataViewMemory0() {
    if (cachedDataViewMemory0 === null || cachedDataViewMemory0.buffer.detached === true || (cachedDataViewMemory0.buffer.detached === undefined && cachedDataViewMemory0.buffer !== wasm.memory.buffer)) {
        cachedDataViewMemory0 = new DataView(wasm.memory.buffer);
    }
    return cachedDataViewMemory0;
}

function getStringFromWasm0(ptr, len) {
    return decodeText(ptr >>> 0, len);
}

let cachedUint16ArrayMemory0 = null;
function getUint16ArrayMemory0() {
    if (cachedUint16ArrayMemory0 === null || cachedUint16ArrayMemory0.byteLength === 0) {
        cachedUint16ArrayMemory0 = new Uint16Array(wasm.memory.buffer);
    }
    return cachedUint16ArrayMemory0;
}

let cachedUint32ArrayMemory0 = null;
function getUint32ArrayMemory0() {
    if (cachedUint32ArrayMemory0 === null || cachedUint32ArrayMemory0.byteLength === 0) {
        cachedUint32ArrayMemory0 = new Uint32Array(wasm.memory.buffer);
    }
    return cachedUint32ArrayMemory0;
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

function getObject(idx) { return heap[idx]; }

let heap = new Array(1024).fill(undefined);
heap.push(undefined, null, true, false);

let heap_next = heap.length;

function isLikeNone(x) {
    return x === undefined || x === null;
}

function passArray16ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 2, 2) >>> 0;
    getUint16ArrayMemory0().set(arg, ptr / 2);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passArray32ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 4, 4) >>> 0;
    getUint32ArrayMemory0().set(arg, ptr / 4);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passArray8ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 1, 1) >>> 0;
    getUint8ArrayMemory0().set(arg, ptr / 1);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passStringToWasm0(arg, malloc, realloc) {
    if (realloc === undefined) {
        const buf = cachedTextEncoder.encode(arg);
        const ptr = malloc(buf.length, 1) >>> 0;
        getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
        WASM_VECTOR_LEN = buf.length;
        return ptr;
    }

    let len = arg.length;
    let ptr = malloc(len, 1) >>> 0;

    const mem = getUint8ArrayMemory0();

    let offset = 0;

    for (; offset < len; offset++) {
        const code = arg.charCodeAt(offset);
        if (code > 0x7F) break;
        mem[ptr + offset] = code;
    }
    if (offset !== len) {
        if (offset !== 0) {
            arg = arg.slice(offset);
        }
        ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
        const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
        const ret = cachedTextEncoder.encodeInto(arg, view);

        offset += ret.written;
        ptr = realloc(ptr, len, offset, 1) >>> 0;
    }

    WASM_VECTOR_LEN = offset;
    return ptr;
}

function takeObject(idx) {
    const ret = getObject(idx);
    dropObject(idx);
    return ret;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(ptr, len) {
    numBytesDecoded += len;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true });
        cachedTextDecoder.decode();
        numBytesDecoded = len;
    }
    return cachedTextDecoder.decode(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

const cachedTextEncoder = new TextEncoder();

if (!('encodeInto' in cachedTextEncoder)) {
    cachedTextEncoder.encodeInto = function (arg, view) {
        const buf = cachedTextEncoder.encode(arg);
        view.set(buf);
        return {
            read: arg.length,
            written: buf.length
        };
    };
}

let WASM_VECTOR_LEN = 0;

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedBigUint64ArrayMemory0 = null;
    cachedDataViewMemory0 = null;
    cachedUint16ArrayMemory0 = null;
    cachedUint32ArrayMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = module.ok && expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;


    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('stm32_periph_wasm_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };
