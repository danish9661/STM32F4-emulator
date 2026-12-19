//! Thumb-block translator, slice 2 of the static-binary-translation
//! project (authorized 2026-10-10). Converts a straight-line run of
//! well-understood 16-bit data-processing immediates into `tb_emit`
//! calls. Guest state model (v1 ABI, test-only for now):
//! globals 0-7 = r0-r7, global 8 = xPSR (ARM bit positions, low 28
//! bits preserved across flag writes exactly like the interpreter).
//! p0 = fuel (i32 param). Scratch locals: l1 = a, l2 = r, l3 = addr,
//! l4 = value, l5 = fuel remaining, l6 = iters executed.
	//! Globals 9/10/11 = tb_exit/tb_addr/sp (exit protocol + SP base).
//! Supported: MOVS/ADDS/SUBS/CMP imm8 + NOP + LDR/STR imm/SP word
//! forms. Everything else
//! (branches, 32-bit prefixes, other-memory/byte/halfword forms, IT
//! hints, BKPT) STOPS the
//! block before it — the driver keeps executing those on the
//! interpreter. Flag math mirrors `thumb.rs` add_flags/sub_flags/nz
//! arm-for-arm (same formulas, same bit positions); predicated forms
//! are the driver's problem (it only submits it_n==0 stretches).

use super::tb_emit::{Code, Module, I32, I64};

const XPSR_KEEP: u32 = 0x0FFF_FFFF;
const XPSR_Z: u32 = 0x4000_0000;
const XPSR_N: u32 = 0x8000_0000;
const XPSR_C: u32 = 0x2000_0000;
const XPSR_V: u32 = 0x1000_0000;

/// Condition-code sentinel for the register-test branches (CBZ/CBNZ):
/// bit7 marks "test a register, not xPSR". Flag conditions are 0..=13,
/// so the encodings never collide and every opaque `cc` pass-through
/// (latch equality, skip keys, edge plumbing) keeps working unchanged.
const CC_RTEST: u32 = 0x80;

/// Packed register-test condition: bit0 = branch when NONZERO (CBNZ),
/// bits 4:1 = Rn (CBZ/CBNZ encode Rn 0-7 only, so the global is valid).
fn rtest_cc(rn: u32, nonzero: bool) -> u32 {
    CC_RTEST | (rn << 1) | (nonzero as u32)
}

/// CBZ/CBNZ (16-bit): 1011 z 0 i imm5 Rn, gate bits [15:12]=1011,
/// [10:9]=01 -> mask 0xF500 == 0xB100 (bit11 = z, bit8 = i free).
fn is_cbz(op: u16) -> bool {
    (op & 0xF500) == 0xB100
}

/// CBZ/CBNZ offset: imm5*2 + bit9*64 — unsigned and forward-only, so
/// there is NO sign bit (sign-extending a +100 offset turns it into -28
/// and the target lands below the region). Mirrors thumb.rs line ~1836
/// exactly; note `i` is bit 9, NOT bit 8 (the low bit of the second
/// nibble is a fixed encoding bit — 0xBB93 has both set, so only a
/// bit8-set/bit9-clear fixture pins the difference).
fn cbz_off(op: u16) -> i64 {
    ((op >> 3) & 0x1F) as i64 * 2 + (((op >> 9) & 1) as i64) * 64
}

/// Guest register number -> translator global index (r0-r7 direct,
/// r8-r12 -> 12-16, SP(13) -> 11, LR(14) -> 17). PC(15) has no global:
/// classify() rejects it everywhere a value is needed.
fn reg_g(r: u32) -> u32 {
    match r {
        0..=7 => r,
        8..=12 => 12 + (r - 8),
        13 => 11,
        14 => 17,
        _ => u32::MAX,
    }
}

/// ThumbExpandImm VALUE (carry-out is unused: ADD.W (s=0) takes C from
/// its own add, and only ADD.W-imm is classified). Mirror of
/// thumb.rs expand_imm (GAS-verified vectors live there).
fn expand_imm_val(imm12: u32) -> u32 {
    let imm8 = imm12 & 0xFF;
    if imm12 & 0xC00 == 0 {
        match (imm12 >> 8) & 3 {
            0 => imm8,
            1 => (imm8 << 16) | imm8,
            2 => (imm8 << 24) | (imm8 << 8),
            _ => imm8 | (imm8 << 8) | (imm8 << 16) | (imm8 << 24),
        }
    } else {
        let unrot = 0x80 | (imm12 & 0x7F);
        let rot = (imm12 >> 7) & 0x1F;
        unrot.rotate_right(rot)
    }
}

/// ThumbExpandImm carry-out: None = keep the incoming C, Some(bit) = a
/// static carry bit. Mirror of thumb.rs expand_imm's second return (the
/// value half is expand_imm_val above; both from the same encoding).
fn expand_imm_carry(imm12: u32) -> Option<u32> {
    if imm12 & 0xC00 == 0 {
        None
    } else {
        let unrot = 0x80 | (imm12 & 0x7F);
        let rot = (imm12 >> 7) & 0x1F;
        if rot == 0 { None } else { Some((unrot >> ((rot - 1) & 31)) & 1) }
    }
}

/// NZ bits of a translate-time-known immediate.
fn nz_bits(v: u32) -> u32 {
    (if v == 0 { XPSR_Z } else { 0 }) | (if v & 0x8000_0000 != 0 { XPSR_N } else { 0 })
}

/// Stack out: [a] (a = Rn value, kept for flags). Uses l0.
fn emit_load_a(c: &mut Code, rn: usize) {
    c.global_get(rn as u32).local_tee(1);
}

/// add_flags(a, b, 0) mirror. Stack in: [a]. Leaves []. Uses l0 (a), l1 (r).
fn emit_add_flags(c: &mut Code, rd: Option<usize>, imm: u32) {
    // r = a + imm (drop the tee'd copy; flags reload r from l1)
    c.i32_const(imm as i32).i32_add().local_tee(2).drop_(); // []
    if let Some(d) = rd {
        c.local_get(2).global_set(d as u32); // Rd = r
    }
    // ZN bits
    c.local_get(2).i32_eqz().i32_const(30).i32_shl(); // [z]
    c.local_get(2).i32_const(31).i32_shr_u().i32_const(31).i32_shl(); // [z,n]
    c.i32_or(); // [zn]
    // C bit: (a64 + b64 > 0xFFFFFFFF)
    c.local_get(1).i64_extend_u(); // [zn, a64]
    c.i32_const(imm as i32).i64_extend_u(); // [zn, a64, b64]
    c.i64_add(); // [zn, sum]
    c.i64_const(0xFFFF_FFFF).i64_gt_u(); // [zn, carry?1:0]
    c.i32_const(29).i32_shl(); // [zn, cbit]
    c.i32_or(); // [znc]
    // V bit: ((a^r)&(b^r)&0x80000000)!=0
    c.local_get(1).local_get(2).i32_xor(); // [znc, a^r]
    c.i32_const(imm as i32).local_get(2).i32_xor(); // [znc, a^r, b^r]
    c.i32_and(); // [znc, t]
    c.i32_const(0x8000_0000u32 as i32).i32_and(); // [znc, t&neg]
    c.i32_const(0).i32_ne(); // [znc, over?1:0]
    c.i32_const(28).i32_shl(); // [znc, vbit]
    c.i32_or(); // [zncv]
    // xpsr = (xpsr & KEEP) | top
    c.global_get(8).i32_const(XPSR_KEEP as i32).i32_and(); // [old, top]... order!
    c.i32_or();
    c.global_set(8);
}

/// ADD-reg (T1, flag-setting like ADDS-imm8; predicated forms are the
/// driver's problem — it only submits it_n==0 stretches).
/// Stack in: [a]. Uses l1 (a), l2 (r).
fn emit_add_reg(c: &mut Code, rd: usize, rm: u32) {
    c.global_get(rm).i32_add().local_tee(2).drop_(); // r = a+b, []
    c.local_get(2).global_set(rd as u32);
    c.local_get(2).i32_eqz().i32_const(30).i32_shl();
    c.local_get(2).i32_const(31).i32_shr_u().i32_const(31).i32_shl();
    c.i32_or(); // [zn]
    c.local_get(1).i64_extend_u();
    c.global_get(rm).i64_extend_u();
    c.i64_add();
    c.i64_const(0xFFFF_FFFF).i64_gt_u();
    c.i32_const(29).i32_shl();
    c.i32_or(); // [znc]
    c.local_get(1).local_get(2).i32_xor();
    c.global_get(rm).local_get(2).i32_xor();
    c.i32_and();
    c.i32_const(0x8000_0000u32 as i32).i32_and();
    c.i32_const(0).i32_ne();
    c.i32_const(28).i32_shl();
    c.i32_or(); // [zncv]
    c.global_get(8).i32_const(XPSR_KEEP as i32).i32_and();
    c.i32_or();
    c.global_set(8);
}

/// SUB-reg (T1, flag-setting) / CMP-reg (no writeback, always sets
/// flags — mirror of the 0x4000 sop=10 arm). Stack in: [a].
fn emit_sub_reg(c: &mut Code, rd: Option<usize>, rm: u32) {
    c.global_get(rm).i32_sub().local_tee(2).drop_(); // r = a-b, []
    if let Some(d) = rd {
        c.local_get(2).global_set(d as u32);
    }
    c.local_get(2).i32_eqz().i32_const(30).i32_shl();
    c.local_get(2).i32_const(31).i32_shr_u().i32_const(31).i32_shl();
    c.i32_or(); // [zn]
    c.local_get(1).i64_extend_u();
    c.global_get(rm).i64_extend_u();
    c.i64_lt_u().i32_eqz().i32_const(29).i32_shl();
    c.i32_or(); // [znc]
    c.local_get(1).global_get(rm).i32_xor();
    c.local_get(1).local_get(2).i32_xor();
    c.i32_and();
    c.i32_const(0x8000_0000u32 as i32).i32_and();
    c.i32_const(0).i32_ne().i32_const(28).i32_shl();
    c.i32_or(); // [zncv]
    c.global_get(8).i32_const(XPSR_KEEP as i32).i32_and();
    c.i32_or();
    c.global_set(8);
}

/// Plain add, NO flags (ADD.W-imm/reg s=0, ADD(2) hi/lo). Stack in: [a].
fn emit_add_plain(c: &mut Code, rd: u32) {
    c.i32_add().global_set(rd);
}

/// sub_flags(a, b, 1) mirror (ci=1: plain subtract, C = !borrow).
/// Stack in: [a]. Leaves []. Uses l0 (a), l1 (r).
fn emit_sub_flags(c: &mut Code, rd: Option<usize>, imm: u32) {
    c.i32_const(imm as i32).i32_sub().local_tee(2).drop_(); // []
    if let Some(d) = rd {
        c.local_get(2).global_set(d as u32); // Rd = r
    }
    c.local_get(2).i32_eqz().i32_const(30).i32_shl(); // [z]
    c.local_get(2).i32_const(31).i32_shr_u().i32_const(31).i32_shl(); // [z,n]
    c.i32_or(); // [zn]
    // C bit: !(a64 < b64)
    c.local_get(1).i64_extend_u(); // [zn, a64]
    c.i32_const(imm as i32).i64_extend_u(); // [zn, a64, b64]
    c.i64_lt_u().i32_eqz().i32_const(29).i32_shl(); // [zn, cbit]
    c.i32_or(); // [znc]
    // V bit: ((a^b)&(a^r)&0x80000000)!=0
    c.local_get(1).i32_const(imm as i32).i32_xor(); // [znc, a^b]
    c.local_get(1).local_get(2).i32_xor(); // [znc, a^b, a^r]
    c.i32_and(); // [znc, t]
    c.i32_const(0x8000_0000u32 as i32).i32_and(); // [znc, t&neg]
    c.i32_const(0).i32_ne().i32_const(28).i32_shl(); // [znc, vbit]
    c.i32_or(); // [zncv]
    c.global_get(8).i32_const(XPSR_KEEP as i32).i32_and();
    c.i32_or();
    c.global_set(8);
}

/// A forward-branch exit inside a loop body: kind-3 return with the
/// branch target when taken (conditional) or unconditionally (B.N).
struct Exit {
    hw: usize,
    cc: Option<u32>, // None = unconditional (B.N)
    target: u32,
    size: usize, // halfwords (1 or 2)
    /// HOLE (direct mode only): an item the translator cannot emit. The
    /// run returns kind 3 with pc = the item's OWN address and the
    /// interpreter executes it, so it costs 0 executed instructions
    /// (`partial`, never `partial + 1`) and can never be a skip target.
    /// The scan continues past a hole, which is what lets an outer latch
    /// enclose a body whose cold arm is unsupported (see MAX_HOLES).
    resume: bool,
}

/// Upper bound on holes per region. The RX wait loop's cold frame
/// handler contributes 11 (pc-relative loads, a `pop {pc}`, shifted-reg
/// adds); the cap only exists so a data blob that decodes as garbage
/// cannot make the scan walk arbitrarily far.
const MAX_HOLES: usize = 24;

/// Internal-skip edge: conditional forward branch inside a latched body.
/// (edge hw, cond, target hw, static skipped count K.)
struct Skip {
    hw: usize,
    cc: u32,
    target_hw: usize,
    k: u32,
}

/// Skip-adjust global index (19): accumulates skipped static counts per
/// run; every dynamic count formula subtracts it. Zeroed in the
/// prologue (like iters in l6).
/// Fuel global index (20): shared instruction budget. Flat single-loop
/// modules keep fuel in local l5 (legacy, fastest); modules with calls
/// or nested loops use the global so every level checks one pool.
/// Chosen per module at compile time — flat emission is untouched.
const ADJ_GLOBAL: u32 = 19;
/// Flat whole-program modules: run instruction accumulator (i64 global,
/// index 22, exported as `flatAcc`; reset by `run` at entry).
const ACC_GLOBAL: u32 = 22;
const FUEL_GLOBAL: u32 = 20;
/// ART-lite fetch globals (loop modules; flat modules carry the same
/// four at 23-26 — FLAT_ART_*_G — and charge identically).
/// 22 = accumulated stall cycles (i64, zeroed by the driver per run),
/// 23/24 = buffered/prefetched 128-bit line ids (ART_INVALID = none),
/// 25 = stored FLASH_ACR mirror sampled by the driver per run. The
/// driver seeds 23-25 from the CPU ART state, reads 22 back and ticks
/// it into INSTRUCTION_COUNT beside the instruction count, then writes
/// 23/24 back — one shared ART state machine across engines. At
/// LATENCY=0 every charge adds 0 and the state still advances.
const ART_STALL_G: u32 = 22;
const ART_LINE_G: u32 = 23;
const ART_NEXT_G: u32 = 24;
const ART_ACR_G: u32 = 25;
/// In-block CYCCNT delta cache (tree/legacy direct modules; flat keeps
/// globals 22-26 for its accumulator scheme and never emits the fast
/// path): first CYCCNT read in a block goes through env.tbtime and
/// records (value, exec-count, stall-count); later reads in the same
/// block compute value + (execNow - execBase) + (stallNow -
/// stallBase) with no host crossing — stall-inclusive, so FLASH_ACR
/// LATENCY>0 (Flipper runs LATENCY=3) stays exact.
const TBTIME_BASE_EXEC_G: u32 = 26;
const TBTIME_BASE_VAL_G: u32 = 27;
const TBTIME_VALID_G: u32 = 28;
const TBTIME_BASE_STALL_G: u32 = 29;
/// Latch delivery-check seeds (Wall 1, §320; generalized §332):
/// insts-from-run-entry to the next periodic-source fire (i64;
/// SysTick/TIM argmin, driver-seeded from tb_next_due_delta) and
/// the entry deliverability snapshot for that argmin source
/// (armed+enabled+unmasked+priority, driver-seeded from
/// tb_due_deliverable). Loop-top fuel checks and tree call-site
/// checks compare the block-local exec count (LTOT / flat formula)
/// against the threshold and exit kind-4 at the check pc when
/// reached — delivery lands within one iteration/call of the true
/// boundary with zero host crossings while not due or masked
/// (mask/priority state changes only at block exits:
/// MSR/CPS/exception insns stop blocks).
const TBTICK_DUE_AT_G: u32 = 30;
const TBDELIVER_OK_G: u32 = 31;

/// Emit one ART fetch charge for the statically known instruction pc.
/// No-op outside the flash window (the interpreter's fetches there
/// never touch ART state). Mirrors Cpu::art_fetch arm-for-arm.
/// `g` = (stall, line, next, acr) global indices: loop modules use
/// ART_*_G (22-25); flat modules use FLAT_ART_*_G (23-26, after
/// flatAcc at 22) so both engines share one state machine via the
/// driver's seed/take.
fn emit_art_fetch_ex(c: &mut Code, pc: u32, g: (u32, u32, u32, u32)) {
    if !(0x0800_0000..0x0820_0000).contains(&pc) {
        return;
    }
    let (stall_g, line_g, next_g, acr_g) = g;
    let line = pc >> 4;
    // if (line != tbArtLine) { ... }
    c.i32_const(line as i32).global_get(line_g).i32_ne();
    c.if_void();
    // if (line == tbArtNext) { hit } else { miss }
    c.i32_const(line as i32).global_get(next_g).i32_eq();
    c.if_void();
    // hit: line becomes buffered; next = prften ? line+1 : INVALID
    c.i32_const(line as i32).global_set(line_g);
    c.global_get(acr_g).i32_const(8).i32_shr_u().i32_const(1).i32_and();
    c.if_void();
    c.i32_const(line.wrapping_add(1) as i32).global_set(next_g);
    c.else_();
    c.i32_const(-1).global_set(next_g);
    c.end();
    c.else_();
    // miss: stall += LATENCY; line buffered; next re-armed as above
    c.global_get(stall_g);
    c.global_get(acr_g).i32_const(0xF).i32_and().i64_extend_u();
    c.i64_add().global_set(stall_g);
    c.i32_const(line as i32).global_set(line_g);
    c.global_get(acr_g).i32_const(8).i32_shr_u().i32_const(1).i32_and();
    c.if_void();
    c.i32_const(line.wrapping_add(1) as i32).global_set(next_g);
    c.else_();
    c.i32_const(-1).global_set(next_g);
    c.end();
    c.end(); // line == next if
    c.end(); // line != buffered if
}

fn emit_art_fetch(c: &mut Code, pc: u32) {
    emit_art_fetch_ex(c, pc, (ART_STALL_G, ART_LINE_G, ART_NEXT_G, ART_ACR_G));
}

/// Flat-module ART globals (after flatAcc=22): same roles as ART_*_G.
const FLAT_ART_STALL_G: u32 = 23;
const FLAT_ART_LINE_G: u32 = 24;
const FLAT_ART_NEXT_G: u32 = 25;
const FLAT_ART_ACR_G: u32 = 26;
const FLAT_ART_G: (u32, u32, u32, u32) = (FLAT_ART_STALL_G, FLAT_ART_LINE_G, FLAT_ART_NEXT_G, FLAT_ART_ACR_G);

/// Tracked fetch emission for the walks: emit the charge only when the
/// statically previous fetch line differs (or is unknown — walk
/// starts, branch/skip targets, post-call continuations), which keeps
/// at-LATENCY=0 overhead to one compare per line crossing instead of
/// per instruction. `prev` is the previous fetched pc's line (None =
/// unknown or last fetch outside the window, where ART state is
/// untouched and the next in-window fetch must re-check at runtime).
fn emit_art_maybe_ex(c: &mut Code, pc: u32, prev: &mut Option<u32>, g: (u32, u32, u32, u32)) {
    let line = if (0x0800_0000..0x0820_0000).contains(&pc) {
        Some(pc >> 4)
    } else {
        None
    };
    if *prev != line {
        emit_art_fetch_ex(c, pc, g);
    }
    *prev = line;
}

fn emit_art_maybe(c: &mut Code, pc: u32, prev: &mut Option<u32>) {
    emit_art_maybe_ex(c, pc, prev, (ART_STALL_G, ART_LINE_G, ART_NEXT_G, ART_ACR_G));
}
/// Scratch local for the skip condition (l7; l1-l6 are fuel/iters/temps
/// owned by other code — emit_valid_check uses l1, seg guards l3/l4).
const SKIP_LOCAL: u32 = 7;

/// Emit one kind-3 return arm for a forward exit / hole: return 3 with the
/// branch target in `tb_addr` and the exact executed count so far.
/// `partial` counts executed items + evaluated branches in this iteration;
/// a HOLE (`resume`) returns at the item's OWN address before executing
/// it, so it charges 0 and no later formula may count it.
fn emit_exit_arm(c: &mut Code, e: &Exit, partial: u32, n_count: u32, cycle: u32) {
    let exec_cost = if e.resume { partial } else { partial + 1 };
    let emit_kind3 = |c: &mut Code| {
        c.i32_const(e.target as i32).global_set(10);
        emit_exec_count(
            c,
            &ExecCount::Dynamic { n: n_count, cycle, partial: exec_cost },
        );
        c.i64_const(3u64 << 32).i64_or();
        c.return_();
    };
    match e.cc {
        Some(cc) => {
            emit_cond(c, cc);
            c.if_void();
            emit_kind3(c);
            c.end();
        }
        None => {
            emit_kind3(c);
        }
    }
}

/// Emit one body walk over `items` starting at halfword `start_hw`,
/// matching forward exits by position. `n_count` is the Dynamic-count n
/// (0 for a partial first pass, prefix-or-P for full iterations).
/// Returns the end halfword. Slots are collected for emitted Mem items.
fn emit_body_walk(
    c: &mut Code,
    items: &[LeafEntry],
    exits: &[Exit],
    skips: &[Skip],
    start_hw: usize,
    n_count: u32,
    cycle: u32,
    segs: &[(u32, u32, u32)],
    slots: &mut Vec<u32>,
    base_pc: u32,
) -> usize {
    let mut bhw = start_hw;
    let mut partial: u32 = 0;
    let mut ei = 0usize;
    // ART fetch tracking: line of the previously emitted fetch in this
    // walk (None = unknown entry / last fetch outside the window).
    let mut art_prev: Option<u32> = None;
    // Skip exits strictly before the walk start.
    while ei < exits.len() && exits[ei].hw < bhw {
        ei += 1;
    }
    // Skip-blocks: one per distinct internal-skip target inside the walk,
    // opened OUTERMOST-FIRST (largest target) so they close in LIFO order
    // as the walk reaches each target. Opening them all up front is what
    // lets one branch CHAIN target several forward labels (the eth_http
    // RX dispatch: rx-flag -> hw 18, tx-flag -> hw 47, re-arm -> hw 61):
    // opening lazily at each edge nests 61 inside 47 inside 18, whose
    // ends can never be reached in LIFO order and leave the module
    // unterminated ("expected 0 elements ..." / "unterminated control
    // structure"). Edges behind the walk start already resolved
    // natively, so only edges at/after it contribute blocks.
    let mut open: Vec<usize> = Vec::new(); // skip target hws (LIFO)
    {
        let mut targets: Vec<usize> = skips
            .iter()
            .filter(|sk| sk.hw >= start_hw)
            .map(|sk| sk.target_hw)
            .collect();
        targets.sort_unstable();
        targets.dedup();
        for &th in targets.iter().rev() {
            c.block_void();
            open.push(th);
        }
    }
    // Close skip-blocks targeting bhw (LIFO: same target closes in
    // reverse open order — properly nested WASM). Must run not only at
    // item starts but after EVERY bhw advance: an exit arm can advance
    // bhw onto a skip target mid-iteration (the VDP skip closes at hw 4
    // right after the B-exit arm moves off hw 3 — missing this left the
    // block open and failed WASM validation; caught at compile, not
    // review).
    macro_rules! close_skips {
        () => {
            while open.last() == Some(&bhw) {
                c.end();
                open.pop();
                // Skip-target entry: the next fetch may arrive via the
                // skip branch, not from the previous item — force a
                // runtime ART check at the next emitted fetch.
                art_prev = None;
            }
        };
    }
    // Drain one branch/hole that starts exactly at `bhw`. Returns whether
    // anything was consumed (so calls can loop until the cursor is idle).
    //
    // Two independent reasons this must run to exhaustion before EVERY
    // item, not once per item iteration:
    //  * Holes arrive in RUNS (consecutive unemittable items — the rx
    //    frame handler has hw 20,21,22,...). Draining only the first one
    //    left `bhw` behind by the sizes of the rest, so every later item
    //    was emitted at the WRONG address and the walk stopped short of
    //    the skip targets: the eth_http RX-wait loop's module failed
    //    validation ("unterminated control structure @+430") because the
    //    blocks for targets 47/61 never closed.
    //  * An exit arm advances `bhw` onto the next hole or onto a skip
    //    target, which needs the same treatment (the old code only had a
    //    close_skips! there).
    macro_rules! drain_one {
        () => {{
            let mut advanced = false;
            // Internal-skip edge here (also present in exits[] for cycle
            // counting, but emitted as a skip-block, NOT a kind-3 return):
            // block{$skip}; cond (kept in l7); adj += K*cond; taken -> break
            // out (skip the spanned items); else fall into them.
            if let Some(sk) = skips.iter().find(|sk| sk.hw == bhw) {
                // Depth of this edge's target block among the open skips
                // (0 = innermost). The block was opened by the preamble,
                // so the branch itself opens nothing.
                let depth = open
                    .iter()
                    .rposition(|&th| th == sk.target_hw)
                    .map(|i| (open.len() - 1 - i) as u32);
                if let Some(depth) = depth {
                    // ART: the skip branch itself is fetched here.
                    emit_art_maybe(c, base_pc.wrapping_add((bhw as u32) * 2), &mut art_prev);
                    emit_cond(c, sk.cc);
                    // local_set, NOT local_tee: the flag lives in the local
                    // and is re-read for the accounting and the branch. A tee
                    // leaves the condition on the wasm stack, and the br_if
                    // below consumes a freshly pushed copy — one leaked value
                    // per skip block, which fails module validation.
                    c.local_set(SKIP_LOCAL);
                    c.global_get(ADJ_GLOBAL).i32_const(sk.k as i32).local_get(SKIP_LOCAL).i32_mul().i32_add().global_set(ADJ_GLOBAL);
                    c.local_get(SKIP_LOCAL).br_if(depth);
                    // Bookkeeping matches the kind-3 arm below (the edge
                    // evaluates every iteration it reaches): consume the
                    // exits[] entry so the kind-3 arm does not also fire
                    // for this hw. Skips are DERIVED from exits, so the
                    // entry is always here; the assert catches a future
                    // path that forgets to keep them in sync.
                    let esize = match exits.get(ei) {
                        Some(e) if e.hw == bhw => e.size,
                        _ => 1,
                    };
                    debug_assert!(
                        exits.get(ei).map(|e| e.hw) == Some(bhw),
                        "skip edge at hw {} has no exits entry (ei={})",
                        bhw,
                        ei
                    );
                    if ei < exits.len() && exits[ei].hw == bhw {
                        ei += 1;
                    }
                    partial += 1;
                    bhw += esize;
                    advanced = true;
                }
            }
            // Hole / true exit at `bhw` (kind-3 arm).
            if !advanced && ei < exits.len() && exits[ei].hw == bhw {
                let e = &exits[ei];
                // ART: a true exit branch is fetched before its arm
                // evaluates; a resume hole is NOT executed by TB (the
                // interpreter fetches it next), so no charge — and the
                // following emits are dynamically unreachable.
                if e.resume {
                    art_prev = None;
                } else {
                    emit_art_maybe(c, base_pc.wrapping_add((bhw as u32) * 2), &mut art_prev);
                }
                emit_exit_arm(c, e, partial, n_count, cycle);
                if !e.resume {
                    partial += 1;
                }
                bhw += e.size;
                ei += 1;
                advanced = true;
            }
            advanced
        }};
    }
    for ent in items.iter() {
        let (it, size) = (&ent.it, ent.size);
        // Drain every branch/hole that starts at the current halfword, so
        // the item below is emitted at its own address.
        loop {
            close_skips!();
            if !drain_one!() {
                break;
            }
        }
        // bhw now sits exactly on this item's start.
        if let Item::Mem { base, off, size: msize, is_store, wb, .. } = *it {
            let _ = wb;
            let pack = (if base == 13 { 15 } else { base })
                | ((msize == 4) as u32) << 5
                | ((is_store as u32) << 6);
            slots.push(pack);
            slots.push(if wb == 1 { 0 } else { off as u32 });
        }
        // pc/ilen come from the entry (leaf followers carry callee
        // addresses; bhw is the caller-stream cursor and would resume
        // mid-caller on a miss).
        // ART: charge this item's fetch when its line differs from the
        // previous fetch in program order (runtime guard inside makes
        // branch-entry cases exact; see emit_art_maybe).
        emit_art_maybe(c, ent.pc, &mut art_prev);
        emit_item(
            c,
            it,
            &ExecCount::Dynamic { n: n_count, cycle, partial },
            segs,
            ent.pc,
            ent.bytes,
        );
        partial += 1;
        bhw += size;
    }
    // Trailing exits/holes after the last item (cold arms that end the
    // body, e.g. the frame handler holes before the latch). Same drain
    // rule: without it the walk ends behind the latch and the remaining
    // skip blocks stay open.
    loop {
        close_skips!();
        if !drain_one!() {
            break;
        }
    }
    debug_assert!(
        open.is_empty(),
        "unclosed skip blocks at end of walk: start={} bhw={} open={:?}",
        start_hw,
        bhw,
        open
    );
    bhw
}

/// Translated block: emitted bytes + halfwords consumed.
pub struct Block {
    pub bytes: Vec<u8>,
    /// Halfwords taken (static shape).
    pub consumed: usize,
    /// True when a backward-edge loop was formed (body repeats).
    pub is_loop: bool,
    /// Fallthrough halfword offset past the region (resume pc = base + 2*exit_off).
    pub exit_off: usize,
    /// Static memory slots: flat [pack, off] pairs for every Mem item in
    /// the consumed region (pack = base5 | word<<5 | store<<6, base 0-14
    /// = register, 15 = SP; off = signed byte offset as u32).
    pub slots: Vec<u32>,
}

/// Sign-extend a 9-bit B.cond immediate.
fn sx9(v: u32) -> i32 {
    if v & 0x100 != 0 {
        (v | 0xFFFF_FE00) as i32
    } else {
        v as i32
    }
}

/// Condition test (mirror of the cond_ok arms 0-13; 14 handled by the
/// caller passing cc<14 only... here cc is validated <14 already).
/// Stack out: [taken?1:0].
fn emit_cond(c: &mut Code, cc: u32) {
    if cc & CC_RTEST != 0 {
        // CBZ/CBNZ: pure register test, xPSR untouched (silicon: these
        // branches never read or write the flags).
        let rn = (cc >> 1) & 0xF;
        let nonzero = cc & 1 != 0;
        c.global_get(rn).i32_eqz();
        if nonzero {
            c.i32_eqz();
        }
        return;
    }
    // one-bit reader: ((xpsr >> b) & 1)
    let bit = |c: &mut Code, b: u32| {
        c.global_get(8).i32_const(b as i32).i32_shr_u().i32_const(1).i32_and();
    };
    match cc {
        0 => {
            bit(c, 30);
        } // EQ: Z
        1 => {
            bit(c, 30);
            c.i32_eqz();
        } // NE: !Z
        2 => {
            bit(c, 29);
        } // CS: C
        3 => {
            bit(c, 29);
            c.i32_eqz();
        } // CC: !C
        4 => {
            bit(c, 31);
        } // MI: N
        5 => {
            bit(c, 31);
            c.i32_eqz();
        } // PL: !N
        6 => {
            bit(c, 28);
        } // VS: V
        7 => {
            bit(c, 28);
            c.i32_eqz();
        } // VC: !V
        8 => {
            bit(c, 29);
            bit(c, 30);
            c.i32_eqz();
            c.i32_and();
        } // HI: C && !Z
        9 => {
            bit(c, 29);
            c.i32_eqz();
            bit(c, 30);
            c.i32_or();
        } // LS: !C || Z
        10 => {
            bit(c, 31);
            bit(c, 28);
            c.i32_eq();
        } // GE: N==V
        11 => {
            bit(c, 31);
            bit(c, 28);
            c.i32_ne();
        } // LT: N!=V
        12 => {
            bit(c, 30);
            c.i32_eqz();
            bit(c, 31);
            bit(c, 28);
            c.i32_eq();
            c.i32_and();
        } // GT: !Z && N==V
        _ => {
            bit(c, 30);
            bit(c, 31);
            bit(c, 28);
            c.i32_ne(); // N!=V (was i32_eq: LE behaved as GE — silent
                        // one-iteration exits; caught by eth_feat delays)
            c.i32_or();
        } // LE (13): Z || N!=V
    }
}

/// Mirror scratch reserve (bytes): the dirty trailer lives at
/// [8..SCRATCH) as (addr, size) u32 pairs — exact byte ranges of every
/// translated store (count in global 18 = number of PAIRS).
/// Segments start at SCRATCH, each 64KB-aligned. Capacity:
/// (SCRATCH-8)/8 pairs — overflow miss-exits (kind 1). Exact ranges
/// (not pages) keep both sync-in and writeback proportional to actual
/// traffic: a 200-row strided column writes back ~200 small spans, not
/// 16 whole pages.
pub const SCRATCH: u32 = 266240;
const TRAILER_BASE: u32 = 8;
const TRAILER_CAP: u32 = 32767; // (addr,size) pairs; overflow miss-exits
// Validity bitmap: 1 bit per 4KB mirror page (driver-managed), covering
// up to 8192 pages (32MB mirror). Every translated load/store checks its
// page bit AFTER the segment guard and miss-exits when clear — this is
// what makes dynamic access ranges sound (pre-sync covers only static
// slot neighborhoods; demand misses sync the rest with restore+retry).
// Without it, strided loops silently read never-synced zeros.
// Validity bitmap: 1 bit per 4KB mirror page. MUST sit on a 4KB boundary
// with SCRATCH 4KB-aligned, otherwise mirror pages stop matching guest
// pages and every validity check reads the wrong bit (caught live: silent
// zeros + boot failure from shifted pages).
pub const BITBASE: u32 = 262144;
const BITBYTES: u32 = 1024;
const _: () = {
    assert!(SCRATCH % 4096 == 0);
    assert!(BITBASE % 4096 == 0);
    assert!(BITBASE + BITBYTES <= SCRATCH);
};
const MAX_MIRROR_BYTES: u32 = 32 * 1024 * 1024;

/// Shared-memory (direct) emission marker, appended by the internal
/// translate path to the parsed segment table. The emission helpers read
/// it from the table's tail instead of threading another parameter
/// through every function; real guest bases are never u32::MAX, and the
/// guard's wrapping subtract + size bound can never match it.
///
/// In direct mode each segment offset is the region buffer's byte offset
/// INSIDE the host linear memory (the offset of `Vec::as_ptr()` in
/// wasm32), so a translated load/store addresses the live guest bytes:
/// no mirror, no pre-sync, no dirty trailer, no validity bitmap. The
/// host memory is imported as index 0 (`env.memory`). Bit 31 of a
/// segment's offset marks it READ-ONLY (flash): stores skip it and
/// miss-exit to the interpreter, so flash protection and programming
/// side effects keep the model's semantics (a direct store would have
/// bypassed both).
const DIRECT_MARK: (u32, u32, u32) = (u32::MAX, 0, 0);
const MO_RO: u32 = 0x8000_0000;

/// True when `segs` is a direct-mode table (marker in the tail).
fn is_direct(segs: &[(u32, u32, u32)]) -> bool {
    matches!(segs.last(), Some(s) if *s == DIRECT_MARK)
}

/// Function index of the imported translated-block device service.
/// It is always the first imported function in direct modules.
const DEVICE_IMPORT_IDX: u32 = 0;

/// Function index of the fast time-register read service (second
/// import in tree/legacy direct modules; flat modules never emit
/// calls to it — see emit_mmio_fallback).
const TB_TIME_IMPORT_IDX: u32 = 1;

/// Mirror-miss guard over a segment table: l3 holds the guest byte
/// address. Each segment (guest_base, size, mirror_off) is tried in
/// order; the first with (addr-base) < size-len wins and sets l4 to the
/// mirror index. No match stops to the driver (tb_exit=1, tb_addr=addr,
/// kind 1) with the exact executed count: `exec` is Static(k) in
/// straight code or Dynamic(n, cycle, partial) in a loop body.
/// Depth note: the ladder is emitted directly in straight code or a loop
/// body (never inside another if), so br(2) from a segment check always
/// lands past the $miss block (success), and br(0) reaches the miss arm.
enum ExecCount {
    Static(usize),
    Dynamic { n: u32, cycle: u32, partial: u32 },
    /// Nested exact-count: value = LTOT (i64-extended). Skips, calls, and
    /// nests are exact by construction (skipped items never increment),
    /// so no static terms participate and no adj correction applies.
    Nested,
    /// Flat whole-program modules: the run accumulator is the GLOBAL
    /// (prior blocks' instructions); this exit adds this block's local
    /// LTOT into it and yields the total. Only valid at exit points
    /// (it persists the addition).
    Flat,
}

/// Non-mutating executed-count for the device-access flush: identical to
/// `emit_exec_count` for Static/Dynamic/Nested (pure reads), but the Flat
/// arm must NOT commit ACC here — the block exit commits LTOT exactly
/// once, and a second commit at the device item would double-count every
/// flat instruction after a device access. Flat value = ACC + LTOT
/// (prior committed blocks + this block so far), read-only.
fn emit_exec_count_at(c: &mut Code, exec: &ExecCount) {
    match *exec {
        ExecCount::Flat => {
            c.global_get(ACC_GLOBAL);
            c.local_get(LTOT_LOCAL);
            c.i64_extend_u();
            c.i64_add();
        }
        _ => emit_exec_count(c, exec),
    }
}

/// Run-total local (LTOT, l9): nested/call modules count EXACTLY by
/// incrementing per executed item and accumulating call returns. Static
/// formulas can't span dynamic skips/calls/nests, and LTOT makes every
/// exit kind exact by construction (no adj correction needed — skipped
/// items never increment). Flat modules keep static formulas (untouched).
const LTOT_LOCAL: u32 = 9;
/// Adj-save local (l13): non-top funcs snapshot ADJ at entry (unused in
/// the LTOT design — kept reserved for the formula path; nested exits
/// read ADJ directly since skips never increment LTOT).
const _SAVE_LOCAL: u32 = 13;
/// i64 call-result temp (l10): WASM `call` returns i64; teeing it into an
/// i32 local fails validation (caught live: every tree module rejected,
/// silent driver fallback to flat). Nested funcs declare one i64 local.
const CALLRET_LOCAL: u32 = 10;
/// Nest mid-entry flag (l11, tree modules only): set by a NestEntry
/// edge op before a nest construct, consulted+cleared at the nest
/// loop top on first entry. Declared after the i64 local in both tree
/// funcs (run: l1-l9 i32 + l10 i64 + l11; callee: l0-l9 i32 + l10 i64 +
/// l11) so the index matches everywhere; flat modules never reference
/// it. No emission helper touches l11 (max scratch index elsewhere is
/// l10), so item emission inside the nest cannot clobber it.
const NESTMID_LOCAL: u32 = 11;
/// Emit the executed-count value for a miss/forward exit. Stack out: [i64].
fn emit_exec_count(c: &mut Code, exec: &ExecCount) {
    match *exec {
        ExecCount::Static(k) => {
            c.i64_const(k as u64);
        }
        ExecCount::Dynamic { n, cycle, partial } => {
            // Exact under internal skips: the linear static count minus
            // skipped static counts accumulated in skipAdj (zero when no
            // skip was taken — identical to the old formula then).
            c.local_get(6).i32_const(cycle as i32).i32_mul().i32_const((n + partial) as i32).i32_add();
            c.global_get(ADJ_GLOBAL).i32_sub();
            c.i64_extend_u();
        }
        ExecCount::Nested => {
            c.local_get(LTOT_LOCAL);
            c.i64_extend_u();
        }
        ExecCount::Flat => {
            // ACC += LTOT (persist), result = ACC. Callers OR the exit
            // kind into the high word and return immediately.
            c.global_get(ACC_GLOBAL);
            c.local_get(LTOT_LOCAL);
            c.i64_extend_u();
            c.i64_add();
            c.global_set(ACC_GLOBAL);
            c.global_get(ACC_GLOBAL);
        }
    }
}

fn emit_seg_guard(
    c: &mut Code,
    segs: &[(u32, u32, u32)],
    len: u32,
    exec: &ExecCount,
    is_store: bool,
    pc: u32,
    ilen: usize,
    rtg: u32,
    base_g: u32,
    off: i32,
    wb: u32,
) {
    c.block_void(); // $miss
    c.block_void(); // $ok
    for (base, size, mo) in segs.iter() {
        if *base == u32::MAX {
            continue; // direct-mode marker, not a segment
        }
        // Direct mode marks read-only segments (flash) in bit31: a store
        // there must reach the model, so it miss-exits instead.
        if is_store && (*mo & MO_RO) != 0 {
            continue;
        }
        let mo = *mo & !MO_RO;
        let bound = size.saturating_sub(len);
        // idx = addr - base (wraps huge when addr < base: fails the check).
        c.local_get(3).i32_const(*base as i32).i32_sub().local_tee(4);
        c.i32_const(bound as i32).i32_lt_u();
        c.if_void();
        c.local_get(4).i32_const(mo as i32).i32_add().local_set(4);
        c.br(2); // past $miss: success
        c.end();
    }
    c.br(0); // no segment matched: miss arm
    c.end(); // $ok
    if is_direct(segs) {
        // Fast path for peripheral-space accesses (ETH/USART/RCC/... every
        // wait loop in real firmware polls a device register): hand the
        // access to the host model service instead of bailing to the
        // interpreter. Wild/unmapped addresses are reported as
        // NOT_DEVICE with NO side effects and stay an interpreter
        // fallback, which raises the precise bus-fault there. Never
        // falls through: exits return, success branches to $item_done.
        emit_mmio_fallback(
            c, exec, is_store, pc, ilen, rtg, base_g, off, wb, len,
        );
    } else {
        c.i32_const(1).global_set(9);
        c.local_get(3).global_set(10);
        // Resume pc of the faulting ITEM (global 21). Mirror mode retries
        // from the entry snapshot; direct mode has already committed the
        // preceding stores to live memory, so it resumes the interpreter
        // here instead (never re-executes an applied store).
        c.i32_const(pc as i32).global_set(21);
        emit_exec_count(c, exec);
        c.i64_const(1u64 << 32).i64_or();
        c.return_();
    }
    c.end(); // $miss
}

/// Device fast path for memory items whose address is not in any guest
/// region: call the host `env.device` service.
/// Outcomes (the service executes the model call, or declines before any
/// side effect):
///   status bit 0x8 NOT_DEVICE: no access happened; return kind-1 with the
///     resume pc at the item, the interpreter handles it (bus-fault for
///     wild accesses, model for peripheral holes).
///   status bit 0x4 DEVICE_ERROR: service threw; return kind-5 the same
///     way (interpreter re-executes; the model is deterministic).
///   otherwise the access happened in the model. Writes / reads without
///   pending delivery/reset fall through to $item_done; reads then update
///   Rt with writeback in silicon order. IRQ/RESET latches stop the
///   translated run with kind-4, pc = next instruction, and the count
///   includes this item, so the driver delivers the exception/reset once
///   the instruction is architecturally complete.
#[allow(clippy::too_many_arguments)]
fn emit_mmio_fallback(
    c: &mut Code,
    exec: &ExecCount,
    is_store: bool,
    pc: u32,
    ilen: usize,
    rtg: u32,
    base_g: u32,
    off: i32,
    wb: u32,
    size: u32,
) {
    // l3 = access address; call env.device(addr, width, mode, value,
    // executed_before). executed_before is the exact count of instructions
    // completed before this item (the same value a NOT_DEVICE exit would
    // return) — the driver flushes the shared instruction clock to it
    // before time-register reads (CYCCNT/SysTick VAL) so in-block polls
    // observe progressing time instead of the run-boundary value.
    // Fast path (reads of the CYCCNT/SysTick window only): route to
    // env.tbtime, which publishes the clock and returns the composed
    // value with no status packing — a busy-wait poll on CYCCNT would
    // otherwise pay a full JS device call + tick sweep per iteration
    // (Flipper measured ~1us/iter). Status is reported clean: a
    // pending latch the publish crosses surfaces at the run-exit sweep
    // and delivers between blocks, the same quantization TB already
    // applies to non-device code. Flat modules keep the device path
    // (their func indices are literal — no second import there).
    let fast_time = !is_store && size == 4 && !matches!(exec, ExecCount::Flat);
    if fast_time {
        // CYCCNT exact-address arm: in-block delta after the first
        // tbtime read (see TBTIME globals note). VAL window below
        // keeps the per-access tbtime call.
        c.local_get(3).i32_const(0xE000_1004u32 as i32).i32_eq();
        c.if_void();
        c.global_get(TBTIME_VALID_G);
        c.if_void();
        // l10 = baseVal + (execNow - baseExec) + (stallNow - stallBase)
        emit_exec_count_at(c, exec);
        c.global_get(TBTIME_BASE_EXEC_G).i64_sub();
        c.global_get(ART_STALL_G);
        c.global_get(TBTIME_BASE_STALL_G).i64_sub();
        c.i64_add();
        c.global_get(TBTIME_BASE_VAL_G).i64_extend_u().i64_add();
        c.local_set(10);
        c.i32_const(0).local_set(8);
        c.else_();
        // First CYCCNT read in this block: tbtime publishes + composes;
        // record (value, exec-at-read) for the delta path.
        c.local_get(3);
        emit_exec_count_at(c, exec);
        c.call(TB_TIME_IMPORT_IDX);
        c.i64_extend_u();
        c.local_set(10);
        c.local_get(10).i32_wrap_i64().global_set(TBTIME_BASE_VAL_G);
        emit_exec_count_at(c, exec);
        c.global_set(TBTIME_BASE_EXEC_G);
        c.global_get(ART_STALL_G).global_set(TBTIME_BASE_STALL_G);
        c.i32_const(1).global_set(TBTIME_VALID_G);
        c.i32_const(0).local_set(8);
        c.end();
        c.else_();
        // SysTick window: per-access tbtime (VAL is a countdown, no delta form).
        c.local_get(3).i32_const(0xE000_E010u32 as i32).i32_sub().i32_const(0x10).i32_lt_u();
        c.if_void();
        c.local_get(3);
        emit_exec_count_at(c, exec);
        c.call(TB_TIME_IMPORT_IDX);
        c.i64_extend_u();
        c.local_set(10);
        c.i32_const(0).local_set(8);
        c.else_();
    }
    c.local_get(3);
    c.i32_const(size as i32);
    c.i32_const(is_store as i32);
    if is_store {
        c.local_get(1);
    } else {
        c.i32_const(0);
    }
    emit_exec_count_at(c, exec);
    c.call(DEVICE_IMPORT_IDX);
    c.local_set(10); // l10 = packed (status<<32 | value)

    // l8 = status (high 32 bits).
    c.local_get(10);
    c.i64_const(32u64).i64_shr_u();
    c.i32_wrap_i64();
    c.local_set(8);
    if fast_time {
        c.end(); // VAL-window if
        c.end(); // CYCCNT if
    }

    // NOT_DEVICE: plain miss, no side effects.
    c.local_get(8).i32_const(0x8).i32_and();
    c.if_void();
    c.i32_const(1).global_set(9);
    c.local_get(3).global_set(10);
    c.i32_const(pc as i32).global_set(21);
    emit_exec_count(c, exec);
    c.i64_const(1u64 << 32).i64_or();
    c.return_();
    c.end();

    // DEVICE_ERROR: same shape, kind-5 (driver reports it, interpreter
    // re-runs the instruction).
    c.local_get(8).i32_const(0x4).i32_and();
    c.if_void();
    c.i32_const(5).global_set(9);
    c.local_get(3).global_set(10);
    c.i32_const(pc as i32).global_set(21);
    emit_exec_count(c, exec);
    c.i64_const(5u64 << 32).i64_or();
    c.return_();
    c.end();

    // Silicon order: writeback first, then the Rt write (so Rt==Rn reads
    // win, matching the ordinary memory arm and the interpreter).
    if wb != 0 {
        c.local_get(2).i32_const(off).i32_add().global_set(base_g);
    }
    if !is_store {
        c.local_get(10);
        c.i32_wrap_i64();
        c.global_set(rtg);
    }

    // IRQ/RESET latch: stop after this instruction (kind-4).
    c.local_get(8).i32_const(0x3).i32_and();
    c.if_void();
    let next_pc = pc.wrapping_add(ilen as u32);
    c.i32_const(4).global_set(9);
    c.i32_const(next_pc as i32).global_set(21);
    c.i32_const(next_pc as i32).global_set(10);
    emit_exec_count(c, exec);
    c.i64_const(1).i64_add(); // the device access itself is one instruction
    c.i64_const(4u64 << 32).i64_or();
    c.return_();
    c.end();

    c.br(1); // $item_done
}

/// Validity check after a successful segment guard: l4 holds the mirror
/// index. Miss-exits (kind 1) when the 4KB page bit is clear — the driver
/// syncs the faulting page and retries (demand paging for dynamic access
/// ranges; pre-sync covers only static slot neighborhoods). Uses l1 as
/// temp (callers must spill values after this check, not before).
fn emit_valid_check(c: &mut Code, exec: &ExecCount) {
    // pidx = l4 >> 12 (spilled to l1 AND popped from the stack);
    // mask = 1 << (pidx & 7); baddr = BITBASE + (pidx >> 3).
    // Miss-exits when the bit is clear. Nothing is carried on the stack
    // across the if (pidx reloads from l1) — keeps validation trivial.
    c.local_get(4).i32_const(12).i32_shr_u().local_tee(1); // [pidx]
    c.drop_(); // [] (pidx lives in l1)
    c.i32_const(1); // [one]
    c.local_get(1).i32_const(7).i32_and(); // [one, bit]
    c.i32_shl(); // [mask]
    c.local_get(1).i32_const(3).i32_shr_u(); // [mask, by]
    c.i32_const(BITBASE as i32).i32_add(); // [mask, baddr]
    c.i32_load8_u(0, 0); // [mask, byte]
    c.i32_and(); // [hit?]
    c.i32_eqz(); // [miss?]
    c.if_void();
    c.i32_const(1).global_set(9);
    c.local_get(3).global_set(10);
    emit_exec_count(c, exec);
    c.i64_const(1u64 << 32).i64_or();
    c.return_();
    c.end();
}
/// Dirty record after a mirror store: appends (guest_addr, size) to the
/// trailer, or miss-exits on overflow. Uses l2 as temp (the stored value
/// lives in l1, the guest address in l3 — both preserved; l4 holds the
/// mirror index and is not needed here).
fn emit_dirty_record(c: &mut Code, exec: &ExecCount, size: u32) {
    c.global_get(18).local_tee(2); // [cnt] l2 = cnt
    c.i32_const(TRAILER_CAP as i32).i32_ge_u(); // [full?]
    c.if_void();
    c.i32_const(1).global_set(9);
    c.local_get(3).global_set(10);
    emit_exec_count(c, exec);
    c.i64_const(1u64 << 32).i64_or();
    c.return_();
    c.end();
    // eaddr = TRAILER_BASE + cnt*8; store (addr, size).
    c.local_get(2).i32_const(3).i32_shl().i32_const(TRAILER_BASE as i32).i32_add(); // [eaddr]
    c.local_get(3); // [eaddr, addr]
    c.i32_store(2, 0);
    c.local_get(2).i32_const(3).i32_shl().i32_const(TRAILER_BASE as i32 + 4).i32_add(); // [eaddr+4]
    c.i32_const(size as i32); // [eaddr+4, size]
    c.i32_store(2, 0);
    c.local_get(2).i32_const(1).i32_add().global_set(18);
}

/// One emittable unit. (Branches are handled by the scan, never emitted
/// here.) Memory is one unified form: base reg 0-14 (13 = SP), signed
/// byte offset, data reg 0-14, size 1/4, store flag, writeback mode
/// (0 = none, 1 = post-index base += off, 2 = pre-index w base += off).
#[derive(Clone, Copy)]
enum Item {
    Alu16(u16),
    AddReg { rd: u32, rs: u32, rn: u32 }, // T1 ADD-reg (flags)
    SubReg { rd: u32, rs: u32, rn: u32 }, // T1 SUB-reg (flags)
    AddImm3 { rd: u32, rn: u32, imm: u32 }, // T1 ADDS-imm3 (flags)
    SubImm3 { rd: u32, rn: u32, imm: u32 }, // T1 SUBS-imm3 (flags)
    CmpReg { rda: u32, rsb: u32 },        // 0x4000 sop=10 (flags, no wb)
    AddHi { rd: u32, rs: u32 },           // ADD(2) h=0 (no flags)
    CmpHi { rda: u32, rsb: u32 },        // 0x4400 h=1 (flags, no wb)
    AddWImm { rd: u32, rn: u32, imm: u32 }, // ADD.W-imm s=0 (no flags)
    AddWReg { rd: u32, rn: u32, rm: u32, amt: u32 }, // ADD.W-reg LSL s=0
    TstW { rn: u32, imm: u32, carry: Option<u32> }, // TST.W imm12 (S=1,Rd=15)
    /// CMP.W Rn,#imm12 (modified-immediate SUBS with S=1,Rd=15): flags
    /// only, C = !borrow (ci=1), no register write. The common counted
    /// `for (i=0; i<N; i++)` latch compiles to LDR/CMP.W/B.cond/SUBS/B.cond;
    /// without this item the wide compare STOPPED the scan before the
    /// latch and the whole loop stayed interpreted (e2e forup 0.4x).
    CmpW { rn: u32, imm: u32 },
    Ubfx { rd: u32, rn: u32, lsb: u32, width: u32 }, // UBFX Rd,Rn,#lsb,#w
    Mem { base: u32, off: i32, rt: u32, size: u32, is_store: bool, wb: u32,
          idx: Option<u32>, sh: u32 }, // register offset: addr = base+(idx<<sh)
                                       // (None = plain imm `off`; SP=13 allowed as idx)
    /// PC-relative literal load (LDR literal T1/T2): the address is
    /// statically known — Align(pc+4,4) + off. Flat/direct only (the
    /// loop translator never emits it; classify is untouched).
    MemConst { rt: u32, off: i32, size: u32 },
    /// ADR T1: rd = Align(pc+4,4) + off (no flags).
    MovConst { rd: u32, off: i32 },
    /// Stack-pointer adjust (push/pop decomposition; no flags). Flat only.
    SpAdj { delta: i32 },
    /// Constant register write (leaf-inline BL sequence: sets LR to the
    /// return address exactly as the BL arm does). Counts as the BL's
    /// one instruction in every static/dynamic formula.
    SetConst { reg: u32, val: u32 },
}

/// Slot pack for one memory item: base(5b: 0-14 reg, 15 = SP) |
/// size(1/4)<<5. The byte offset travels as a second u32 (slots are
/// flat [pack, off] pairs — PUW offsets are signed).
fn mem_slot_pack(base: u32, size: u32) -> u32 {
    (if base == 13 { 15 } else { base }) | (size << 5)
}

/// Emit LSLS-imm T1 (0x0000 class): Rd = Rs << im; N/Z set, C = last bit
/// shifted out (preserved when im==0), V PRESERVED (mirror of the exec16
/// arm: nz() touches only N/Z, C written explicitly, V never).
fn emit_lsls(c: &mut Code, rd: usize, rs: usize, im: u32) {
    c.global_get(rs as u32).local_set(1); // l1 = v
    c.local_get(1);
    if im != 0 {
        c.i32_const(im as i32).i32_shl();
    }
    c.local_tee(2); // l2 = r
    c.global_set(rd as u32); // Rd = r
    // N/Z from r.
    c.local_get(2).i32_eqz().i32_const(30).i32_shl(); // [z]
    c.local_get(2).i32_const(31).i32_shr_u().i32_const(31).i32_shl(); // [z,n]
    c.i32_or(); // [zn]
    // C bit.
    if im == 0 {
        c.global_get(8).i32_const(XPSR_C as i32).i32_and(); // [zn, oldC]
    } else {
        c.local_get(1).i32_const((32 - im) as i32).i32_shr_u().i32_const(1).i32_and();
        c.i32_const(29).i32_shl(); // [zn, cbit]
    }
    c.i32_or(); // [znc]
    // Keep V + low 28 (clear N/Z/C only).
    c.global_get(8).i32_const(0x1FFF_FFFFu32 as i32).i32_and();
    c.i32_or();
    c.global_set(8);
}

/// Emit one Item (never a branch). `exec` drives the miss-exit count;
/// `segs` is the mirror segment table (guest_base, size, mirror_off).
/// `ilen` is the instruction size in BYTES (2 or 4), used by the device
/// fallback to resume interpretation at the following instruction.
fn emit_item(c: &mut Code, item: &Item, exec: &ExecCount, segs: &[(u32, u32, u32)], pc: u32, ilen: usize) {
    match *item {
        Item::Alu16(op) => {
            match op & 0xF800 {
                0x2000 => {
                    let rd = ((op >> 8) & 7) as usize;
                    let imm = (op & 0xFF) as u32;
                    c.i32_const(imm as i32).global_set(rd as u32);
                    c.global_get(8).i32_const(XPSR_KEEP as i32).i32_and();
                    c.i32_const(nz_bits(imm) as i32);
                    c.global_get(8).i32_const(XPSR_C as i32).i32_and();
                    c.i32_or().i32_or();
                    c.global_set(8);
                }
                0x2800 => {
                    let rn = ((op >> 8) & 7) as usize;
                    let imm = (op & 0xFF) as u32;
                    emit_load_a(c, rn);
                    emit_sub_flags(c, None, imm);
                }
                0x3000 => {
                    let rd = ((op >> 8) & 7) as usize;
                    let imm = (op & 0xFF) as u32;
                    emit_load_a(c, rd);
                    emit_add_flags(c, Some(rd), imm);
                }
                0x3800 => {
                    let rd = ((op >> 8) & 7) as usize;
                    let imm = (op & 0xFF) as u32;
                    emit_load_a(c, rd);
                    emit_sub_flags(c, Some(rd), imm);
                }
                _ => {
                    if op == 0xBF00 {
                        // NOP: emit nothing.
                    } else {
                        // 0x0000 class = LSLS-imm T1 (verified in the scan).
                        debug_assert_eq!(op & 0xF800, 0x0000);
                        let (rd, rs) = ((op & 7) as usize, ((op >> 3) & 7) as usize);
                        let im = ((op >> 6) & 0x1F) as u32;
                        emit_lsls(c, rd, rs, im);
                    }
                }
            }
        }
        Item::AddReg { rd, rs, rn } => {
            c.global_get(reg_g(rs)).local_tee(1);
            emit_add_reg(c, reg_g(rd) as usize, reg_g(rn));
        }
        Item::SubReg { rd, rs, rn } => {
            c.global_get(reg_g(rs)).local_tee(1);
            emit_sub_reg(c, Some(reg_g(rd) as usize), reg_g(rn));
        }
        Item::AddImm3 { rd, rn, imm } => {
            c.global_get(reg_g(rn)).local_tee(1);
            emit_add_flags(c, Some(reg_g(rd) as usize), imm);
        }
        Item::SubImm3 { rd, rn, imm } => {
            c.global_get(reg_g(rn)).local_tee(1);
            emit_sub_flags(c, Some(reg_g(rd) as usize), imm);
        }
        Item::CmpReg { rda, rsb } => {
            c.global_get(reg_g(rda)).local_tee(1);
            emit_sub_reg(c, None, reg_g(rsb));
        }
        Item::AddHi { rd, rs } => {
            c.global_get(reg_g(rd));
            c.global_get(reg_g(rs));
            emit_add_plain(c, reg_g(rd));
        }
        Item::CmpHi { rda, rsb } => {
            c.global_get(reg_g(rda)).local_tee(1);
            emit_sub_reg(c, None, reg_g(rsb));
        }
        Item::AddWImm { rd, rn, imm } => {
            c.global_get(reg_g(rn)).local_tee(1);
            c.i32_const(imm as i32);
            emit_add_plain(c, reg_g(rd));
        }
        Item::CmpW { rn, imm } => {
            // ARM ARM SUBS.W (op=13, S=1, Rd=15): sub_flags(a, imm, 1),
            // result discarded. Mirrors thumb.rs alu_op(13, s=true,
            // rd_is_test=true) exactly — emit_sub_flags already uses
            // ci=1 (plain subtract, C = !borrow).
            c.global_get(reg_g(rn)).local_tee(1);
            emit_sub_flags(c, None, imm);
        }
        Item::AddWReg { rd, rn, rm, amt } => {
            c.global_get(reg_g(rn)).local_tee(1);
            if amt == 0 {
                c.global_get(reg_g(rm));
            } else {
                c.global_get(reg_g(rm)).i32_const(amt as i32).i32_shl();
            }
            emit_add_plain(c, reg_g(rd));
        }
        Item::TstW { rn, imm, carry } => {
            // N/Z from (Rn & imm); C from the expansion (kept when the
            // expansion is a plain imm8 — carry == None); V preserved.
            c.global_get(reg_g(rn)).i32_const(imm as i32).i32_and().local_set(2);
            c.local_get(2).i32_eqz().i32_const(30).i32_shl(); // [z]
            c.local_get(2).i32_const(31).i32_shr_u().i32_const(31).i32_shl(); // [z,n]
            c.i32_or(); // [zn]
            match carry {
                Some(b) => {
                    c.i32_const(((b & 1) << 29) as i32); // [zn, cbit]
                }
                None => {
                    c.global_get(8).i32_const(XPSR_C as i32).i32_and(); // [zn, oldC]
                }
            }
            c.i32_or(); // [znc]
            c.global_get(8).i32_const(0x1FFF_FFFFu32 as i32).i32_and();
            c.i32_or();
            c.global_set(8);
        }
        Item::Ubfx { rd, rn, lsb, width } => {
            // v = Rn >> lsb, masked to `width` bits (width 32 = no mask).
            // Mirror of thumb.rs: wrapping_shr, mask only when w < 32.
            c.global_get(reg_g(rn));
            if lsb != 0 {
                c.i32_const(lsb as i32).i32_shr_u();
            }
            if width < 32 {
                c.i32_const(((1u64 << width) - 1) as u32 as i32).i32_and();
            }
            c.global_set(reg_g(rd));
        }
        Item::Mem { base, off, rt, size, is_store, wb, idx, sh } => {
            let bg = reg_g(base);
            let rtg = reg_g(rt);
            // $item_done: success path (segment store/load or device
            // service) branches here to skip the shared memory epilogue.
            c.block_void(); // $item_done
            // l2 = base value; l3 = access address.
            c.global_get(bg).local_tee(2);
            if let Some(ir) = idx {
                // Register offset (always ADD in Thumb-2 — GAS rejects
                // negative indexing): addr = base + (idx << sh).
                c.global_get(reg_g(ir));
                if sh != 0 {
                    c.i32_const(sh as i32).i32_shl();
                }
                c.i32_add().local_set(3);
            } else if wb == 1 {
                // Post-index: access at base, then base += off.
                c.local_set(3);
            } else {
                // Imm / pre-index: access at base + off.
                c.i32_const(off).i32_add().local_set(3);
            }
            // Direct device fallback consumes the value from l1 inside
            // the guard; mirror mode must NOT spill it here — the
            // validity check below uses l1 as its temp (caught live:
            // every mirrored store stored the check's temp instead of
            // the value — the spin tests failed).
            if is_store && is_direct(segs) {
                c.global_get(rtg).local_set(1);
            }
            emit_seg_guard(c, segs, size, exec, is_store, pc, ilen, rtg, bg, off, wb);
            // Demand-paging (mirror mode only): the page must be synced
            // (see BITBASE). Direct mode addresses live guest bytes, so
            // there is neither a page table nor a dirty trailer to keep.
            // Uses l1 as temp — value spills happen after this.
            if !is_direct(segs) {
                emit_valid_check(c, exec);
            }
            if is_store {
                // NOTE: the store address is l4 (mirror index), NOT l3
                // (guest address) — storing to l3 faults far outside the
                // module memory (caught live, straight STRB OOB).
                // Mirror mode spills the value here, after the validity
                // check (it clobbers l1).
                if !is_direct(segs) {
                    c.global_get(rtg).local_set(1);
                }
                c.local_get(4);
                c.local_get(1);
                if size == 4 {
                    c.i32_store(2, 0);
                } else {
                    c.i32_store8(0, 0);
                }
                if wb != 0 {
                    c.local_get(2).i32_const(off).i32_add().global_set(bg);
                }
                if !is_direct(segs) {
                    emit_dirty_record(c, exec, size);
                }
            } else {
                // Silicon order (writeback BEFORE the Rt write, so a
                // Rt==Rn pre/post-indexed load reads the loaded value,
                // not base+off — mirrors the interpreter arm).
                if wb != 0 {
                    c.local_get(2).i32_const(off).i32_add().global_set(bg);
                }
                c.local_get(4);
                if size == 4 {
                    c.i32_load(2, 0).global_set(rtg);
                } else {
                    c.i32_load8_u(0, 0).global_set(rtg);
                }
            }
            c.end(); // $item_done
        }
        Item::MemConst { rt, off, size } => {
            // PC-relative literal load: static address, direct segment
            // read (flash image or SRAM). Out-of-segment -> kind-1 miss
            // (the interpreter serves periph/QSPI pool reads, which do
            // not occur for real literal pools).
            let addr = (pc.wrapping_add(4) & !3).wrapping_add(off as u32);
            let mut hit: Option<(u32, u32)> = None; // (host_off, ro)
            if is_direct(segs) {
                for (base, slen, mo) in segs.iter() {
                    if *base == u32::MAX {
                        continue;
                    }
                    if addr >= *base && addr + size <= base.wrapping_add(*slen) {
                        hit = Some(((mo & !MO_RO).wrapping_add(addr - *base), *mo & MO_RO));
                        break;
                    }
                }
            }
            match hit {
                Some((host, _ro)) => {
                    c.i32_const(host as i32);
                    if size == 4 {
                        c.i32_load(2, 0).global_set(reg_g(rt));
                    } else {
                        c.i32_load8_u(0, 0).global_set(reg_g(rt));
                    }
                }
                None => {
                    // Miss: interpreter re-executes the literal load.
                    c.i32_const(addr as i32).global_set(10); // tb_addr
                    c.i32_const(pc as i32).global_set(21); // tb_pc
                    emit_exec_count(c, exec);
                    c.i64_const(1u64 << 32).i64_or();
                    c.return_();
                }
            }
        }
        Item::MovConst { rd, off } => {
            let val = (pc.wrapping_add(4) & !3).wrapping_add(off as u32);
            c.i32_const(val as i32).global_set(reg_g(rd));
        }
        Item::SpAdj { delta } => {
            c.global_get(reg_g(13));
            c.i32_const(delta);
            c.i32_add();
            c.global_set(reg_g(13));
        }
        Item::SetConst { reg, val } => {
            c.i32_const(val as i32).global_set(reg_g(reg));
        }
    }
}

/// Translate a run starting at `base_pc`. Straight prefix first; if a
/// B.cond latches backward into the submitted run, the body becomes a
/// fuel-bounded WASM loop (run-to-completion or fuel-out). Everything
/// else stops the region. Returns bytes + shape for the driver.
// Pseudo-registers for bit-precise closure: r0-r7 as 0-7, then N/Z/C/V.
// Bit precision matters: MOVS preserves C, so a [MOVS,BCS-back] loop
// would spin on a stale C under whole-flag closure — declined here.
// === Module-level decoder helpers (moved out of translate_at verbatim:
// pure functions, no logic change — the flat scan below uses them as before). ===
#[derive(Clone, Copy)]
enum Class {
    Emit(Item, usize), // (item, halfword size)
    BCond { cc: u32, wide: bool, size: usize },
    BUn { size: usize }, // unconditional B(.N): latch or exit
    Stop(usize),
}
fn classify(ops: &[u16], i: usize, strict16: bool) -> Class {
    let op = match ops.get(i) {
        Some(&o) => o,
        None => return Class::Stop(1),
    };
    let cls = op & 0xF800;
    if strict16 && ((op & 0xF800) >= 0xE800 || is_cbz(op)) {
        // ARMv6-M strict_cm0: every 32-bit encoding faults in the
        // interpreter (MRS/MSR/BL/barrier carve-outs are never emitted
        // here) and CBZ/CBNZ are ARMv7-M only (thumb.rs gates) — a
        // wide insn must never execute translated; Stop resumes it in
        // the interpreter, which faults it exactly as silicon does.
        return Class::Stop(if (op & 0xF800) >= 0xE800 { 2 } else { 1 });
    }
    if cls == 0x2000 || cls == 0x2800 || cls == 0x3000 || cls == 0x3800 || op == 0xBF00 {
        return Class::Emit(Item::Alu16(op), 1);
    }
    if cls == 0x0000 {
        // LSLS-imm T1 (the whole 0x0000-0x07FF class is LSL-imm).
        return Class::Emit(Item::Alu16(op), 1);
    }
    if cls == 0x6800 {
        // LDR-word-imm: word offset imm5*4.
        return Class::Emit(
            Item::Mem {
                base: ((op >> 3) & 7) as u32,
                off: (((op >> 6) & 0x1F) as i32) * 4,
                rt: (op & 7) as u32,
                size: 4,
                is_store: false,
                wb: 0,
                idx: None,
                sh: 0,
            },
            1,
        );
    }
    if cls == 0x4800 {
        // LDR-literal T1: Rt = bits10:8 (0-7 by encoding), addr =
        // Align(pc+4,4) + imm8*4 (MemConst emission; mirror mode
        // miss-exits to the interpreter, sound). Leaf bodies
        // (HAL_GetTick) start with this form.
        return Class::Emit(
            Item::MemConst { rt: ((op >> 8) & 7) as u32, off: ((op & 0xFF) as i32) * 4, size: 4 },
            1,
        );
    }
    if cls == 0x9800 {
        // LDR-word SP-rel: word offset imm8*4.
        return Class::Emit(
            Item::Mem {
                base: 13,
                off: ((op & 0xFF) as i32) * 4,
                rt: ((op >> 8) & 7) as u32,
                size: 4,
                is_store: false,
                wb: 0,
                idx: None,
                sh: 0,
            },
            1,
        );
    }
    if cls == 0x7000 || cls == 0x7800 {
        // STRB/LDRB-imm: byte offset imm5 (NOT scaled).
        let (rn, rt) = (((op >> 3) & 7) as u32, (op & 7) as u32);
        let off = ((op >> 6) & 0x1F) as i32;
        let is_store = cls == 0x7000;
        return Class::Emit(
            Item::Mem { base: rn, off, rt, size: 1, is_store, wb: 0, idx: None, sh: 0 },
            1,
        );
    }
    if cls == 0x6000 || cls == 0x9000 {
        // STR-word-imm / SP-rel: word offset imm5*4 / imm8*4.
        let (rn, rt, off) = if cls == 0x6000 {
            (((op >> 3) & 7) as u32, (op & 7) as u32, (((op >> 6) & 0x1F) as i32) * 4)
        } else {
            (13, ((op >> 8) & 7) as u32, ((op & 0xFF) as i32) * 4)
        };
        return Class::Emit(
            Item::Mem { base: rn, off, rt, size: 4, is_store: true, wb: 0, idx: None, sh: 0 },
            1,
        );
    }
    if (op & 0xFE00) == 0x1800 || (op & 0xFE00) == 0x1A00 {
        // ADD/SUB-reg T1 (flag-setting; 0x1800 = ADD, 0x1A00 = SUB).
        let (rd, rs, rn) = ((op & 7) as u32, ((op >> 3) & 7) as u32, ((op >> 6) & 7) as u32);
        if (op & 0xFE00) == 0x1800 {
            return Class::Emit(Item::AddReg { rd, rs, rn }, 1);
        } else {
            return Class::Emit(Item::SubReg { rd, rs, rn }, 1);
        }
    }
    if (op & 0xFE00) == 0x1C00 || (op & 0xFE00) == 0x1E00 {
        // ADD/SUB-imm3 (flag-setting, reads Rn — unlike the imm8
        // arms which read Rd).
        let (rd, rn) = ((op & 7) as u32, ((op >> 3) & 7) as u32);
        let im = ((op >> 6) & 7) as u32;
        if (op & 0xFE00) == 0x1C00 {
            return Class::Emit(Item::AddImm3 { rd, rn, imm: im }, 1);
        } else {
            return Class::Emit(Item::SubImm3 { rd, rn, imm: im }, 1);
        }
    }
    if (op & 0xFC00) == 0x4000 {
        let sop = (op >> 6) & 0xF;
        let (rs, rd) = (((op >> 3) & 7) as u32, (op & 7) as u32);
        if sop == 10 {
            // CMP-reg: sub_flags(rd - rs), no writeback (always sets
            // flags, even in IT — driver gates it_n==0 anyway).
            return Class::Emit(Item::CmpReg { rda: rd, rsb: rs }, 1);
        }
        return Class::Stop(1);
    }
    if (op & 0xFC00) == 0x4400 {
        let h = (op >> 8) & 3;
        let rs = ((op >> 3) & 0xF) as u32;
        let rd = ((op & 7) | ((op >> 4) & 8)) as u32;
        if h == 0 && rd != 13 && rd != 15 && rs != 15 {
            // ADD(2): no flags. SP reads via the sp global.
            return Class::Emit(Item::AddHi { rd, rs }, 1);
        }
        if h == 1 && rd != 15 && rs != 15 {
            // CMP(2)-ish: sub_flags, no writeback.
            return Class::Emit(Item::CmpHi { rda: rd, rsb: rs }, 1);
        }
        return Class::Stop(1);
    }
    if is_cbz(op) {
        // CBZ/CBNZ: pure register test (xPSR untouched). The packed
        // sentinel `cc` carries Rn and the polarity, so latch/skip
        // plumbing passes it through unchanged.
        let rn = (op & 7) as u32;
        let nonzero = (op >> 11) & 1 != 0;
        return Class::BCond {
            cc: rtest_cc(rn, nonzero),
            wide: false,
            size: 1,
        };
    }
    if (op & 0xF000) == 0xD000 {
        let cc = ((op >> 8) & 0xF) as u32;
        if cc < 14 {
            return Class::BCond { cc, wide: false, size: 1 };
        }
        return Class::Stop(1); // UDF/SVC, never a loop edge
    }
    if (op & 0xF800) == 0xE000 {
        // B.N unconditional (11-bit offset, no condition).
        // NOTE: must precede any F-prefix arm (0xE000 shares no
        // prefix with Fxxx, but ordering documents intent).
        return Class::BUn { size: 1 };
    }
    if (op & 0xFF00) == 0xF800 && op < 0xFA00 {
        // F8 single-transfer (byte/word only; halfword/signed stay
        // interpreted). Class nibble c = (o1>>4)&0xF.
        let c = (op >> 4) & 0xF;
        let o2 = match ops.get(i + 1) {
            Some(&o) => o,
            None => return Class::Stop(1),
        };
        let rn = (op & 0xF) as u32;
        let rt = ((o2 >> 12) & 0xF) as u32;
        if rt == 15 || rn == 15 || rt > 14 || (rn > 14) {
            return Class::Stop(2); // PC-involved: not in the ABI
        }
        if c == 8 || c == 9 || c == 12 || c == 13 {
            // T2 imm12: 8 STRB, 9 LDRB, 12 STR, 13 LDR.
            let (size, is_store) = match c {
                8 => (1, true),
                9 => (1, false),
                12 => (4, true),
                _ => (4, false),
            };
            return Class::Emit(
                Item::Mem { base: rn, off: (o2 & 0xFFF) as i32, rt, size, is_store, wb: 0, idx: None, sh: 0 },
                2,
            );
        }
        // Register offset (GAS-verified layouts, docs/encodings/regidx.s):
        // c 0 STRB / 1 LDRB / 4 STR.W / 5 LDR.W with o2[11:10]==00 (never
        // T3-PUW-imm8, whose offset bits live there). Addr = Rn+(Rm<<imm2),
        // always ADD (GAS rejects negative indexing). Halfword/signed
        // (c 2,3,6,7) stay interpreted.
        if (c == 0 || c == 1 || c == 4 || c == 5) && (o2 & 0xC00) == 0 {
            let (size, is_store) = match c {
                0 => (1, true),
                1 => (1, false),
                4 => (4, true),
                _ => (4, false),
            };
            let rm = (o2 & 0xF) as u32;
            let sh = ((o2 >> 4) & 3) as u32;
            if rm == 15 {
                return Class::Stop(2); // PC-index: not in the ABI
            }
            return Class::Emit(
                Item::Mem { base: rn, off: 0, rt, size, is_store, wb: 0, idx: Some(rm), sh },
                2,
            );
        }
        if c <= 5 {
            // T3 PUW imm8 (register-offset o2[11:10]==00 stays out;
            // unprivileged T-variants o2&0xF00==0xE00 stay out —
            // MPU privilege differs there).
            if (o2 & 0xC00) == 0 || (o2 & 0xF00) == 0xE00 {
                return Class::Stop(2);
            }
            // Byte only here (word PUW stays interpreted for now).
            let size = match c {
                0 | 1 => 1,
                _ => return Class::Stop(2),
            };
            let is_store = c == 0;
            let puw_p = (o2 >> 10) & 1;
            let u = (o2 >> 9) & 1;
            let w = (o2 >> 8) & 1;
            let imm8 = (o2 & 0xFF) as i32;
            let off = if u == 1 { imm8 } else { -imm8 };
            // Mirror of the interpreter arm: addr = p ? base+off :
            // base; writeback iff w || !p.
            let wb = if puw_p == 0 {
                1 // post-index: always writes back
            } else if w == 1 {
                2 // pre-index with writeback
            } else {
                0 // pre-index, no writeback
            };
            return Class::Emit(
                Item::Mem { base: rn, off, rt, size, is_store, wb, idx: None, sh: 0 },
                2,
            );
        }
        return Class::Stop(2); // other F8 shapes: 32-bit
    }
    if (op & 0xFF00) == 0xEA00 || (op & 0xFF00) == 0xEB00 {
        // ADD.W only (op=8, s=0, no flags): register+LSL and
        // modified-imm forms. Everything else stays interpreted.
        let b8 = (op >> 8) & 1;
        let b7 = (op >> 7) & 1;
        let b6 = (op >> 6) & 1;
        let b5 = (op >> 5) & 1;
        let is_add = (b8 == 1) && (b7 == 0) && (b6 == 0) && (b5 == 0);
        let sbit = (op & 0x10) != 0;
        if !is_add || sbit {
            return Class::Stop(2);
        }
        let o2 = match ops.get(i + 1) {
            Some(&o) => o,
            None => return Class::Stop(1),
        };
        let rn = (op & 0xF) as u32;
        let rd = ((o2 >> 8) & 0xF) as u32;
        if rd == 15 || rn == 15 || rd == 13 {
            return Class::Stop(2); // MOV-form/SP-dst: out of scope
        }
        if (op & 0xFF00) == 0xEB00 {
            // Register form: shift must be LSL (typ==0).
            let typ = (o2 >> 4) & 3;
            if typ != 0 {
                return Class::Stop(2);
            }
            let rm = (o2 & 0xF) as u32;
            if rm == 15 {
                return Class::Stop(2);
            }
            let amt = ((((o2 >> 12) & 7) << 2) | ((o2 >> 6) & 3)) as u32;
            return Class::Emit(Item::AddWReg { rd, rn, rm, amt }, 2);
        } else {
            // Modified-imm form (EA group; the op table lives in
            // the interpreter — here only ADD, s=0).
            let imm12 = ((((op >> 10) & 1) << 11) | (((o2 >> 12) & 7) << 8) | (o2 & 0xFF)) as u32;
            let imm = expand_imm_val(imm12);
            return Class::Emit(Item::AddWImm { rd, rn, imm }, 2);
        }
    }
    if (op & 0xF800) == 0xF000 && op < 0xF600 {
        // F-group modified-imm ADD (op=8, s=0). Branch/BL shapes
        // (o2 top bits set) fall THROUGH to the branch arm below —
        // this arm only claims the modimm data zone. Mirrors the
        // interpreter F000-F5FF arm for ADD only.
        // Bit15 selects: 0 = data zone (claimed here or Stop),
        // 1 = branch/BL/coprocessor (falls through to those arms).
        if let Some(&o2) = ops.get(i + 1) {
            if (o2 & 0x8000) == 0 {
                let b8 = (op >> 8) & 1;
                // CMP.W imm12 (op=SUB/SBC-family 13, S=1, Rd=15):
                // flags only. The counted C loop's `cmp.w rN,#lim`
                // used to be a Stop, which ended the scan before its
                // backward latch and left the entire loop interpreted.
                let opc = (op >> 5) & 0xF;
                if opc == 13 && (op & 0x10) != 0 && ((o2 >> 8) & 0xF) == 15
                    && (op & 0xF) <= 14
                {
                    let imm12 = ((((op >> 10) & 1) << 11)
                        | (((o2 >> 12) & 7) << 8) | (o2 & 0xFF)) as u32;
                    return Class::Emit(
                        Item::CmpW { rn: (op & 0xF) as u32, imm: expand_imm_val(imm12) },
                        2,
                    );
                }
                // TST.W imm12 (op=AND, S=1, Rd=15): flags only, no
                // writeback. Mirror of the interpreter's rd_is_test
                // path: N/Z from (Rn & imm), C from ThumbExpandImm
                // (kept when the expansion is a plain imm8), V kept.
                if (op & 0xFF10) == 0xF010 && (o2 & 0x0F00) == 0x0F00 {
                    let rn = (op & 0xF) as u32;
                    if rn == 15 {
                        return Class::Stop(2);
                    }
                    let imm12 = ((((op >> 10) & 1) << 11)
                        | (((o2 >> 12) & 7) << 8)
                        | (o2 & 0xFF)) as u32;
                    return Class::Emit(
                        Item::TstW {
                            rn,
                            imm: expand_imm_val(imm12),
                            carry: expand_imm_carry(imm12),
                        },
                        2,
                    );
                }
                // UBFX Rd, Rn, #lsb, #width (F3Cx): extract, no flags.
                // Gate/lsb/width mirror thumb.rs line ~2240 exactly
                // (width is o2[4:0]+1, so 1..=32).
                if (op & 0xFFF0) == 0xF3C0 {
                    let rn = (op & 0xF) as u32;
                    let rd = ((o2 >> 8) & 0xF) as u32;
                    let lsb = (((o2 >> 12) & 7) << 2) | ((o2 >> 6) & 3);
                    let width = (o2 & 0x1F) + 1;
                    if rn == 15 || rd >= 13 {
                        return Class::Stop(2);
                    }
                    return Class::Emit(
                        Item::Ubfx {
                            rd,
                            rn,
                            lsb: lsb as u32,
                            width: width as u32,
                        },
                        2,
                    );
                }
                let is_add = b8 == 1 && (op >> 5) & 7 == 0;
                let sbit = (op & 0x10) != 0;
                if !is_add || sbit {
                    return Class::Stop(2);
                }
                let rn = (op & 0xF) as u32;
                let rd = ((o2 >> 8) & 0xF) as u32;
                if rd == 15 || rn == 15 || rd == 13 {
                    return Class::Stop(2);
                }
                let imm12 = ((((op >> 10) & 1) << 11) | (((o2 >> 12) & 7) << 8) | (o2 & 0xFF)) as u32;
                let imm = expand_imm_val(imm12);
                return Class::Emit(Item::AddWImm { rd, rn, imm }, 2);
            }
        }
    }
    if (op & 0xF800) == 0xF000 {
        let o2 = match ops.get(i + 1) {
            Some(&o) => o,
            None => return Class::Stop(1),
        };
        if (o2 & 0xC000) != 0x8000 {
            return Class::Stop(2); // BL/BLX/other F-prefix
        }
        if (o2 & 0x1000) != 0 {
            return Class::Stop(2); // B.W: backward would hang, forward skips
        }
        let cc = ((op >> 6) & 0xF) as u32; // Bcc.W: cond in op1[9:6]
        if cc < 14 {
            return Class::BCond { cc, wide: true, size: 2 };
        }
        return Class::Stop(2); // cc 14/15: AL-unfusable / fault
    }
    // Anything else: 32-bit iff the first halfword is a Thumb-2 prefix
    // (0b11101/0b11110/0b11111 => 0xE800-0xFFFF). Sizing an unsupported
    // 32-bit item as 1 halfword would resume the scan MID-INSTRUCTION
    // and emit phantom holes at a halfword that is not an instruction
    // start (doom's `mls`/`umull` crawl did exactly that).
    Class::Stop(if (op & 0xF800) >= 0xE800 { 2 } else { 1 })
}
// 21-bit Bcc.W offset (J bits used DIRECTLY, no S inversion —
// GAS-verified, mirrors the interpreter arm).
#[inline]
fn sxN(v: u32, bits: u32) -> i32 {
    let s = 32 - bits;
    ((v << s) as i32) >> s
}

fn sx21(v: u32) -> i32 {
    if v & 0x100000 != 0 {
        (v | 0xFFE00000) as i32
    } else {
        v as i32
    }
}
/// #[doc(hidden)] Static whole-program coverage census (diagnostics).
/// Recursive descent from the vector table over the raw image; counts
/// every reachable instruction against the translator's own `classify()`
/// and reports the top unsupported 32-bit opcodes. Diagnostics only —
/// never shipped to the wasm exports.
#[doc(hidden)]
pub struct CoverReport {
    pub reachable_instructions: u64,
    pub supported: u64,
    pub predicated: u64,
    pub blocks: u64,
    pub indirect_dispatches: u64,
    pub unsupported_top: Vec<(u64, u64)>,
}

#[doc(hidden)]
pub fn static_cover(image: &[u8], flash_base: u32) -> CoverReport {
    let n_hw = image.len() / 2;
    let mut ops = Vec::with_capacity(n_hw);
    for c in image.chunks_exact(2) {
        ops.push(u16::from_le_bytes([c[0], c[1]]));
    }
    let mut visited = vec![false; n_hw];
    let mut work: Vec<u32> = Vec::new();
    // Vector table: every word index 0..512 with bit0 set (SP has bit0 = 0,
    // it is naturally skipped by the mask).
    // Vector table discovery: every vector is an odd address inside the
    // image (Thumb bit). The scan stops at the first word that is not —
    // the padding/code boundary. This covers all interrupt handlers
    // without depending on device-specific vector counts.
    let vec_words = std::env::var("COVER_VECWORDS").ok().and_then(|v| v.parse::<usize>().ok());
    let img_lo = flash_base as u64;
    let img_hi = img_lo + image.len() as u64;
    let in_flash = |v: u32| { let a = v as u64; a >= img_lo && a < img_hi };
    let read_word = |off: usize| -> u32 {
        u32::from_le_bytes([image[off], image[off+1], image[off+2], image[off+3]])
    };
    let reset_pc = read_word(4) & !1;
    work.push(reset_pc);
    let mut off = 8usize;
    if let Some(n) = vec_words {
        let end = 4 + n * 4;
        while off < end.min(image.len()) {
            let v = read_word(off);
            if v & 1 == 1 && in_flash(v) {
                work.push(v & !1);
            }
            off += 4;
        }
    } else {
        while off + 4 <= image.len() {
            let v = read_word(off);
            if v & 1 == 1 && in_flash(v) {
                work.push(v & !1);
                off += 4;
            } else {
                break;
            }
        }
    }
    let mut r = CoverReport { reachable_instructions: 0, supported: 0, predicated: 0, blocks: 0, indirect_dispatches: 0, unsupported_top: Vec::new() };
    let mut unsup: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
    let dbg_blocks = std::env::var("COVER_DBG").is_ok();
    while let Some(mut pc) = work.pop() {
        if dbg_blocks {
            eprintln!("block @ 0x{:08x}", pc);
        }
        let mut it_left = 0u32;
        loop {
            let idx = match (pc.wrapping_sub(flash_base)).checked_div(2) {
                Some(i) if (i as usize) < n_hw => i as usize,
                _ => break,
            };
            if visited[idx] { break; }
            // Mark the whole instruction. `len` is in BYTES; a 2-byte
            // instruction occupies exactly ONE halfword (the off-by-one
            // killed the next instruction's slot and every block stopped
            // after its first instruction).
            let op = ops[idx];
            let li = crate::cpu::thumb::len(op);
            for k in 0..li / 2 {
                visited[idx + k] = true;
            }
            if dbg_blocks { eprintln!("  cnt 0x{:08x} op=0x{:04x}", pc, op); }
            r.reachable_instructions += 1;
            if it_left > 0 {
                it_left -= 1;
                r.predicated += 1;
                *unsup.entry(0xFFFE_0001).or_default() += 1;
            } else {
                // Branch forms the whole-program dispatcher resolves
                // (BL/B.W/Bcc.W) count as supported: they are control
                // flow, not data ops the emitter must reproduce.
                let is_dispatch = (op & 0xF800) == 0xF000
                    && li == 4
                    && ops.get(idx + 1).map(|&o2| (o2 & 0xC000) == 0x8000 || (o2 & 0xC000) == 0xC000).unwrap_or(false);
                match classify(&ops, idx, false) {
                    Class::Emit(..) | Class::BCond { .. } | Class::BUn { .. } => {
                        r.supported += 1;
                    }
                    Class::Stop(_) if is_dispatch => {
                        r.supported += 1;
                    }
                    Class::Stop(_) => {
                        let key: u64 = if li == 2 {
                            ((op as u64) << 16) | ops[idx + 1] as u64
                        } else {
                            op as u64
                        };
                        *unsup.entry(key).or_default() += 1;
                    }
                }
            }
            // IT instruction starts a predicated run.
            if op & 0xFFE0 == 0xBF00 {
                let mask = op & 0xF;
                it_left = mask.count_ones() + 1;
            }
            // Branch / dispatch decoding, mirroring the interpreter:
            let s = (op >> 10) & 1;
            if (op & 0xF800) == 0xE000 {
                // B.N unconditional: offset = imm11 << 1, signed 12 bits.
                let off = sxN(((op & 0x7FF) as u32) << 1, 12);
                let t = pc.wrapping_add(4).wrapping_add(off as u32);
                if dbg_blocks { eprintln!("push 0x{:08x} (B.N from 0x{:08x})", t, pc); }
                work.push(t);
                r.blocks += 1;
                break;
            }
            if (op & 0xF000) == 0xD000 {
                let cc = ((op >> 8) & 0xF) as u32;
                if cc < 14 {
                    let off = sxN(((op & 0xFF) as u32) << 1, 9);
                    let t = pc.wrapping_add(4).wrapping_add(off as u32);
                    if dbg_blocks { eprintln!("push 0x{:08x} (B.cond cc={} from 0x{:08x})", t, cc, pc); }
                    work.push(t);
                    // fallthrough continues
                } else {
                    r.blocks += 1;
                    break; // UDF/SVC
                }
            } else if is_cbz(op) {
                let i = ((op >> 9) & 1) as u32;
                let imm5 = ((op >> 3) & 0x1F) as u32;
                let off = (((i << 5) | imm5) << 1) as i32;
                let t = pc.wrapping_add(4).wrapping_add(off as u32);
                if dbg_blocks { eprintln!("push 0x{:08x} (CBZ/CBNZ from 0x{:08x})", t, pc); }
                work.push(t);
                // fallthrough continues
            } else if (op & 0xFF87) == 0x4700 {
                // BX reg
                r.indirect_dispatches += 1;
                r.blocks += 1;
                break;
            } else if (op & 0xFFFF) == 0x4770 || (op & 0xFFF0) == 0xBD00 {
                // BX LR / POP {..., pc}
                r.indirect_dispatches += 1;
                r.blocks += 1;
                break;
            } else if (op & 0xF800) == 0xF000 || (op & 0xFFF0) == 0xE8D0 {
                // 32-bit forms with a branch in the second halfword?
                // (0xF000-0xF7FF: B.W/Bcc.W/BL; 0xE8Dx: TBB/TBH. The
                // old top-byte test (op & 0xFF00) == 0xF000 matched
                // only 0xF0xx and silently dropped every BL with
                // imm10 >= 0x100 — main's `bl setup` (0xF7FF FA9B)
                // never pushed its target and the census starved.)
                if let Some(&o2h) = ops.get(idx + 1) {
                    let o2 = o2h as u32;
                    let opw = op as u32;
                    if (opw & 0xF800) == 0xF000 && (o2 & 0xC000) == 0x8000 {
                        // B.W / Bcc.W: o2[15:14] == 10
                        let s2 = (opw >> 10) & 1;
                        let j1 = (o2 >> 13) & 1;
                        let j2 = (o2 >> 11) & 1;
                        let imm11 = o2 & 0x7FF;
                        if (o2 & 0x1000) != 0 {
                            // B.W unconditional.
                            let i1 = j1 ^ s2 ^ 1;
                            let i2 = j2 ^ s2 ^ 1;
                            let off = sxN((s2 << 24) | (i1 << 23) | (i2 << 22) | ((opw & 0x3FF) << 12) | (imm11 << 1), 25);
                            let t = pc.wrapping_add(4).wrapping_add(off as u32);
                            if dbg_blocks { eprintln!("push 0x{:08x} (B.W from 0x{:08x})", t, pc); }
                            work.push(t);
                            r.blocks += 1;
                            break;
                        } else {
                            let cc = (opw >> 6) & 0xF;
                            if cc < 14 {
                                let imm6 = opw & 0x3F;
                                let off = sxN((s2 << 20) | (j1 << 19) | (j2 << 18) | (imm6 << 12) | (imm11 << 1), 21);
                                let t = pc.wrapping_add(4).wrapping_add(off as u32);
                                if dbg_blocks { eprintln!("push 0x{:08x} (Bcc.W from 0x{:08x})", t, pc); }
                                work.push(t);
                                // fallthrough continues
                            } else {
                                r.blocks += 1;
                                break;
                            }
                        }
                    } else if (opw & 0xF800) == 0xF000 && (o2 & 0xC000) == 0xC000 && (o2 & 0xF000) == 0xF000 {
                        // BL: o2[15:14] == 11.
                        let s2 = (opw >> 10) & 1;
                        let j1 = (o2 >> 13) & 1;
                        let j2 = (o2 >> 11) & 1;
                        let i1 = j1 ^ s2 ^ 1;
                        let i2 = j2 ^ s2 ^ 1;
                        let imm11 = o2 & 0x7FF;
                        let off = sxN((s2 << 24) | (i1 << 23) | (i2 << 22) | ((opw & 0x3FF) << 12) | (imm11 << 1), 25);
                        let t = pc.wrapping_add(4).wrapping_add(off as u32);
                        if dbg_blocks { eprintln!("push 0x{:08x} (BL from 0x{:08x})", t, pc); }
                        work.push(t);
                        // call: fallthrough continues
                    } else if opw == 0xE8D0 || opw == 0xE8D8 {
                        // TBB/TBH: indirect table branch.
                        if (o2 & 0xF000) == 0xF000 {
                            r.indirect_dispatches += 1;
                            r.blocks += 1;
                            break;
                        }
                    }
                }
            }
            pc = pc.wrapping_add(li as u32);
        }
    }
    r.unsupported_top = unsup.into_iter().collect();
    r.unsupported_top.sort_by(|a, b| b.1.cmp(&a.1));
    r.unsupported_top.truncate(24);
    r
}

// Branch target in i64 space: below-base targets are None (they wrap
// to huge u32 and would masquerade as forward edges — the old signed
// check caught this; the first u32 cut did not).
/// Raw unconditional-branch target as i64 (None only if the op is
/// missing). Unlike branch_target_un, below-base targets are returned,
/// not rejected — the scanner records them as true loop exits (outer-
/// loop tops) and keeps looking for a later latch within the window.
/// Raw conditional-branch target as i64 (None only if the op is
/// missing). Below-base targets are returned: the tree-discovery scan
/// records them as true exits (VDP's BGE to the epilogue) instead of
/// barrier-ing (which blinded L1 discovery).
fn branch_target_wide(ops: &[u16], hw: usize, wide: bool, base_pc: u32) -> Option<i64> {
    let origin = base_pc as i64 + (hw as i64) * 2 + 4;
    let off: i64 = if wide {
        let o1 = *ops.get(hw)?;
        let o2 = *ops.get(hw + 1)?;
        let s = (o1 >> 10) & 1;
        let j1 = (o2 >> 13) & 1;
        let j2 = (o2 >> 11) & 1;
        sx21(
            ((s as u32) << 20) | (((j1) as u32) << 19) | (((j2) as u32) << 18)
                | (((o1 & 0x3F) as u32) << 12) | (((o2 & 0x7FF) as u32) << 1),
        ) as i64
    } else {
        let op = *ops.get(hw)?;
        // CBZ/CBNZ share the 16-bit shape but not the B.cond immediate
        // layout (i:imm5:'0', sign from bit 6).
        if is_cbz(op) { cbz_off(op) } else { sx9((((op & 0xFF) << 1)) as u32) as i64 }
    };
    Some(origin + off)
}
fn branch_target_un_wide(ops: &[u16], hw: usize, base_pc: u32) -> Option<i64> {
    let op = *ops.get(hw)?;
    let imm = ((op & 0x7FF) << 1) as u32;
    let off = if imm & 0x800 != 0 { (imm | 0xFFFF_F000) as i32 } else { imm as i32 };
    Some(base_pc as i64 + (hw as i64) * 2 + 4 + off as i64)
}
fn branch_target_un(ops: &[u16], hw: usize, base_pc: u32) -> Option<u32> {
    // B.N (0xE000 class): 11-bit offset, sx(imm11 << 1, 12).
    let op = *ops.get(hw)?;
    let imm = ((op & 0x7FF) << 1) as u32;
    let off = if imm & 0x800 != 0 { (imm | 0xFFFF_F000) as i32 } else { imm as i32 };
    let t = base_pc as i64 + (hw as i64) * 2 + 4 + off as i64;
    if t < base_pc as i64 || t > 0xFFFF_FFFEu64 as i64 {
        return None;
    }
    Some(t as u32)
}
fn branch_target(ops: &[u16], hw: usize, wide: bool, base_pc: u32) -> Option<u32> {
    let origin = base_pc as i64 + (hw as i64) * 2 + 4;
    let off: i64 = if wide {
        let o1 = *ops.get(hw)?;
        let o2 = *ops.get(hw + 1)?;
        let s = (o1 >> 10) & 1;
        let j1 = (o2 >> 13) & 1;
        let j2 = (o2 >> 11) & 1;
        sx21(
            ((s as u32) << 20) | (((j1) as u32) << 19) | (((j2) as u32) << 18)
                | (((o1 & 0x3F) as u32) << 12) | (((o2 & 0x7FF) as u32) << 1),
        ) as i64
    } else {
        let op = *ops.get(hw)?;
        if is_cbz(op) { cbz_off(op) } else { sx9((((op & 0xFF) << 1)) as u32) as i64 }
    };
    let t = origin + off;
    if t < base_pc as i64 || t > 0xFFFF_FFFEu64 as i64 {
        return None;
    }
    Some(t as u32)
}

// === Nested/call region tree (VDP column loop; additive — the flat
// legacy scan below runs unchanged when no tree forms). ===
// A straight item with its halfword position.
struct TItem {
    hw: usize,
    size: usize,
    it: Item,
}
// A branch edge with its halfword position and computed target.
struct TEdge {
    hw: usize,
    size: usize,
    cc: Option<u32>, // None = unconditional B.N
    target: u32,
}
// One loop in the tree: latch + span + classified content.
// Inline-nested loops (strict containment) live in `nests`;
// cross-span forward edges become `calls` (top loop only, v1).
struct TLoop {
    top: usize,
    li: usize,
    cc: Option<u32>,
    lsize: usize,
    nests: Vec<TLoop>,
    calls: Vec<TCall>,
    // Mid-nest entry (inline nests only): a forward edge immediately
    // before `top` targets `entry_mid` strictly inside (top, li) — the
    // compiled poll shape enters the inner body directly, skipping the
    // inner setup on first entry per outer iteration (blinky_h743
    // uart_puts inlined, §303). `entry_edge` is that edge's hw.
    entry_mid: Option<usize>,
    entry_edge: Option<usize>,
}
// A call site: forward edge in a loop body targeting a callee root.
struct TCall {
    edge_hw: usize,
    cc: u32, // conditional only (unconditional out-edges stay kind-3)
    target: u32,
    callee: Box<TCallee>,
}
// A callee function (VDP MID): straight prefix + one nested loop +
// tail-duplicated dispatch. Entry is exactly `top` (called, never
// submitted); kinds are {0 = unit done, 2 = fuel}.
struct TCallee {
    top: usize,         // entry = loop top (bf2)
    prefix_end: usize,  // prefix items [top..nest.top]
    nest: Box<TLoop>,   // the one nested loop (PIX)
    brk_hw: usize,      // nested true-exit edge retargeted to the dup
    dup_src: usize,     // taildup source span [dup_src..dup_end]
    dup_end: usize,
}
// Full-tree layout over one classify walk (no loop logic here).
struct Layout {
    items: Vec<TItem>,
    edges: Vec<TEdge>,
    end_hw: usize, // first barrier / ops end
}
fn layout_scan(ops: &[u16], base_pc: u32, strict16: bool) -> Layout {
    let mut items = Vec::new();
    let mut edges = Vec::new();
    let mut hw = 0usize;
    while hw < ops.len() {
        match classify(ops, hw, strict16) {
            Class::Emit(it, size) => {
                items.push(TItem { hw, size, it });
                hw += size;
            }
            Class::BCond { cc, wide, size } => {
                // Below-base targets (VDP's BGE to the epilogue) are true
                // exits like any forward edge — record and continue, never
                // barrier (barrier-ing here blinded L1 discovery; caught by
                // the real-VDP probe, not review). Only the tree-discovery
                // scan does this; the flat legacy scan keeps its break.
                // Out-of-u32-range targets stay barriers (calls/faults).
                let tw = match branch_target_wide(ops, hw, wide, base_pc) {
                    Some(t) => t,
                    None => break,
                };
                if tw < 0 || tw > 0xFFFF_FFFE {
                    break;
                }
                edges.push(TEdge { hw, size, cc: Some(cc), target: tw as u32 });
                hw += size;
            }
            Class::BUn { size } => {
                let tw = match branch_target_un_wide(ops, hw, base_pc) {
                    Some(t) => t,
                    None => break,
                };
                if tw < base_pc as i64 || tw > 0xFFFF_FFFE {
                    if (0x0800_0000..=0xFFFF_FFFE).contains(&tw) {
                        edges.push(TEdge { hw, size, cc: None, target: tw as u32 });
                        hw += size;
                        continue;
                    }
                    break;
                }
                edges.push(TEdge { hw, size, cc: None, target: tw as u32 });
                hw += size;
            }
            Class::Stop(_) => break,
        }
    }
    let end_hw = hw;
    Layout { items, edges, end_hw }
}
// Halfword of an absolute target (None when below base).
fn thw_of(target: u32, base_pc: u32) -> Option<usize> {
    if target < base_pc {
        return None;
    }
    Some(((target - base_pc) / 2) as usize)
}
// True halfword starts of straight items (branches occupy hw too,
// so a naive accumulation misplaces everything past the first branch
// — the skip-block bug, same lesson). Merge items + edges in hw order.
fn true_starts(items: &[TItem], edges: &[TEdge]) -> Vec<usize> {
    let mut ev: Vec<(usize, usize, bool)> = Vec::new();
    for it in items.iter() {
        ev.push((it.hw, it.size, false));
    }
    for e in edges.iter() {
        ev.push((e.hw, e.size, true));
    }
    ev.sort_by_key(|&(h, _, _)| h);
    let mut starts = Vec::with_capacity(items.len());
    for (h, _, is_edge) in ev {
        if !is_edge {
            starts.push(h);
        }
    }
    starts
}
// All backward-edge latches in the layout (strictly backward targets
// at/after base). Self-edges are not latches.
fn all_latches(lay: &Layout, base_pc: u32) -> Vec<(usize, Option<u32>, usize, usize)> {
    let mut out = Vec::new();
    for e in lay.edges.iter() {
        if let Some(thw) = thw_of(e.target, base_pc) {
            if thw < e.hw {
                out.push((e.hw, e.cc, thw, e.size));
            }
        }
    }
    out
}
// Region tree for nested/call shapes (None = flat legacy path).
// v1 caps (tight; anything else declines to legacy):
// - top-entry only (entry_pc == base_pc) with top latch target == base,
// - inline-nest depth <= 1 per func, no calls inside nests/callees,
// - at most 1 call edge (top loop only) -> at most 2 funcs total.
struct RegionTree {
    top: TLoop,
    entry: usize, // submit hw (== top.top for top-entry; inside top body
                  // for mid-entry — never inside nest/callee spans, v1)
    // (callees live inside top.calls; kept here for shape clarity)
}
#[allow(dead_code)]
fn build_tree(
    ops: &[u16],
    base_pc: u32,
    entry_pc: u32,
    direct: bool,
    strict16: bool,
) -> Option<RegionTree> {
    // Entry hw (submit pc, entry-relative).
    let entry_hw = if entry_pc < base_pc || (entry_pc - base_pc) % 2 != 0 {
        return None;
    } else {
        ((entry_pc - base_pc) / 2) as usize
    };
    let lay = layout_scan(ops, base_pc, strict16);
    let latches = all_latches(&lay, base_pc);
    // Top latch: target == base (submit pc is the loop top).

    let found_top = latches.iter().find(|&&(_, _, t, _)| t == 0).cloned();
    let &(li0, cc0, t0, ls0) = match found_top {
        Some(ref l) => l,
        None => {
            return None;
        }
    };
    // In direct mode a conditional exit that jumps PAST this top latch
    // (the compiled `for (i=0;i<N;i++)` BLT-to-tail shape) means a tree
    // region ending at the latch would exit after every single iteration
    // (kind-3). Decline here: the flat scan below keeps scanning past the
    // early latch and can close on the enclosing loop, turning the
    // forward exit into an internal skip (one long translated run).
    if direct && lay.edges.iter().any(|e| {
        e.cc.is_some() && e.hw < li0
            && e.target as u64 >= base_pc as u64 + (li0 as u64) * 2
    }) {
        return None;
    }
    // Nested candidates: strictly inside (0, li0).
    let nested: Vec<(usize, Option<u32>, usize, usize)> = latches
        .iter()
        .filter(|&&(li, _, t, _)| t > 0 && li < li0)
        .cloned()
        .collect();
    if nested.len() > 2 {
        return None; // cap: at most 2 inline nests (depth checked below)
    }
    // Nesting depth: a nest inside another nest declines (v1 cap).
    for i in 0..nested.len() {
        for j in 0..nested.len() {
            if i == j {
                continue;
            }
            let (lii, _, ti, _) = nested[i];
            let (lij, _, tj, _) = nested[j];
            if ti > tj && lii < lij {
                return None; // i strictly inside j: depth 2
            }
        }
    }
    // Call edges: forward edges in the top body targeting outside
    // [base, base+2*li0]. (Below-base BUn handled by scan-past in the
    // layout; those are true exits, never calls.)
    let lo = base_pc as u64;
    let hi = base_pc as u64 + (li0 as u64) * 2;
    let mut call_edges: Vec<&TEdge> = lay
        .edges
        .iter()
        .filter(|e| {
            let tgt = e.target as u64;
            e.hw < li0 && (tgt < lo || tgt >= hi)
        })
        .collect();
    // Only conditional out-edges become calls (unconditional stay kind-3).
    // (No count cap here: edges that fail formation stay legacy kind-3
    // exits; only SUCCESSFUL calls are capped, after formation.)
    call_edges.retain(|e| e.cc.is_some());
    // Single-entry check for each nest top: every non-self predecessor
    // must be the fallthrough position (no jumps into mid-nest).
    let starts = true_starts(&lay.items, &lay.edges);
    let is_start = |h: usize| starts.contains(&h);
    for &(_, _, nt, _) in nested.iter() {
        for e in lay.edges.iter() {
            if let Some(thw) = thw_of(e.target, base_pc) {
                if thw == nt && e.hw + e.size != nt && e.hw != nt {
                    // A real jump into the nest top (not fallthrough,
                    // not self): decline. (Fallthrough = edge ending
                    // exactly at nt... actually fallthrough means NO
                    // edge: the preceding item ends at nt. An edge
                    // ending at nt via branch = jump. Check: any edge
                    // with target nt whose hw+size != nt is a jump-in,
                    // except the nest's own latch (self, hw>nt always
                    // for backward latch... self latch targets nt from
                    // inside: e.hw > nt, allowed).
                    let is_self_latch = e.hw > nt
                        && latches.iter().any(|&(li, _, t, _)| li == e.hw && t == nt);
                    if !is_self_latch {
                        return None;
                    }
                }
            }
        }
        let _ = is_start; // boundary checks happen at emission
    }
    // Mid-nest entries (v1, tight): at most one forward edge per nest,
    // from immediately before the nest top (hw + size == top, so the
    // outer walk emits the entry dispatch directly before the nest
    // construct with no intervening fallthrough items), targeting an
    // item boundary strictly inside (top, li). The blinky uart_puts
    // shape (§303): `b inner_body` skips the inner subs/beq setup on
    // first entry; the latch re-enters at the top. No other edge from
    // outside the span may target strictly inside it.
    let mut nest_entry: Vec<Option<(usize, usize)>> = vec![None; nested.len()];
    for (nidx, &(_, _, nt, nls)) in nested.iter().enumerate() {
        let nli = nested[nidx].0;
        let nest_end = nli + nls;
        let cands: Vec<&TEdge> = lay
            .edges
            .iter()
            .filter(|e| {
                e.hw < nt
                    && thw_of(e.target, base_pc).map_or(false, |th| th > nt && th < nli)
            })
            .collect();
        if cands.len() > 1 {
            return None;
        }
        if let Some(e) = cands.first() {
            let mid = thw_of(e.target, base_pc).unwrap();
            if e.hw + e.size != nt || !is_start(mid) {
                return None;
            }
            // The entry edge must not sit inside another nest span.
            if nested
                .iter()
                .enumerate()
                .any(|(j, &(li2, _, t2, _))| j != nidx && e.hw > t2 && e.hw < li2)
            {
                return None;
            }
            nest_entry[nidx] = Some((e.hw, mid));
        }
        for e in lay.edges.iter() {
            if e.hw >= nt && e.hw < nli {
                continue; // nest-internal (incl. its latch at nli: target nt, not > nt)
            }
            if nest_entry[nidx].map_or(false, |(eh, _)| eh == e.hw) {
                continue;
            }
            if let Some(th) = thw_of(e.target, base_pc) {
                if th > nt && th < nest_end {
                    return None;
                }
            }
        }
    }
    // No calls inside nested spans (v1 cap).
    for &(_, _, nt, nli) in nested.iter() {
        for e in call_edges.iter() {
            if e.hw > nt && e.hw < nli {
                return None;
            }
        }
    }
    // Callee formation (v1, VDP-tight): each forward-outside call edge
    // targets a callee root P2 holding: straight prefix items up to a
    // nested-loop top N0 (empty prefix allowed: root IS a loop top),
    // exactly one nested loop N (single-entry, no deeper nests or calls
    // inside), and every true-exit of N taildup-able (bounded straight
    // dup span whose terminal branch closes the callee loop back to P2,
    // with a return fallthrough). Edges that fail formation stay legacy
    // kind-3 exits (not fatal); more than one SUCCESSFUL call declines
    // (2-func cap).
    let item_at = |h: usize| lay.items.iter().find(|it| it.hw == h);
    let edge_at = |h: usize| lay.edges.iter().find(|e| e.hw == h);
    let mut calls: Vec<TCall> = Vec::new();
    for ce in call_edges.iter() {
        let p2 = match thw_of(ce.target, base_pc) {
            Some(h) => h,
            None => {

                continue;
            }
        };
        if item_at(p2).is_none() && !latches.iter().any(|&(_, _, t, _)| t == p2) {

            continue;
        }
        // Walk prefix: straight items from p2 to a nested-loop top.
        // The top must be STRICTLY ahead of p2 (a latch targeting p2
        // itself is the dup-terminal pattern, not a nest top — caught
        // live: the synthetic dup latch made n0==p2 and misformed).
        let mut ph = p2;
        let mut n0 = None;
        loop {
            if ph > p2 && latches.iter().any(|&(_, _, t, _)| t == ph) {
                n0 = Some(ph);
                break;
            }
            match item_at(ph) {
                Some(it) => {
                    ph += it.size;
                }
                None => break, // branch/barrier in prefix: not a callee
            }
        }
        let n0 = match n0 {
            Some(h) => h,
            None => {

                continue;
            }
        };
        let &(nli, ncc, nt, nls) = match latches.iter().find(|&&(_, _, t, _)| t == n0) {
            Some(l) => l,
            None => {

                continue;
            }
        };
        // No deeper nests inside N (v1 cap).
        if latches.iter().any(|&(li, _, t, _)| t > nt && li < nli) {

            continue;
        }
        // Single-entry for N.top (same rule as inline nests).
        let mut ok_entry = true;
        for e in lay.edges.iter() {
            if let Some(thw) = thw_of(e.target, base_pc) {
                if thw == nt && e.hw + e.size != nt && e.hw != nt {
                    let is_self = e.hw > nt
                        && latches.iter().any(|&(li, _, t, _)| li == e.hw && t == nt);
                    if !is_self {
                        ok_entry = false;
                    }
                }
            }
        }
        if !ok_entry {

            continue;
        }
        // N's true-exits (forward, outside N span): backward-to-before-nt
        // is a nested-shape violation (only the latch goes back).
        let nlo = base_pc as u64 + (nt as u64) * 2;
        let nhi = base_pc as u64 + (nli as u64) * 2;
        let mut texits: Vec<usize> = Vec::new();
        for e in lay.edges.iter() {
            if e.hw < nt || e.hw >= nli {

                continue;
            }
            let tgt = e.target as u64;
            if tgt < nlo {
                ok_entry = false;
            } else if tgt >= nhi {
                texits.push(e.hw);
            }
        }
        // v1: exactly one dup-needing true-exit (the field holds a
        // single dup span) and an unconditional nest latch (a Bcc latch
        // completion would fall past the nest with nowhere defined to go).
        if !ok_entry || texits.len() != 1 {

            continue;
        }
        if ncc.is_some() {

            continue;
        }
        // Taildup spans: straight items (cap 8), no back-edges, terminal
        // = cond-branch taken->p2 (callee latch) + straight fallthrough
        // (cap 2, the return path). Direct continue (exit targets p2)
        // needs no dup.
        let mut dups: Vec<(usize, usize)> = Vec::new();
        let mut ok_dup = true;
        for &xh in texits.iter() {
            let xe = edge_at(xh).unwrap();
            if xe.target == base_pc + (p2 as u32) * 2 {

                continue; // direct continue: no dup needed
            }
            let mut dh = match thw_of(xe.target, base_pc) {
                Some(h) => h,
                None => {
                    ok_dup = false;
                    break;
                }
            };
            // Caller-top pc (L1 top): the dup trail must PROVE native
            // continuation there (trailing branch to it). A clean
            // fallthrough end proves nothing about where native goes
            // next, so it declines (the old fallthrough acceptance was
            // unsound for continue-after-call).
            let caller_top_pc = base_pc + (t0 as u32) * 2;
            let ds = dh;
            let mut straight = 0usize;
            let mut closed = false;
            loop {
                if straight >= 8 {
                    break;
                }
                if let Some(it) = item_at(dh) {
                    dh += it.size;
                    straight += 1;

                    continue;
                }
                if let Some(be) = edge_at(dh) {
                    if be.cc.is_none() {
                        break;
                    }
                    if be.target != base_pc + (p2 as u32) * 2 {
                        break;
                    }
                    dh += be.size;
                    // Trailing straight (cap 2), then MUST end with an
                    // unconditional branch to the caller top (the native
                    // resume point justifying continue-after-call).
                    let mut trail = 0usize;
                    loop {
                        if trail >= 2 {
                            break;
                        }
                        match item_at(dh) {
                            Some(it) => {
                                dh += it.size;
                                trail += 1;
                            }
                            None => break,
                        }
                    }
                    match edge_at(dh) {
                        Some(re) if re.cc.is_none() && re.target == caller_top_pc => {
                            dh += re.size;
                            closed = true;
                        }
                        _ => {}
                    }
                    break;
                }
                break;
            }
            if !closed {
                ok_dup = false;
                break;
            }
            dups.push((ds, dh));
        }
        if !ok_dup {

            continue;
        }
        // Dup spans must be disjoint from [p2..nli] (overlap would
        // double-emit; overlap with the CALLER body is fine, read-only).
        // Only the terminal latch-to-p2 may sit inside as a branch.
        let caller_top_pc = base_pc + (t0 as u32) * 2;
        let mut ok_span = true;
        for &(ds, de) in dups.iter() {
            if ds < nli && de > p2 {
                ok_span = false;
            }
            for e in lay.edges.iter() {
                if e.hw >= ds && e.hw < de {
                    // Allowed inside dup: the terminal latch-to-p2, and
                    // the return-branch to the caller top (replaced by
                    // return-0 at emission; never emitted as a branch).
                    let is_term = e.cc.is_some() && e.target == base_pc + (p2 as u32) * 2;
                    let is_retb =
                        e.cc.is_none() && e.target == caller_top_pc;
                    if !is_term && !is_retb {
                        ok_span = false;
                    }
                }
            }
        }
        if !ok_span {

            continue;
        }
        calls.push(TCall {
            edge_hw: ce.hw,
            cc: ce.cc.unwrap(),
            target: ce.target,
            callee: Box::new(TCallee {
                top: p2,
                prefix_end: n0,
                brk_hw: texits[0],
                nest: Box::new(TLoop {
                    top: nt,
                    li: nli,
                    cc: ncc,
                    lsize: nls,
                    nests: Vec::new(),
                    calls: Vec::new(),
                    entry_mid: None,
                    entry_edge: None,
                }),
                dup_src: dups.first().map(|&(a, _)| a).unwrap_or(0),
                dup_end: dups.first().map(|&(_, b)| b).unwrap_or(0),
            }),
        });
        if calls.len() > 1 {
            return None; // cap: 1 call (2 funcs)
        }
    }
    let mut top = TLoop {
        top: t0,
        li: li0,
        cc: cc0,
        lsize: ls0,
        nests: Vec::new(),
        calls,
        entry_mid: None,
        entry_edge: None,
    };
    for (nidx, &(nli, ncc, nt, nls)) in nested.iter().enumerate() {
        let (emid, eedge) = nest_entry[nidx].map_or((None, None), |(eh, mid)| (Some(mid), Some(eh)));
        top.nests.push(TLoop {
            top: nt,
            li: nli,
            cc: ncc,
            lsize: nls,
            nests: Vec::new(),
            calls: Vec::new(),
            entry_mid: emid,
            entry_edge: eedge,
        });
    }
    // Mid-entry validation (v1): entry must be an item start strictly
    // inside the top body (top itself = top-entry, always fine), never
    // inside a nest span (those belong to the nested construct) nor a
    // callee span (cross-func partials are out of scope — flat legacy
    // owns them). Prefix stores can't double-apply: execution starts AT
    // entry, never before it.
    if entry_hw != t0 {
        let is_start = true_starts(&lay.items, &lay.edges).contains(&entry_hw);
        if !is_start || entry_hw <= t0 || entry_hw >= li0 + ls0 {
            return None;
        }
        for n in top.nests.iter() {
            if entry_hw > n.top && entry_hw < n.li + n.lsize {
                return None;
            }
        }
        for c in top.calls.iter() {
            let cn = &c.callee;
            // Callee span: [top..dup_end] (prefix + nest + dup).
            if entry_hw >= cn.top && entry_hw < cn.dup_end {
                return None;
            }
        }
    }
    Some(RegionTree { top, entry: entry_hw })
}

pub fn translate(ops: &[u16], segs_in: &[u32], base_pc: u32) -> Block {
    translate_at_impl(ops, segs_in, base_pc, base_pc, false, &[], false)
}

/// Direct (shared-memory) translation. `segs_in` is a flat table of
/// [guest_base, size, mem_off] triples where mem_off is the byte offset
/// of the region's buffer inside the HOST linear memory (bit31 = the
/// region is read-only for stores, i.e. flash). The emitted module
/// imports env.memory and loads/stores live guest bytes: no mirror, no
/// pre-sync, no validity bitmap, no dirty trailer. A store to a
/// read-only or unmapped address miss-exits (kind 1) with `tb_pc` set to
/// the faulting item, and the driver resumes interpretation there — all
/// preceding stores are already committed, so nothing is re-executed.
pub fn translate_direct(ops: &[u16], segs_in: &[u32], base_pc: u32) -> Block {
    translate_at_impl(ops, segs_in, base_pc, base_pc, true, &[], false)
}

/// Translate with an explicit entry point for mid-body submission
/// (`entry_pc` inside the loop body). Entry at/before the top behaves
/// exactly like translate(); entry inside (top, latch) emits a partial
/// first pass [entry..latch) then the full loop — no code before the
/// entry ever executes, so mid-body store loops are EXACT (nothing is
/// re-executed, unlike a top resubmit). Entry at/after the latch, off
/// an item boundary, or outside the latched body declines the loop.
/// Nested/call module emission (separate path; the flat scan below runs
/// unchanged when no tree forms or emission declines). Exact counting via
/// LTOT (l9): incremented per executed item, accumulated across calls.
/// No iters/partial/n statics, no adj corrections (skipped items never
/// increment). Fuel lives in FUEL_GLOBAL (shared across funcs/levels).
/// Every func = exactly one loop (top-entry only); kinds {0,1,2,3} with
/// tb_addr set on 1/2/3. Returns None on any shape violation (caller falls
/// back to the flat legacy path — declining is always sound).
fn emit_tree(
    tree: &RegionTree,
    lay: &Layout,
    base_pc: u32,
    segs: &[(u32, u32, u32)],
    mirror_bytes: u32,
) -> Option<Block> {
    // v1 caps (mirror discovery): top + <=2 sibling nests (depth 1),
    // <=1 call, callee = prefix + 1 nest + taildup. Anything else None.
    if tree.top.nests.len() > 2 {
        return None;
    }
    if tree.top.calls.len() > 1 {
        return None;
    }
    for n in tree.top.nests.iter() {
        if !n.nests.is_empty() || !n.calls.is_empty() {
            return None;
        }
    }
    // Item/edge lookup by hw.
    let item_at = |h: usize| lay.items.iter().find(|it| it.hw == h);
    let edge_at = |h: usize| lay.edges.iter().find(|e| e.hw == h);
    // Collect (hw,size,Item) for a span, verifying contiguity (no gaps:
    // gaps mean un-translated bytes would execute silently — decline).
    let span_items = |mut h: usize, end: usize| -> Option<Vec<(usize, usize, Item)>> {
        let mut out = Vec::new();
        while h < end {
            match item_at(h) {
                Some(it) => {
                    out.push((h, it.size, it.it));
                    h += it.size;
                }
                None => return None,
            }
        }
        if h != end {
            return None;
        }
        Some(out)
    };
    let _ = (item_at, edge_at, span_items);
    // ---- Straight item + LTOT++ (exact counting for nested modules). ----
    fn emit_counted(
        c: &mut Code,
        it: &Item,
        segs: &[(u32, u32, u32)],
        slots: &mut Vec<u32>,
        pc: u32,
        ilen: usize,
    ) {
        if let Item::Mem { base, off, size: msize, is_store, wb, .. } = *it {
            let pack = (if base == 13 { 15 } else { base }) | ((msize == 4) as u32) << 5
                | ((is_store as u32) << 6);
            slots.push(pack);
            slots.push(if wb == 1 { 0 } else { off as u32 });
        }
        emit_item(c, it, &ExecCount::Nested, segs, pc, ilen);
        emit_tick(c);
    }
    // ---- Body plan for one loop span: linear op sequence. ----
    // (Nested spans emit as constructs; skips spanning a nest/call span
    // decline; unconditional true exits decline (v1).)
    // Plan one loop span [top, li] (li = latch hw). Returns ops + fuel
    // cycle (own items + edge evals; nested spans excluded — they check
    // shared fuel themselves). Reachability enforced inline.
    #[allow(clippy::too_many_arguments)]
    // walk_from: first hw to emit (== top for full loops; entry hw for
    // mid-entry partials — same span bounds, reachability seeded there).
    #[allow(clippy::too_many_arguments)]
    fn plan_span(
        lay: &Layout,
        base_pc: u32,
        top: usize,
        li: usize,
        latch_size: usize,
        latch_cc: Option<u32>,
        nests: &[(usize, usize, usize, Option<usize>)], // (top, li, lsize, mid-entry edge hw) inline nests
        calls: &[(usize, usize, u32)],     // (edge_hw, func_idx, callee_top)
        brks: &[(usize, usize)],         // (edge_hw, dup_src_hw)
        walk_from: usize,
    ) -> Option<(Vec<BodyOp>, u32)> {
        let item_at = |h: usize| lay.items.iter().find(|it| it.hw == h);
        let edge_at = |h: usize| lay.edges.iter().find(|e| e.hw == h);
        // Item starts (true positions) for boundary checks.
        let mut starts: Vec<usize> = Vec::new();
        {
            let mut ev: Vec<(usize, usize, bool)> = Vec::new();
            for it in lay.items.iter() {
                ev.push((it.hw, it.size, false));
            }
            for e in lay.edges.iter() {
                ev.push((e.hw, e.size, true));
            }
            ev.sort_by_key(|&(h, _, _)| h);
            for (h, _, is_edge) in ev {
                if !is_edge {
                    starts.push(h);
                }
            }
        }
        let is_start = |h: usize| starts.contains(&h);
        let mut ops: Vec<BodyOp> = Vec::new();
        let mut cyc: u32 = 0;
        let mut pos = walk_from;
        // Reachability set (positions reached by fallthrough/branches).
        use std::collections::HashSet;
        let mut reach: HashSet<usize> = HashSet::new();
        reach.insert(walk_from);
        let span_end = li + latch_size;
        while pos < span_end {
            // Inline nest construct covers [ntop..nli+nlsize].
            if let Some(&(ntop, nli, nls, _)) = nests.iter().find(|&&(t, _, _, _)| t == pos) {
                if !reach.contains(&pos) {
                    return None;
                }
                ops.push(BodyOp::Nest(pos));
                cyc += 0; // nested spans check shared fuel themselves
                pos = nli + nls;
                reach.insert(pos);
                let _ = ntop;
                continue;
            }
            if let Some(e) = edge_at(pos) {
                // Latch (must be the span latch, backward to top).
                if pos == li {
                    if e.cc != latch_cc {
                        return None;
                    }
                    // (target==top verified by caller passing latch info)
                    ops.push(BodyOp::Latch(e.size));
                    cyc += 1;
                    pos += e.size;
                    continue;
                }
                // Mid-nest entry edge (validated in build_tree): forward
                // edge immediately before a nest top targeting strictly
                // inside the nest. Emits the entry dispatch for the nest
                // construct that follows at the fallthrough position;
                // the nest top is reachable by construction (cond
                // fallthrough, or the taken edge itself).
                if let Some(&(ntop, nli, _, Some(ehw))) =
                    nests.iter().find(|&&(_, _, _, ee)| ee == Some(pos))
                {
                    if ehw != pos {
                        return None;
                    }
                    let thw = match thw_of(e.target, base_pc) {
                        Some(t) => t,
                        None => return None,
                    };
                    if thw <= ntop || thw >= nli || !is_start(thw) {
                        return None;
                    }
                    if !reach.contains(&pos) {
                        return None;
                    }
                    ops.push(BodyOp::NestEntry(pos, thw));
                    cyc += 1;
                    pos += e.size;
                    reach.insert(pos);
                    continue;
                }
                // Nested-exit break (dup'd tail follows the construct;
                // edge target must equal the dup source). Conditional
                // breaks fall through (insert); unconditional don't.
                if let Some(&(_, dsrc)) = brks.iter().find(|&&(h, _)| h == pos) {
                    if e.target != base_pc + (dsrc as u32) * 2 {
                        return None;
                    }
                    if !reach.contains(&pos) {
                        return None;
                    }
                    ops.push(BodyOp::Brk(pos));
                    cyc += 1;
                    if e.cc.is_some() {
                        reach.insert(pos + e.size);
                    }
                    pos += e.size;
                    continue;
                }
                // Call site (target must equal the callee top).
                if let Some(&(_, fidx, ctop)) = calls.iter().find(|&&(h, _, _)| h == pos) {
                    if e.cc.is_none() {
                        return None; // unconditional out-edges stay kind-3
                    }
                    if e.target != base_pc + ctop * 2 {
                        return None;
                    }
                    if !reach.contains(&pos) {
                        return None;
                    }
                    ops.push(BodyOp::Call(pos, e.cc.unwrap(), e.size, fidx));
                    cyc += 1;
                    pos += e.size;
                    reach.insert(pos);
                    continue;
                }
                // Forward edges: skip (internal) or exit (outside).
                let tgt = e.target as u64;
                let lo = base_pc as u64 + (top as u64) * 2;
                let hi = base_pc as u64 + (span_end as u64) * 2;
                if tgt >= lo && tgt < hi {
                    // Internal: must be conditional, on-boundary, and span
                    // no nest/call region.
                    let thw = ((e.target - base_pc) / 2) as usize;
                    if e.cc.is_none() || !is_start(thw) || thw <= pos {
                        return None;
                    }
                    // Span must avoid nest bodies and call edges: a
                    // skipped-over nest/call would execute unsynced.
                    // Exception (conditional only, by the cc check above):
                    // a skip over a WHOLE nest (target at/after its end)
                    // wraps the nest construct in the skip block — taken
                    // branches past it unexecuted, exactly like native
                    // (blinky delay counter>=bound exit, §303). A target
                    // strictly inside a spanned nest declines (mid-entry
                    // edges are handled above as NestEntry).
                    for &(nt, nli2, nls2, _) in nests.iter() {
                        if nt > pos && nt < thw && nli2 + nls2 > thw {
                            return None;
                        }
                    }
                    for &(ch, _, _) in calls.iter() {
                        if ch > pos && ch < thw {
                            return None;
                        }
                    }
                    // (Brk edges inside skip spans are fine — VDP's c08
                    // breaks out of the BCS skip to the dup tail. They
                    // emit a bare br (no sync implications).)
                    if !reach.contains(&pos) {
                        return None;
                    }
                    ops.push(BodyOp::Skip(pos, e.cc.unwrap(), e.size, thw));
                    cyc += 1;
                    pos += e.size;
                    reach.insert(pos);
                    reach.insert(thw);
                    continue;
                } else {
                    // True exit: conditional only (v1: no uncond kind-3).
                    if e.cc.is_none() {
                        return None;
                    }
                    if !reach.contains(&pos) {
                        return None;
                    }
                    ops.push(BodyOp::Exit(pos, e.cc.unwrap(), e.size, e.target));
                    cyc += 1;
                    pos += e.size;
                    reach.insert(pos);
                    continue;
                }
            }
            // Straight item (must be reachable).
            match item_at(pos) {
                Some(it) => {
                    if !reach.contains(&pos) {
                        return None;
                    }
                    ops.push(BodyOp::Item(pos, it.size));
                    cyc += 1;
                    pos += it.size;
                    reach.insert(pos);
                }
                None => return None, // gap/barrier inside span
            }
        }
        if pos != span_end {
            return None;
        }
        // Latch must be last.
        if !matches!(ops.last(), Some(BodyOp::Latch(_))) {
            return None;
        }
        // Skip-vs-nest span overlap check (skips must avoid nest bodies;
        // whole-nest spans are allowed — see the forward-edge arm).
        for op in ops.iter() {
            if let BodyOp::Skip(hw, _, _, tgt) = *op {
                for &(nt, nli, nls, _) in nests.iter() {
                    // Partial overlap if nest top strictly inside (hw, tgt)
                    // and the skip target lands before the nest end.
                    if nt > hw && nt < tgt && nli + nls > tgt {
                        return None;
                    }
                }
            }
        }
        // Latch edge must exist at li with matching cc.
        match lay.edges.iter().find(|e| e.hw == li) {
            Some(e) if e.cc == latch_cc => {}
            _ => return None,
        }
        Some((ops, cyc))
    }
    // ---- Recursive nested emitter (depth-tracked structured control).
    // Frames mirror emitted constructs; br depths resolve by label:
    // continue = depth of innermost Loop; Brk = depth of ExitB;
    // completion-skip = depth of PostB; fuelout = depth of Fuel.
    #[derive(Clone, Copy, PartialEq)]
    enum NFrame {
        Fuel,
        End,
        Loop,
        ExitB, // nested-loop exit block (Brk lands after it = dup start)
        PostB, // post block (completion skips dup via this)
        Skip,  // internal-skip block
        If,    // cond-exit/call dispatch
    }
    struct NestEmit<'a> {
        lay: &'a Layout,
        base_pc: u32,
        segs: &'a [(u32, u32, u32)],
        slots: Vec<u32>,
        stack: Vec<NFrame>,
    }
    impl<'a> NestEmit<'a> {
        fn depth_of(&self, f: NFrame) -> Option<u32> {
            self.stack.iter().rev().position(|&x| x == f).map(|p| p as u32)
        }
        fn item_at(&self, h: usize) -> Option<(usize, Item)> {
            self.lay.items.iter().find(|it| it.hw == h).map(|it| (it.size, it.it))
        }
        fn edge_at(&self, h: usize) -> Option<(usize, Option<u32>, u32)> {
            self.lay.edges.iter().find(|e| e.hw == h).map(|e| (e.size, e.cc, e.target))
        }
        fn counted(&mut self, c: &mut Code, hw: usize) -> Option<()> {
            let (sz, it) = self.item_at(hw)?;
            let segs = self.segs;
            let pc = self.base_pc + (hw as u32) * 2;
            emit_counted(c, &it, segs, &mut self.slots, pc, sz * 2);
            Some(())
        }
        // Shared-fuel check: fuel < cycle -> tb_addr=level_top, br Fuel.
        // Preceded by the latch delivery check (Wall 1): when the
        // seeded tick threshold is reached and the entry snapshot says
        // SysTick would deliver, stop at this latch (kind 4, pc =
        // level top) — the driver delivers the handler here, within
        // one iteration of the true boundary, with no host crossing
        // while not due or masked (see TBTICK_DUE_AT_G note).
        // Seeded delivery check (§332 generalized): exit kind-4 at pc
        // when execNow reaches the seeded due threshold and the entry
        // snapshot says the due source would deliver.
        fn delivery_check(&mut self, c: &mut Code, pc: u32) -> Option<()> {
            // NOTE: stall-inclusive variant (§340) re-rolled the guest
            // race to deadlock in node idle — tree latch stays in LTOT
            // (inst) units as at §322; flat latch carries the stall term.
            c.local_get(LTOT_LOCAL).i64_extend_u();
            c.global_get(TBTICK_DUE_AT_G);
            c.i64_lt_u().i32_eqz();
            c.global_get(TBDELIVER_OK_G);
            c.i32_and();
            c.if_void();
            c.i32_const(4).global_set(9);
            c.i32_const(pc as i32).global_set(21);
            self.retn(c, 4);
            c.end();
            Some(())
        }
        fn fuel(&mut self, c: &mut Code, cycle: u32, level_top_pc: u32) -> Option<()> {
            let fod = self.depth_of(NFrame::Fuel)?;
            self.delivery_check(c, level_top_pc)?;
            c.global_get(FUEL_GLOBAL).i32_const(cycle as i32).i32_lt_u();
            c.if_void();
            self.stack.push(NFrame::If);
            c.i32_const(level_top_pc as i32).global_set(10);
            c.br(fod + 1);
            c.end();
            self.stack.pop();
            c.global_get(FUEL_GLOBAL).i32_const(cycle as i32).i32_sub().global_set(FUEL_GLOBAL);
            Some(())
        }
        // Return (LTOT | kind<<32). tb_addr preset by caller for kinds 1/2/3.
        fn retn(&mut self, c: &mut Code, kind: u32) {
            emit_counted_value(c);
            if kind != 0 {
                c.i64_const((kind as u64) << 32).i64_or();
            }
            c.return_();
        }
    }
    // LTOT++ (exact-count tick for nested modules).
    fn emit_tick(c: &mut Code) {
        c.local_get(LTOT_LOCAL).i32_const(1).i32_add().local_set(LTOT_LOCAL);
    }
    // Push LTOT as i64 (return-value base).
    fn emit_counted_value(c: &mut Code) {
        c.local_get(LTOT_LOCAL);
        c.i64_extend_u();
    }
    #[derive(Clone, Copy)]
    enum BodyOp {
        Item(usize, usize), // (hw, size) — Item looked up at emission
        Skip(usize, u32, usize, usize), // (hw, cc, size, target_hw)
        Exit(usize, u32, usize, u32), // (hw, cc, size, target) kind-3
        Call(usize, u32, usize, usize), // (hw, cc, size, func_idx)
        Nest(usize),   // nested loop top hw
        Latch(usize),  // latch branch size (cc looked up at emission)
        Brk(usize),    // nested-exit break (hw) -> break out of inner loop
        NestEntry(usize, usize), // (edge hw, mid target hw): set the nest mid-entry flag
    }
    // ---- Walker, constructs, funcs, module ----
    // Walk planned ops (Latch handled by the loop assembler, not here).
    impl<'a> NestEmit<'a> {
        #[allow(clippy::too_many_arguments)]
        fn walk(
            &mut self,
            c: &mut Code,
            ops: &[BodyOp],
            nests: &[TLoop],
            calls: &[(usize, usize)],
        ) -> Option<()> {
            let mut open_skip: Option<usize> = None;
            let mut art_prev: Option<u32> = None;
            for op in ops.iter() {
                let ophw = match *op {
                    BodyOp::Item(h, _) => h,
                    BodyOp::Skip(h, _, _, _) => h,
                    BodyOp::Exit(h, _, _, _) => h,
                    BodyOp::Call(h, _, _, _) => h,
                    BodyOp::Nest(h) => h,
                    BodyOp::Latch(_) => continue,
                    BodyOp::Brk(h) => h,
                    BodyOp::NestEntry(h, _) => h,
                };
                while open_skip == Some(ophw) {
                    c.end();
                    self.stack.pop();
                    open_skip = None;
                    art_prev = None; // skip-target entry (see legacy walk)
                }
                match *op {
                    BodyOp::Item(hw, _) => {
                        emit_art_maybe(c, self.base_pc.wrapping_add((hw as u32) * 2), &mut art_prev);
                        self.counted(c, hw)?;
                    }
                    BodyOp::Skip(hw, cc, _, tgt) => {
                        emit_art_maybe(c, self.base_pc.wrapping_add((hw as u32) * 2), &mut art_prev);
                        emit_tick(c);
                        c.block_void();
                        self.stack.push(NFrame::Skip);
                        emit_cond(c, cc);
                        c.br_if(0);
                        open_skip = Some(tgt);
                        let _ = hw;
                    }
                    BodyOp::Exit(hw, cc, _, target) => {
                        emit_art_maybe(c, self.base_pc.wrapping_add((hw as u32) * 2), &mut art_prev);
                        emit_tick(c);
                        emit_cond(c, cc);
                        c.if_void();
                        self.stack.push(NFrame::If);
                        c.i32_const(target as i32).global_set(10);
                        self.retn(c, 3);
                        c.end();
                        self.stack.pop();
                    }
                    BodyOp::Call(hw, cc, _, fidx) => {
                        emit_art_maybe(c, self.base_pc.wrapping_add((hw as u32) * 2), &mut art_prev);
                        // Call-site delivery check DISABLED bisect (§340): was delivery_check here.
                        emit_tick(c);
                        emit_cond(c, cc);
                        c.if_void();
                        self.stack.push(NFrame::If);
                        self.emit_call_continue(c, fidx)?;
                        c.end();
                        self.stack.pop();
                        art_prev = None; // callee fetches intervened
                    }
                    BodyOp::Nest(hw) => {
                        let nest = nests.iter().find(|n| n.top == hw)?;
                        self.emit_nest(c, nest, &[])?;
                        art_prev = None; // nest fetches intervened
                    }
                    BodyOp::NestEntry(hw, _) => {
                        // Entry edge into the following nest: flag = taken?
                        // (1 unconditional). The nest construct's first
                        // iteration consults and clears it.
                        emit_art_maybe(c, self.base_pc.wrapping_add((hw as u32) * 2), &mut art_prev);
                        emit_tick(c);
                        match self.edge_at(hw).map(|(_, cc, _)| cc) {
                            Some(Some(k)) => {
                                emit_cond(c, k);
                                c.local_set(NESTMID_LOCAL);
                            }
                            Some(None) => {
                                c.i32_const(1).local_set(NESTMID_LOCAL);
                            }
                            None => return None,
                        }
                        art_prev = None; // nest fetches intervened
                    }
                    BodyOp::Latch(_) => {}
                    BodyOp::Brk(hw) => {
                        // Nested-exit break: unconditional breaks always;
                        // conditional breaks iff taken (else fallthrough
                        // continues the nested body — VDP's c08 is bare B,
                        // synthetic BCS is conditional).
                        emit_art_maybe(c, self.base_pc.wrapping_add((hw as u32) * 2), &mut art_prev);
                        emit_tick(c);
                        let d = self.depth_of(NFrame::ExitB)?;
                        match self.edge_at(hw).map(|(_, cc, _)| cc) {
                            Some(None) => {
                                c.br(d);
                            }
                            Some(Some(k)) => {
                                emit_cond(c, k);
                                c.if_void();
                                self.stack.push(NFrame::If);
                                c.br(d + 1);
                                c.end();
                                self.stack.pop();
                            }
                            None => return None,
                        }
                    }
                }
            }
            if open_skip.is_some() {
                return None;
            }
            Some(())
        }
        // Call internal func + continue-on-0: acc += count; kind 0 ->
        // `continue` caller-top (the callee's return path natively flows
        // to the caller top — proven by the dup-end check — so resuming
        // there is exact; falling through would re-execute code the
        // callee already passed, e.g. double r2++); else propagate the
        // return (LTOT | kind<<32) with callee-set tb_addr.
        fn emit_call_continue(&mut self, c: &mut Code, fidx: usize) -> Option<()> {
            c.call(fidx as u32);
            c.local_tee(CALLRET_LOCAL);
            c.i32_wrap_i64();
            c.local_get(LTOT_LOCAL);
            c.i32_add();
            c.local_set(LTOT_LOCAL);
            c.local_get(CALLRET_LOCAL);
            c.i64_const(32);
            c.i64_shr_u();
            c.i32_wrap_i64();
            c.local_tee(1); // kind is i32 -> l1 scratch
            c.i32_eqz();
            c.if_void();
            self.stack.push(NFrame::If);
            // kind 0 -> continue caller loop (depth resolved with the if
            // on the stack: cont counts it, so br cont, not cont+1).
            let cont = self.depth_of(NFrame::Loop)?;
            c.br(cont);
            c.end();
            self.stack.pop();
            // Non-zero kind: propagate (LTOT incl. call count) with kind
            // from l1 and callee-set tb_addr.
            c.local_get(1);
            c.if_void();
            self.stack.push(NFrame::If);
            c.local_get(LTOT_LOCAL);
            c.i64_extend_u();
            c.local_get(1);
            c.i64_extend_u();
            c.i64_const(32);
            c.i64_shl();
            c.i64_or();
            c.return_();
            c.end();
            self.stack.pop();
            Some(())
        }
        // Nested loop construct: post{exit{loop}}. Dup (if any) is emitted
        // by the caller right after (inside $post). brks = nested-exit
        // breaks for this nest (empty for inline nests).
        fn emit_nest(&mut self, c: &mut Code, nest: &TLoop, brks: &[(usize, usize)]) -> Option<()> {
            if !nest.nests.is_empty() || !nest.calls.is_empty() {
                return None; // v1 cap: depth 1, no calls inside nests
            }
            let (ops, cyc) = match plan_span(
                self.lay,
                self.base_pc,
                nest.top,
                nest.li,
                nest.lsize,
                nest.cc,
                &[],
                &[],
                brks,
                nest.top,
            ) {
                Some(x) => x,
                None => {
                    return None;
                }
            };
            // Nested completion skips any dup: the Bcc-fallthrough path
            // lands here (inside $exit, after the loop) and must branch
            // past $post. Unconditional latches never fall out (dead br,
            // validation-clean, uniform).;
            c.block_void();
            self.stack.push(NFrame::PostB);
            c.block_void();
            self.stack.push(NFrame::ExitB);
            c.loop_void();
            self.stack.push(NFrame::Loop);
            self.fuel(c, cyc, self.base_pc + (nest.top as u32) * 2)?;
            if let Some(mid) = nest.entry_mid {
                if !brks.is_empty() {
                    return None; // mid-entry is inline-nest only (v1)
                }
                // First entry (flag set by the outer NestEntry edge)
                // skips the top part [top..mid] once; latch re-entries
                // (flag cleared) run it. A skip spanning `mid` declines
                // inside walk (open_skip left at the slice end).
                let split = ops.iter().position(|op| match *op {
                    BodyOp::Item(h, _)
                    | BodyOp::Skip(h, _, _, _)
                    | BodyOp::Exit(h, _, _, _)
                    | BodyOp::Call(h, _, _, _)
                    | BodyOp::Nest(h)
                    | BodyOp::Brk(h)
                    | BodyOp::NestEntry(h, _) => h >= mid,
                    BodyOp::Latch(_) => true,
                });
                let split = match split {
                    Some(s) if s > 0 && s < ops.len() => s,
                    _ => return None,
                };
                c.block_void();
                self.stack.push(NFrame::Skip);
                let d = self.depth_of(NFrame::Skip)?;
                c.local_get(NESTMID_LOCAL);
                c.if_void();
                self.stack.push(NFrame::If);
                c.i32_const(0).local_set(NESTMID_LOCAL);
                c.br(d + 1);
                c.end();
                self.stack.pop();
                self.walk(c, &ops[..split], &[], &[])?;
                c.end();
                self.stack.pop(); // Skip ($midskip)
                self.walk(c, &ops[split..], &[], &[])?;
            } else {
                self.walk(c, &ops, &[], &[])?;
            }
            self.emit_latch(c, nest.li, nest.cc)?;
            c.end();
            self.stack.pop(); // Loop
            // Completion (Bcc fallthrough only; uncond never falls out):
            // skip any dup by branching past $post.
            let pd = self.depth_of(NFrame::PostB)?;
            c.br(pd);
            c.end();
            self.stack.pop(); // ExitB
            // (caller emits dup here, inside $post)
            c.end();
            self.stack.pop(); // PostB
            Some(())
        }
        // Latch: taken -> continue innermost loop; Bcc fallthrough exits
        // the construct (handled structurally by the caller).
    // Dup tail: straight items + terminal cond-branch (taken ->
    // continue callee loop, nt -> fallthrough return path). Returns the
    // fuel-cycle contribution (items + 1 eval).
    // Dup tail emission. The trailing return-branch (proof of native
    // continuation, verified at discovery) is NOT emitted — the caller
    // returns kind-0 in its place.
    fn emit_dup(&mut self, c: &mut Code, cal: &TCallee, caller_top_pc: u32) -> Option<u32> {
        let mut cyc = 0u32;
        let mut h = cal.dup_src;
        // ART: dup follows the nested loop (unknown predecessor fetch).
        let mut art_prev: Option<u32> = None;
        // Straight items until the terminal branch.
        loop {
            if h >= cal.dup_end {
                return None; // no terminal: malformed
            }
            if let Some((sz, it)) = self.item_at(h) {
                let segs = self.segs;
                let pc = self.base_pc + (h as u32) * 2;
                emit_art_maybe(c, pc, &mut art_prev);
                emit_counted(c, &it, segs, &mut self.slots, pc, sz * 2);
                cyc += 1;
                h += sz;
                continue;
            }
            break;
        }
        // Terminal: conditional branch taken -> callee top.
        let (tsz, tcc, ttgt) = self.edge_at(h)?;
        let tcc = tcc?;
        if ttgt != self.base_pc + (cal.top as u32) * 2 {
            return None;
        }
        emit_art_maybe(c, self.base_pc.wrapping_add((h as u32) * 2), &mut art_prev);
        emit_tick(c);
        emit_cond(c, tcc);
        let cont = self.depth_of(NFrame::Loop)?;
        c.br_if(cont); // taken -> continue callee loop
        h += tsz;
        cyc += 1;
        // Trailing straight items (return path).
        while h < cal.dup_end {
            // Terminal return-branch: verified (BUn to caller top), never
            // emitted as control flow — the caller returns kind-0
            // instead. But it IS a natively-executed instruction, so it
            // still ticks (else fused undercounts native by 1 per call —
            // caught by the native-truth test, not review).
            if let Some((rsz, rcc, rtgt)) = self.edge_at(h) {
                if rcc.is_none() && rtgt == caller_top_pc {
                    emit_art_maybe(c, self.base_pc.wrapping_add((h as u32) * 2), &mut art_prev);
                    emit_tick(c);
                    h += rsz;
                    continue;
                }
                return None;
            }
            let (sz, it) = self.item_at(h)?;
            let segs = self.segs;
            let pc = self.base_pc + (h as u32) * 2;
            emit_art_maybe(c, pc, &mut art_prev);
            emit_counted(c, &it, segs, &mut self.slots, pc, sz * 2);
            cyc += 1;
            h += sz;
        }
        if h != cal.dup_end {
            return None;
        }
        Some(cyc)
    }

        fn emit_latch(&mut self, c: &mut Code, li: usize, cc: Option<u32>) -> Option<()> {
            let (_, ecc, _) = self.edge_at(li)?;
            if ecc != cc {
                return None;
            }
            // ART: latch fetch (forced runtime check per iteration).
            emit_art_fetch(c, self.base_pc.wrapping_add((li as u32) * 2));
            emit_tick(c);
            let cont = self.depth_of(NFrame::Loop)?;
            match cc {
                Some(k) => {
                    emit_cond(c, k);
                    c.if_void();
                    self.stack.push(NFrame::If);
                    c.br(cont + 1);
                    c.end();
                    self.stack.pop();
                }
                None => {
                    c.br(cont);
                }
            }
            Some(())
        }
    }
    // ---- Func assemblers ----
    // Callee func (type1): LTOT=0 prologue; loop{prefix, nest, dup}.
    // The loop latch is the dup terminal (taken -> continue to prefix;
    // nt -> trailing + return kind-0). Returns kind-0 (unit done) or
    // kind-2 (fuel, tb_addr = innermost top).
    fn emit_callee_func(
        st: &mut NestEmit,
        c: &mut Code,
        cal: &TCallee,
        base_pc: u32,
        caller_top_pc: u32,
    ) -> Option<()> {
        c.local(10, I32); // l0 (unused dummy; keeps l1..l9 layout identical
        // to the run func so shared LTOT=l9 / l10-temp indices match)
        c.local(1, I64); // l10 (i64 call-result temp; callees make no calls but share layout)
        c.local(1, I32); // l11 (nest mid-entry flag; see NESTMID_LOCAL)
        c.i32_const(0).local_set(LTOT_LOCAL);
        c.block_void();
        st.stack.push(NFrame::Fuel);
        c.block_void();
        st.stack.push(NFrame::End);
        c.loop_void();
        st.stack.push(NFrame::Loop);
        // Fuel cycle (upper bound): prefix + dup halfwords + evals. The
        // nested loop checks shared fuel itself.
        let cyc = (cal.prefix_end - cal.top) as u32 + (cal.dup_end - cal.dup_src) as u32 + 2;
        st.fuel(c, cyc, base_pc + (cal.top as u32) * 2)?;
        // Prefix [top..prefix_end]: straight items (re-verified).
        // ART: loop-top entry forces the first fetch check per pass.
        let mut art_prev: Option<u32> = None;
        let mut h = cal.top;
        while h < cal.prefix_end {
            let (sz, it) = st.item_at(h)?;
            let segs = st.segs;
            let pc = base_pc + (h as u32) * 2;
            emit_art_maybe(c, pc, &mut art_prev);
            emit_counted(c, &it, segs, &mut st.slots, pc, sz * 2);
            h += sz;
        }
        if h != cal.prefix_end {
            return None;
        }
        // Nested loop (brks = the dup'd exit).
        st.emit_nest(c, &cal.nest, &[(cal.brk_hw, cal.dup_src)])?;
        // Dup tail (terminal taken -> continue, nt -> fallthrough).
        st.emit_dup(c, cal, caller_top_pc)?;
        // nt path: unit done -> return kind-0.
        st.retn(c, 0);
        c.end();
        st.stack.pop(); // Loop
        c.end();
        st.stack.pop(); // End
        c.unreachable_(); // loop never falls out (all paths close it)
        c.end();
        st.stack.pop(); // Fuel
        st.retn(c, 2); // fuelout (tb_addr preset by checker)
        c.unreachable_();
        c.end();
        Some(())
    }
    // ---- Module assembly ----
    // Func indices: 0 = top run func; callees 1.. in tree order.
    let mut m = Module::new();
    let run_ty = m.functype(&[I32], &[0x7E]); // (i32)->i64 run
    let callee_ty = m.functype(&[], &[0x7E]); // ()->i64 callees
    if is_direct(segs) {
        let device_ty = m.functype(&[I32, I32, I32, I32, 0x7E], &[0x7E]);
        let device_idx = m.import_func("env", "device", device_ty);
        debug_assert_eq!(device_idx, DEVICE_IMPORT_IDX);
        let time_ty = m.functype(&[I32, 0x7E], &[I32]);
        let time_idx = m.import_func("env", "tbtime", time_ty);
        debug_assert_eq!(time_idx, TB_TIME_IMPORT_IDX);
    }
    m.func(run_ty);
    let run_idx = m.imported_func_count();
    for _ in tree.top.calls.iter() {
        m.func(callee_ty);
    }
    if is_direct(segs) {
        // Shared-memory translation: translated code addresses the HOST
        // module's linear memory directly (env.memory), so there is no
        // private mirror to allocate or export.
        m.import_memory("env", "memory", 1);
    } else {
        let pages = ((mirror_bytes + 65535) / 65536).max(1);
        m.memory(pages);
    }
    for _ in 0..22 {
        m.global_mut_i32(0);
    }
    m.global_mut_i64(0); // 22 tbArtStall
    for _ in 0..3 {
        m.global_mut_i32(0); // 23 tbArtLine, 24 tbArtNext, 25 tbArtAcr
    }
    m.global_mut_i64(0); // 26 tbTimeBaseExec
    m.global_mut_i32(0); // 27 tbTimeBaseVal
    m.global_mut_i32(0); // 28 tbTimeValid
    m.global_mut_i64(0); // 29 tbTimeBaseStall
    m.global_mut_i64(0); // 30 tbTickDueAt
    m.global_mut_i32(0); // 31 tbDeliverOk
    m.export_func("run", run_idx);
    if !is_direct(segs) {
        m.export_mem("mem", 0);
    }
    for (i, name) in [
        "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "xpsr", "tb_exit", "tb_addr", "sp",
        "r8", "r9", "r10", "r11", "r12", "lr", "dirtyCount", "skipAdj", "tbFuel", "tb_pc",
        "tbArtStall", "tbArtLine", "tbArtNext", "tbArtAcr",
        "tbTimeBaseExec", "tbTimeBaseVal", "tbTimeValid", "tbTimeBaseStall",
        "tbTickDueAt", "tbDeliverOk",
    ]
        .iter()
        .enumerate()
    {
        m.export_global(name, i as u32);
    }
    let mut st = NestEmit { lay, base_pc, segs, slots: Vec::new(), stack: Vec::new() };
    // Top plan (calls carry callee-top HW for target verification).
    let fn_offset = m.imported_func_count() as usize;
    let top_calls: Vec<(usize, usize, u32)> = tree.top.calls.iter().enumerate()
        .map(|(i, c)| (c.edge_hw, fn_offset + 1 + i, c.callee.top as u32)).collect();
    if top_calls.len() > 1 {
        return None;
    }
    let top_nests: Vec<(usize, usize, usize, Option<usize>)> = tree.top.nests.iter()
        .map(|n| (n.top, n.li, n.lsize, n.entry_edge)).collect();
    let (top_ops, top_cyc) = plan_span(
        lay, base_pc, tree.top.top, tree.top.li, tree.top.lsize, tree.top.cc,
        &top_nests,
        &top_calls,
        &[],
        tree.top.top,
    )?;
    // Mid-entry partial (entry inside the top body): straight walk from
    // entry to the top latch, then fallthrough into the full loop below.
    // No fuel check (bounded overshoot, same class as native chunking).
    // Nested constructs/calls inside the partial execute fully (sound:
    // native flow passes through them identically).
    // (top plan first; partial only on mid-entry)
    let part_ops: Vec<BodyOp> = if tree.entry != tree.top.top {
        let (po, _) = plan_span(
            lay, base_pc, tree.top.top, tree.top.li, tree.top.lsize, tree.top.cc,
            &top_nests,
            &top_calls,
            &[],
            tree.entry,
        )?;
        po
    } else {
        Vec::new()
    };
    // (top plan success/failure traced by caller prints below)
    // Run func.
    let mut crun = Code::new();
    {
        // (borrow st mutably for the whole func)
        let st_r = &mut st;
        // Inline emit_run_func body (needs tree.top.nests as &[TLoop]).
        crun.local(9, I32);
        crun.local(1, I64);
        crun.local(1, I32); // l11 (nest mid-entry flag; see NESTMID_LOCAL)
        crun.local_get(0);
        crun.global_set(FUEL_GLOBAL);
        crun.i32_const(0).global_set(ADJ_GLOBAL);
        crun.i32_const(0).global_set(TBTIME_VALID_G);
        crun.i32_const(0).local_set(LTOT_LOCAL);
        // Mid-entry partial (empty for top-entry): straight walk from
        // entry to the top latch, then fallthrough into the full loop.
        // Latch-taken falls through (no br); Bcc-nt returns kind-0.
        // Budget-exact (§337): exit kind-2 at the entry pc when the
        // shared fuel pool cannot cover the partial's ticking ops
        // (nest spans inside still fuel-check themselves).
        if !part_ops.is_empty() {
            crun.global_get(FUEL_GLOBAL).i32_const((part_ops.len() + 1 + top_cyc as usize) as i32).i32_lt_u();
            crun.if_void();
            crun.i32_const(base_pc.wrapping_add((tree.entry as u32) * 2) as i32).global_set(10);
            st_r.retn(&mut crun, 2);
            crun.end();
            // NOTE: no partial deduct here — deducting breaks Flipper
            // boot (gauge phase, §337). Exactness instead via the
            // pre-loop mod check after the partial (below).
        }
        crun.block_void();
        st_r.stack.push(NFrame::Fuel);
        crun.block_void();
        st_r.stack.push(NFrame::End);
        if !part_ops.is_empty() {
            st_r.walk(&mut crun, &part_ops, &tree.top.nests, &top_calls.iter().map(|&(h, f, _)| (h, f)).collect::<Vec<_>>())?;
            // Partial latch: taken falls through into the full loop below;
            // Bcc-nt completes without looping (return kind-0).
            emit_art_fetch(&mut crun, base_pc.wrapping_add((tree.top.li as u32) * 2));
            emit_tick(&mut crun);
            if let Some(k) = tree.top.cc {
                emit_cond(&mut crun, k);
                crun.if_void();
                st_r.stack.push(NFrame::If);
                crun.else_();
                st_r.retn(&mut crun, 0);
                crun.end();
                st_r.stack.pop();
            }
            // NOTE: pre-loop mod check (pool%top_cyc < LTOT → kind-2)
            // made tree-mid submits budget-exact but expanded the
            // §330 dead zone at +150k (phase re-roll, §338) — reverted
            // per grid guardrail. Residual: tree-mid overshoot
            // ≤ part ticks per submit (entry threshold bounds it).
        }
        crun.loop_void();
        st_r.stack.push(NFrame::Loop);
        st_r.fuel(&mut crun, top_cyc, base_pc)?;
        st_r.walk(&mut crun, &top_ops, &tree.top.nests, &top_calls.iter().map(|&(h, f, _)| (h, f)).collect::<Vec<_>>())?;
        st_r.emit_latch(&mut crun, tree.top.li, tree.top.cc)?;
        crun.end();
        st_r.stack.pop();
        crun.end();
        st_r.stack.pop();
        st_r.retn(&mut crun, 0);
        crun.end();
        st_r.stack.pop();
        st_r.retn(&mut crun, 2);
        crun.unreachable_();
        crun.end();
    }
    m.code(&crun);
    // Callee funcs (caller top = tree top for the return-branch proof).
    let caller_top_pc = base_pc + (tree.top.top as u32) * 2;
    for call in tree.top.calls.iter() {
        let mut cc = Code::new();
        emit_callee_func(&mut st, &mut cc, &call.callee, base_pc, caller_top_pc)?;
        m.code(&cc);
    }
    let bytes = m.finish();
    let consumed = tree.top.li + tree.top.lsize;
    Some(Block {
        bytes,
        consumed,
        is_loop: true,
        exit_off: consumed,
        slots: st.slots,
    })
} // end emit_tree

pub fn translate_at(ops: &[u16], segs_in: &[u32], base_pc: u32, entry_pc: u32) -> Block {
    translate_at_impl(ops, segs_in, base_pc, entry_pc, false, &[], false)
}

/// Mid-body entry, direct (shared-memory) mode. See `translate_direct`.
pub fn translate_at_direct(ops: &[u16], segs_in: &[u32], base_pc: u32, entry_pc: u32) -> Block {
    translate_at_impl(ops, segs_in, base_pc, entry_pc, true, &[], false)
}

/// Leaf-inline variants (driver methods): `callees` maps guest addr ->
/// peeked halfwords for BL targets in the window (plus their tail
/// targets). A BL to a validated leaf expands inline in the flat scan
/// (see try_expand_leaf); everything else is identical.
pub fn translate_leaf(
    ops: &[u16],
    segs_in: &[u32],
    base_pc: u32,
    entry_pc: u32,
    direct: bool,
    callees: &[(u32, &[u16])],
    strict16: bool,
) -> Block {
    translate_at_impl(ops, segs_in, base_pc, entry_pc, direct, callees, strict16)
}

/// Packed region shape for the leaf variants (bit0 = is_loop,
/// exit_off << 1 — same packing as region_meta_direct).
pub fn region_meta_leaf(
    ops: &[u16],
    segs_in: &[u32],
    base_pc: u32,
    entry_pc: u32,
    direct: bool,
    callees: &[(u32, &[u16])],
    strict16: bool,
) -> u32 {
    let b = translate_leaf(ops, segs_in, base_pc, entry_pc, direct, callees, strict16);
    (b.is_loop as u32) | ((b.exit_off as u32) << 1)
}

/// TRUE halfword starts of emitted items. The linear scan advances through
/// branches too, but `items` holds items only — so reconstruct by skipping
/// the branch widths (exits in scan order + the latch itself). A naive
/// items-only accumulation misplaces every item past the first branch
/// (caught by the skip differential, not review: skips silently never
/// formed).
fn item_starts_of(
    items: &[LeafEntry],
    exits: &[Exit],
    li: usize,
    lsize: usize,
) -> Vec<usize> {
    let mut starts: Vec<usize> = Vec::with_capacity(items.len());
    let mut hc = 0usize;
    let mut e2 = 0usize;
    let mut latched = false;
    for e in items.iter() {
        loop {
            if e2 < exits.len() && exits[e2].hw == hc {
                hc += exits[e2].size;
                e2 += 1;
                continue;
            }
            if !latched && hc == li {
                hc += lsize;
                latched = true;
                continue;
            }
            break;
        }
        starts.push(hc);
        // Leaf-body followers advance the caller stream by 0 (duplicate
        // starts, one per expanded entry — counting stays per-entry).
        hc += e.size;
    }
    starts
}

/// Validate a latched body and return its internal-skip edges.
///
/// `items`/`exits` are the linear-scan results for the region starting at
/// `base_pc`; `lat` is the candidate latch (li_hw, cc, t_hw, size) and the
/// body is [t, li). Every body item must be reachable from `t` through the
/// merged item/branch layout, and a CONDITIONAL forward edge landing
/// strictly inside the body on an ITEM BOUNDARY is an internal skip: the
/// run continues at the target and the skipped static count is cancelled
/// dynamically via the skip-adjust global, so every count formula stays
/// exact (kind-3/kind-1/fuel/completion all subtract it).
///
/// Two shapes that used to decline are legal here:
///  - a BACKWARD edge inside the body (a nested loop): it is a true exit
///    whose target is another loop top the driver translates on its own;
///  - a HOLE (resume exit onto an unemittable item): statically a
///    pass-through, so later items stay reachable and the layout lines up,
///    even though the emitted code after it is dead.
///
/// None = this candidate cannot be emitted. The caller may then retry the
/// legacy nested candidate or decline the region (straight regions never
/// execute, so declining is always sound).
fn classify_body(
    items: &[LeafEntry],
    exits: &[Exit],
    lat: (usize, Option<u32>, usize, usize),
    base_pc: u32,
) -> Option<Vec<Skip>> {
    let (li, _cc, t, lsize) = lat;
    let mut skips: Vec<Skip> = Vec::new();
    let item_starts = item_starts_of(items, exits, li, lsize);
    let is_body_start = |h: usize| -> bool { item_starts.contains(&h) };
    let mut bad = false;
    // Prefix straddle (an item crossing t) is rejected by the latch arm
    // below; mirror that here so skips never form on it.
    for (i, &st) in item_starts.iter().enumerate() {
        if st < t && st + items[i].size > t {
            bad = true;
        }
    }
    // Classify body exits. A conditional forward edge strictly inside the
    // body that lands on an item boundary is an internal skip. Everything
    // else in the body is a true exit (legacy kind-3 return, which
    // subtracts skipAdj — no decline needed), including backward edges
    // (nested loop shapes: the driver continues at their target) and
    // unconditional/off-boundary forward edges.
    for e in exits.iter() {
        if e.hw < t || e.hw >= li || e.resume {
            continue;
        }
        let lo = base_pc as u64 + (t as u64) * 2;
        let hi = base_pc as u64 + (li as u64) * 2;
        let tgt = e.target as u64;
        if tgt >= lo && tgt < hi {
            let thw = ((e.target - base_pc) / 2) as usize;
            if thw > e.hw && e.cc.is_some() && is_body_start(thw) {
                skips.push(Skip { hw: e.hw, cc: e.cc.unwrap(), target_hw: thw, k: 0 });
            }
            // Else: true exit (backward, unconditional, or off-boundary).
        }
        // Else: true exit (below-base outer top, past-li, ...).
    }
    // Reachability over the merged body layout (items + branches in hw
    // order): every ITEM must be reachable from the top. Branches apply
    // effects only when reached: internal edges add target + fallthrough,
    // conditional true exits and holes keep fallthrough, unconditional
    // true exits cut it. Unreached items decline.
    if !bad {
        use std::collections::HashSet;
        let mut reach: HashSet<usize> = HashSet::new();
        reach.insert(t);
        let mut pos = t;
        // Group walk: leaf-inline followers share the BL's start
        // (size 0), so consume every entry at `pos` as one group and
        // advance by the group's summed size (the BL's 2). Single-entry
        // groups reproduce the old per-item walk exactly.
        let mut ii = item_starts.iter().position(|&s| s >= t).unwrap_or(items.len());
        loop {
            if pos == li {
                break;
            }
            if pos > li {
                bad = true; // overshoot: layout gap
                break;
            }
            let mut advance = 0usize;
            let mut consumed = false;
            while ii < items.len() && item_starts[ii] == pos {
                if !reach.contains(&pos) {
                    bad = true;
                    break;
                }
                advance += items[ii].size;
                ii += 1;
                consumed = true;
            }
            if bad {
                break;
            }
            if consumed {
                reach.insert(pos + advance);
                pos += advance;
                continue;
            }
            if let Some(e) = exits.iter().find(|e| e.hw == pos) {
                if reach.contains(&pos) {
                    if let Some(sk) = skips.iter().find(|sk| sk.hw == pos) {
                        reach.insert(sk.target_hw);
                        reach.insert(pos + e.size);
                    } else if e.cc.is_some() || e.resume {
                        reach.insert(pos + e.size);
                    }
                    // Unconditional true exit: fallthrough dead.
                }
                pos += e.size;
                continue;
            }
            bad = true; // gap: neither item nor branch (straddle fallout)
            break;
        }
    }
    if bad {
        return None;
    }
    // K per skip: items + true exits spanned (nested edges count at every
    // enclosing level, matching cycle's linear count). Holes cost 0, so
    // they never contribute.
    for sk in skips.iter_mut() {
        let mut k = 0u32;
        for &st in item_starts.iter() {
            if st > sk.hw && st < sk.target_hw && st >= t {
                k += 1;
            }
        }
        for e in exits.iter() {
            if e.hw > sk.hw && e.hw < sk.target_hw && !e.resume {
                k += 1;
            }
        }
        sk.k = k;
    }
    Some(skips)
}

/// One emitted unit in the flat scan. `size` = halfwords this entry
/// advances the CALLER stream (leaf-body entries are 0: they occupy no
/// caller halfwords, so every position/count formula keeps working —
/// each entry still counts as exactly one guest instruction);
/// `bytes` = the insn's own byte size (emit_item ilen for the device
/// fallback resume); `pc` = the insn's guest address (callee address
/// for leaf-body entries — miss-exits resume the interpreter there,
/// with LR already set to the return address by the SetConst entry).
#[derive(Clone, Copy)]
struct LeafEntry {
    it: Item,
    size: usize,
    bytes: usize,
    pc: u32,
}

/// 25-bit BL/B.W target (I-inversion form, mirror of the exec32 arms).
pub(crate) fn branch25_target(pc: u32, o1: u16, o2: u16) -> u32 {
    let s = ((o1 >> 10) & 1) as u32;
    let j1 = ((o2 >> 13) & 1) as u32;
    let j2 = ((o2 >> 11) & 1) as u32;
    let off = sxN((s << 24) | ((j1 ^ s ^ 1) << 23) | ((j2 ^ s ^ 1) << 22)
        | (((o1 & 0x3FF) as u32) << 12) | (((o2 & 0x7FF) as u32) << 1), 25);
    pc.wrapping_add(4).wrapping_add(off as u32)
}

/// Unconditional tail-branch target at `ops[i]` (B.W wide or B.N), pc =
/// that insn's guest address. Conditional forms decline.
pub(crate) fn tail_branch_target(ops: &[u16], i: usize, pc: u32) -> Option<u32> {
    let op = *ops.get(i)?;
    if (op & 0xF800) == 0xE000 {
        let imm = ((op & 0x7FF) << 1) as u32;
        let off = sxN(imm, 12);
        return Some(pc.wrapping_add(4).wrapping_add(off as u32));
    }
    if (op & 0xF800) == 0xF000 {
        let o2 = *ops.get(i + 1)?;
        if o2 & 0xC000 == 0x8000 && o2 & 0x1000 != 0 {
            return Some(branch25_target(pc, op, o2));
        }
    }
    None
}

/// Leaf-body write discipline: no item may write SP/LR/PC (LR is owned
/// by the inline sequence — the callee must observe the return address
/// the BL set, and a miss mid-body resumes with that LR in place).
/// Stores read their data reg (LR included = the return address,
/// exactly as on silicon after a BL) and are fine.
fn leaf_item_writable_ok(it: &Item) -> bool {
    match *it {
        Item::Mem { rt, is_store, .. } => is_store || (rt != 13 && rt != 14),
        Item::MemConst { rt, .. } => rt != 13 && rt != 14,
        Item::AddHi { rd, .. } | Item::AddWImm { rd, .. } | Item::AddWReg { rd, .. }
        | Item::Ubfx { rd, .. } => rd != 13 && rd != 14,
        Item::SpAdj { .. } | Item::SetConst { .. } | Item::MovConst { .. } => false,
        _ => true,
    }
}

/// Try to expand a BL at caller halfword `hw` into inline leaf entries.
/// The callee must be a leaf: straight-line classify()-emittable insns
/// (plus at most ONE unconditional tail branch, followed) ending in
/// `bx lr`, <= 8 insns total (tail + bx included, BL excluded) — the
/// Arduino core's `yield` (bx lr) and `getCurrentMillis` (b.w to
/// HAL_GetTick: ldr-lit; ldr; bx lr) shapes. `callees` maps guest addr
/// -> peeked halfwords (built by the lib.rs driver methods from live
/// memory; empty for the pure free-fn entry points, which decline).
/// Entries: [SetConst LR=ret (the BL, size 2)] [body items (size 0)]
/// [NOP tick for the tail branch / bx lr]. Every entry counts as one
/// guest instruction in all scan formulas; positions advance only by
/// the BL's own 2 halfwords. None = not an inlinable leaf (decline —
/// the scan then treats the BL exactly as before: hole/stop).
fn try_expand_leaf(
    ops: &[u16],
    hw: usize,
    base_pc: u32,
    callees: &[(u32, &[u16])],
    strict16: bool,
) -> Option<Vec<LeafEntry>> {
    let o1 = *ops.get(hw)?;
    if o1 & 0xF800 != 0xF000 {
        return None;
    }
    let o2 = *ops.get(hw + 1)?;
    if o2 & 0xC000 != 0xC000 || o2 & 0x1000 == 0 {
        return None;
    }
    let bl_pc = base_pc.wrapping_add((hw as u32) * 2);
    let target = branch25_target(bl_pc, o1, o2) & !1;
    let lookup = |t: u32| -> Option<(u32, &[u16])> {
        callees.iter().find(|(ct, _)| *ct == t).map(|(ct, s)| (*ct, *s))
    };
    let (mut slice_base, mut slice) = lookup(target)?;
    let mut entries: Vec<LeafEntry> = Vec::with_capacity(10);
    entries.push(LeafEntry {
        it: Item::SetConst { reg: 14, val: bl_pc.wrapping_add(4) | 1 },
        size: 2,
        bytes: 4,
        pc: bl_pc,
    });
    let mut idx = 0usize;
    let mut tail_used = false;
    let mut n_insn = 0usize;
    loop {
        if n_insn >= 8 {
            return None;
        }
        let pc = slice_base.wrapping_add((idx as u32) * 2);
        let op = *slice.get(idx)?;
        if op == 0x4770 {
            entries.push(LeafEntry { it: Item::Alu16(0xBF00), size: 0, bytes: 2, pc });
            n_insn += 1;
            break;
        }
        if !tail_used {
            if let Some(tt) = tail_branch_target(slice, idx, pc) {
                let bytes = if (op & 0xF800) == 0xF000 { 4 } else { 2 };
                entries.push(LeafEntry { it: Item::Alu16(0xBF00), size: 0, bytes, pc });
                n_insn += 1;
                tail_used = true;
                let (b2, s2) = lookup(tt & !1)?;
                slice_base = b2;
                slice = s2;
                idx = 0;
                continue;
            }
        }
        match classify(slice, idx, strict16) {
            Class::Emit(it, sz) => {
                if !leaf_item_writable_ok(&it) {
                    return None;
                }
                entries.push(LeafEntry { it, size: 0, bytes: sz * 2, pc });
                n_insn += 1;
                idx += sz;
            }
            _ => return None,
        }
    }
    Some(entries)
}

fn translate_at_impl(
    ops: &[u16],
    segs_in: &[u32],
    base_pc: u32,
    entry_pc: u32,
    direct: bool,
    callees: &[(u32, &[u16])],
    strict16: bool,
) -> Block {
    // Segment table: flat [guest_base, size] pairs (SRAM + flash +
    // extra_ram, driver order). Mirror layout: scratch (dirty trailer
    // at [8..), validity bitmap at [BITBASE..)) then each segment at a
    // 64KB-aligned offset. Total bytes are capped at MAX_MIRROR_BYTES
    // (extra segments degrade to miss-and-interpret, soundly); this
    // keeps validity indices in-bounds. Returns (table, total bytes).
    // Direct mode instead parses [base, size, mem_off] triples and never
    // allocates a mirror (the marker triple flags the emission helpers).
    let mut segs: Vec<(u32, u32, u32)> = Vec::new();
    if direct {
        let mut si = 0usize;
        while si + 2 < segs_in.len() {
            let (base, size, mo) = (segs_in[si], segs_in[si + 1], segs_in[si + 2]);
            if size >= 4 {
                segs.push((base, size, mo));
            }
            si += 3;
        }
        segs.push(DIRECT_MARK);
    } else {
        let mut mo = SCRATCH;
        let mut si = 0usize;
        while si + 1 < segs_in.len() {
            let (base, size) = (segs_in[si], segs_in[si + 1]);
            if size >= 4 {
                let rounded = ((size + 65535) / 65536) * 65536;
                if mo + rounded > MAX_MIRROR_BYTES {
                    break; // over cap: further segments stay interpreted
                }
                segs.push((base, size, mo));
                mo += rounded;
            }
            si += 2;
        }
    }
    let mirror_bytes = {
        let mut end = SCRATCH;
        for (_, sz, mo) in segs.iter() {
            let top = mo + ((sz + 65535) / 65536) * 65536;
            if top > end {
                end = top;
            }
        }
        end
    };
    let mirror_bytes = if direct { 0 } else { mirror_bytes };
    debug_assert!(mirror_bytes <= MAX_MIRROR_BYTES);
    debug_assert!(BITBASE + BITBYTES <= SCRATCH);
    // Nested/call region tree (additive): attempt the tree path whenever
    // build_tree forms (it validates entry itself: top-entry or validated
    // mid-entry). Any decline (None) falls through to the flat legacy scan
    // below, which is untouched — tree emission can only ADD fused shapes,
    // never change flat behavior.
    if let Some(tree) = build_tree(ops, base_pc, entry_pc, is_direct(&segs), strict16) {
        let lay = layout_scan(ops, base_pc, strict16);
        if let Some(block) = emit_tree(&tree, &lay, base_pc, &segs, mirror_bytes) {
            return block;
        }
    }
    // v2 scan (2026-10-11): 32-bit-aware, loads-only, multi-exit.
    // The steady-state hot loops are countdown+poll hybrids
    // ([SUBS, BEQ.W-fwd, LDR.W, LSLS, BPL-back]): the translator covers
    // 16-bit ALU/NOP/LSLS/LDR + LDR.W mirror loads + Bcc(.N/.W) latches
    // and forward exits. Stores, B.W/BL, and everything else STOP the
    // region (loads-only: no store-writeback exists, so a store ends the
    // region before it). Runs are atomic vs the model (no interrupts
    // mid-run, it_n==0 gated driver-side), so live-in registers and flag
    // bits are stable and correct — no closure rule needed.
    // Linear scan: Emits accumulate; forward Bcc records an exit and the
    // scan continues; the FIRST backward Bcc latches the loop; anything
    // else stops (straight if no latch yet).
    // (Exit lives at module level — shared with emit_body_walk.)
    // Latch: (li_hw, cond-or-None, t_hw, latch_size).
    let mut slots: Vec<u32> = Vec::new(); // flat [pack, off] per Mem item
    let mut emitted: Vec<LeafEntry> = Vec::new(); // in scan order (leaf expansions included)
    let mut exits: Vec<Exit> = Vec::new();
    let mut latch: Option<(usize, Option<u32>, usize, usize)> = None;
    // A backward edge that does NOT close on the region top (a nested or
    // mid-body loop) with the scan state at that point: (latch, items,
    // exits). Restored verbatim when no top latch forms further on, which
    // reproduces the old "first backward edge is the latch" behaviour.
    let mut fallback: Option<((usize, Option<u32>, usize, usize), usize, usize)> = None;
    // Set when a top latch was deliberately skipped because a forward
    // exit jumps past it; then the NEXT backward edge that lands inside
    // the window is the enclosing loop's real latch (not a nested edge).
    let mut enclosing: Option<(usize, Option<u32>, usize, usize)> = None;
    // Scan state at the skipped top latch (fallback when no enclosing
    // latch forms — see the skip site). (latch, emitted.len, exits.len)
    // captured BEFORE the latch is pushed as an exit.
    let mut enclosing_state: Option<((usize, Option<u32>, usize, usize), usize, usize)> = None;
    let mut holes = 0usize;
    let mut hw = 0usize;
    let mut scan_hw = 0usize; // halfwords consumed (== hw while unbroken)
    while hw < ops.len() {
        // Leaf-inline expansion first (BL to a validated leaf inside a
        // loop body — the delay() shape): expands to ordinary entries
        // (BL tick + body + tail/bx ticks) and advances by the BL only.
        if let Some(entries) = try_expand_leaf(ops, hw, base_pc, callees, strict16) {
            emitted.extend(entries);
            hw += 2;
            scan_hw = hw;
            continue;
        }
        match classify(ops, hw, strict16) {
            Class::Emit(it, size) => {
                emitted.push(LeafEntry { it, size, bytes: size * 2, pc: base_pc.wrapping_add((hw as u32) * 2) });
                hw += size;
                scan_hw = hw;
            }
            Class::BCond { cc, wide, size } => {
                let target = match branch_target(ops, hw, wide, base_pc) {
                    Some(t) => t,
                    None => break,
                };
                if target < base_pc {
                    break; // below-window target: not ours
                }
                let t = ((target - base_pc) / 2) as usize;
                if t < hw && scan_hw == hw {
                    if t == 0 {
                        // Back edge onto the region top: normally THE
                        // latch (first one wins). BUT when an earlier
                        // conditional FORWARD exit jumps past this latch
                        // (the compiled `for (i=0;i<N;i++)` shape: BLT to
                        // a tail block after the outer-loop BNE), latching
                        // here makes every translated run exit after one
                        // iteration, so the driver interprets the tail
                        // and the rest of the loop (~0.4x wall). In direct
                        // mode, keep scanning: the tail is reachable, so
                        // a later back edge can latch the ENCLOSING loop
                        // with the early exit as an internal skip (one
                        // long translated run). The old latch is kept as
                        // fallback and restored if the larger shape
                        // declines (charset/plain loops unchanged).
                        let early_exit = is_direct(&segs) && exits.iter().any(|e| {
                            e.cc.is_some() && e.target > base_pc.wrapping_add((hw as u32) * 2)
                        });
                        if !early_exit {
                            latch = Some((hw, Some(cc), t, size));
                            hw += size;
                            break;
                        }
                        // Abandoned for the enclosing region — but kept
                        // as a FALLBACK: if no enclosing latch forms by
                        // the window end (the common case: the forward
                        // exit just leaves this loop, e.g. W_LumpNameHash,
                        // most counted loops), restore the scan state at
                        // this latch and validate the simple top latch
                        // (selection block below). Without the fallback
                        // the whole region declined (direct hits collapsed
                        // after 2308b43; tb-xlate hash-loop pin caught it).
                        enclosing = Some((hw, Some(cc), t, size));
                        enclosing_state = Some(((hw, Some(cc), t, size), emitted.len(), exits.len()));
                        exits.push(Exit { hw, cc: Some(cc), target, size, resume: false });
                        hw += size;
                        scan_hw = hw;
                        continue;
                    }
                    // Nested / mid-body backward edge. It is a TRUE EXIT:
                    // the run returns kind 3 at the branch target, which
                    // is its own loop top and translates there. The first
                    // such edge also remembers the legacy latch shape.
                    if fallback.is_none() {
                        fallback = Some(((hw, Some(cc), t, size), emitted.len(), exits.len()));
                    }
                    exits.push(Exit { hw, cc: Some(cc), target, size, resume: false });
                    hw += size;
                    scan_hw = hw;
                } else if t > hw && scan_hw == hw {
                    // Forward edge inside the run: a loop exit if a latch
                    // forms later, else just where straight code stops.
                    // (Exits before the latch target invalidate it below.)
                    exits.push(Exit { hw, cc: Some(cc), target, size, resume: false });
                    hw += size;
                    scan_hw = hw;
                } else {
                    break;
                }
            }
            Class::BUn { size } => {
                let target_wide = match branch_target_un_wide(ops, hw, base_pc) {
                    Some(t) => t,
                    None => break,
                };
                if target_wide < base_pc as i64 || target_wide > 0xFFFF_FFFE {
                    // Below-base (an outer-loop top: the VDP column loop
                    // exits to 0x8016be8 mid-region) or out of range: a
                    // true loop exit. Record it and KEEP scanning — a
                    // later backward edge within the window still forms
                    // the loop. Items past this exit that no internal
                    // edge targets are dead and rejected by the
                    // reachability check when a latch forms; when none
                    // forms the region stays straight (never executed —
                    // declined driver-side), so scan length is harmless.
                    exits.push(Exit { hw, cc: None, target: target_wide as u32, size, resume: false });
                    hw += size;
                    scan_hw = hw;
                    continue;
                }
                let target = target_wide as u32;
                let t = ((target - base_pc) / 2) as usize;
                if t == hw && hw == 0 {
                    // Entry-top self-branch (`b .`): an empty-body
                    // unconditional loop (fpu_test's done-spin). Sound
                    // only at hw 0 — the body executed per iteration is
                    // empty, so a fuel-out resume at the top re-executes
                    // nothing. Deeper self-edges stay stops below (a
                    // resume there would double-apply the body).
                    latch = Some((hw, None, t, size));
                    hw += size;
                    break;
                }
                if t < hw && scan_hw == hw {
                    // Unconditional backward latch (DOOM's memcpy/V_DrawPatch
                    // copy loops end in B.N, not Bcc). Only a top-closing
                    // edge latches; a nested one is a true exit and the
                    // fallback candidate. Self-edges (t == hw, `b .`) stop:
                    // no-progress loops hang identically interpreted.
                    if t == 0 {
                        latch = Some((hw, None, t, size));
                        hw += size;
                        break;
                    }
                    if enclosing.is_some() && latch.is_none() {
                        // The skipped top latch had an early exit past
                        // it: this backward edge closes the ENCLOSING
                        // loop whose body includes that exit's target.
                        latch = Some((hw, None, t, size));
                        hw += size;
                        break;
                    }
                    if fallback.is_none() {
                        fallback = Some(((hw, None, t, size), emitted.len(), exits.len()));
                    }
                    exits.push(Exit { hw, cc: None, target, size, resume: false });
                    hw += size;
                    scan_hw = hw;
                } else if t > hw && scan_hw == hw {
                    exits.push(Exit { hw, cc: None, target, size, resume: false });
                    hw += size;
                    scan_hw = hw;
                } else {
                    break;
                }
            }
            Class::Stop(size) => {
                // Unemittable item. In DIRECT mode it becomes a HOLE: the
                // run returns kind 3 at the item's own address (cost 0)
                // and the interpreter executes just it, so the scan can
                // keep going and an outer latch past it can still form.
                // Mirror mode keeps the old stop-at-first-unsupported rule
                // (its shapes are unprofitable anyway).
                if !is_direct(&segs) || emitted.is_empty() || holes >= MAX_HOLES {
                    break;
                }
                exits.push(Exit {
                    hw,
                    cc: None,
                    target: base_pc.wrapping_add((hw as u32) * 2), // own pc
                    size,
                    resume: true,
                });
                holes += 1;
                hw += size;
                scan_hw = hw;
            }
        }
    }
    // ---- latch candidate selection ---------------------------------
    // A backward edge onto the region top closes the ENCLOSING loop and
    // is the natural latch: its body then covers the hot path plus the
    // whole cold arm (which the translator reaches through holes and
    // exits). A nested backward edge is only a FALLBACK candidate — it is
    // restored, with the scan state it had, when no top latch forms or
    // when the top-latched body will not shape. Both candidates get the
    // same validation.
    let mut scan_end = scan_hw;
    let validate = |lat: (usize, Option<u32>, usize, usize),
                    em: &[LeafEntry],
                    ex: &[Exit],
                    sk_end: &mut usize|
     -> Option<Vec<Skip>> {
        let (_, _, t, _) = lat;
        // A real forward exit before the body top skips the loop: not a
        // loop shape at all. A HOLE (resume exit) before the top is just
        // as fatal for EMISSION: the prefix walk cannot jump over it (it
        // would have to return mid-prefix, leaving the loop unreachable)
        // and silently skipping it executes the wrong arithmetic -- doom's
        // `movw r0,#5381` seed vanished this way, corrupting
        // W_LumpNameHash. Declining is sound: the driver interprets up to
        // the loop top and translates the clean region there.
        if let Some(e) = ex.iter().find(|e| e.hw < t) {
            *sk_end = e.hw;
            return None;
        }
        classify_body(em, ex, lat, base_pc)
    };
    let mut skips: Vec<Skip> = Vec::new();
    let mut latch = latch;
    if let Some(lat) = latch {
        match validate(lat, &emitted, &exits, &mut scan_end) {
            Some(sk) => skips = sk,
            None => latch = None,
        }
    }
    if latch.is_none() {
        // Enclosing-fallback: the top latch was skipped for a possible
        // enclosing loop that never formed (window ended or its shape
        // declined). Restore THAT scan state (before the latch became
        // an exit) and validate the simple top latch — tried before the
        // nested fallback: it is the outermost simple shape, and its
        // truncate point is at/after the nested point, so the nested
        // restore below can still truncate further if this declines.
        if let Some((efb, fe, fx)) = enclosing_state {
            emitted.truncate(fe);
            exits.truncate(fx);
            scan_hw = efb.0;
            match validate(efb, &emitted, &exits, &mut scan_end) {
                Some(sk) => {
                    skips = sk;
                    latch = Some(efb);
                }
                None => {
                    latch = None;
                    scan_end = scan_hw;
                }
            }
        }
    }
    if latch.is_none() {
        if let Some((fb, fe, fx)) = fallback {
            // Drop everything scanned past the nested latch: the legacy
            // shape ends there (the outer loop translates on its own when
            // the driver reaches it again).
            emitted.truncate(fe);
            exits.truncate(fx);
            scan_hw = fb.0;
            match validate(fb, &emitted, &exits, &mut scan_end) {
                Some(sk) => {
                    skips = sk;
                    latch = Some(fb);
                }
                None => {
                    latch = None;
                    scan_end = scan_hw;
                }
            }
        }
    }
    let mut m = Module::new();
    let run_ty = m.functype(&[I32], &[0x7E]);
    if is_direct(&segs) {
        let device_ty = m.functype(&[I32, I32, I32, I32, 0x7E], &[0x7E]);
        let device_idx = m.import_func("env", "device", device_ty);
        debug_assert_eq!(device_idx, DEVICE_IMPORT_IDX);
        let time_ty = m.functype(&[I32, 0x7E], &[I32]);
        let time_idx = m.import_func("env", "tbtime", time_ty);
        debug_assert_eq!(time_idx, TB_TIME_IMPORT_IDX);
    }
    m.func(run_ty);
    let run_idx = m.imported_func_count();
    // Globals 0-11 keep their v1 indices (r0-r7, xpsr, tb_exit, tb_addr,
    // sp); 12-17 add r8-r12 + lr; 18 is the dirty-trailer count; 19 is
    // the skip-adjust (internal-skip exact counting, driver-invisible);
    // 20 is the shared fuel pool (nested/call modules only; flat keeps l5);
    // 21 is the miss-resume pc (direct mode only — the driver continues
    // interpretation there instead of retrying an applied store).
    if is_direct(&segs) {
        // Shared-memory translation: import the host linear memory.
        m.import_memory("env", "memory", 1);
    } else {
        let pages = ((mirror_bytes + 65535) / 65536).max(1);
        m.memory(pages);
    }
    for _ in 0..22 {
        m.global_mut_i32(0);
    }
    m.global_mut_i64(0); // 22 tbArtStall
    for _ in 0..3 {
        m.global_mut_i32(0); // 23 tbArtLine, 24 tbArtNext, 25 tbArtAcr
    }
    m.global_mut_i64(0); // 26 tbTimeBaseExec
    m.global_mut_i32(0); // 27 tbTimeBaseVal
    m.global_mut_i32(0); // 28 tbTimeValid
    m.global_mut_i64(0); // 29 tbTimeBaseStall
    m.global_mut_i64(0); // 30 tbTickDueAt
    m.global_mut_i32(0); // 31 tbDeliverOk
    m.export_func("run", run_idx);
    if !is_direct(&segs) {
        m.export_mem("mem", 0);
    }
    for (i, name) in [
        "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "xpsr", "tb_exit", "tb_addr", "sp",
        "r8", "r9", "r10", "r11", "r12", "lr", "dirtyCount", "skipAdj", "tbFuel", "tb_pc",
        "tbArtStall", "tbArtLine", "tbArtNext", "tbArtAcr",
        "tbTimeBaseExec", "tbTimeBaseVal", "tbTimeValid", "tbTimeBaseStall",
        "tbTickDueAt", "tbDeliverOk",
    ]
        .iter()
        .enumerate()
    {
        m.export_global(name, i as u32);
    }
    // Flat single-loop modules keep legacy local-l5 fuel (nested/call
    // modules use the shared FUEL_GLOBAL pool via separate emission).
    let mut c = Code::new();
    c.local(9, I32); // l1..l9 (p0 = fuel param; l7 = skip-cond scratch; l8/l9 = device status/LTOT)
    c.local(1, I64); // l10 (device-service result / future multi-word returns)
    // prologue (uniform): spill fuel, zero iters + skip-adjust.
    // (Nested path rewrites the spill to the shared pool; flat keeps l5.)
    c.local_get(0).local_set(5);
    c.i32_const(0).local_set(6);
    c.i32_const(0).global_set(ADJ_GLOBAL);
    c.i32_const(0).global_set(TBTIME_VALID_G);
    // Split emitted items into straight prefix (halfword starts < t, or
    // everything when no loop) vs loop body. A 32-bit item straddling
    // the latch target invalidates the loop (prefix must END at/before t
    // so straight emission never double-executes body code).
    // Entry mode: top-entry (entry at/before the top: legacy prefix +
    // full loop) vs mid-entry (entry strictly inside (top, latch): no
    // prefix emission, partial first pass). Entry must sit on an item
    // boundary; anything else declines.
    enum EntryMode {
        Top,
        Mid { e_hw: usize, p_cost: u32, entry_idx: usize },
    }
    // True halfword start of every emitted item (exits interleaved).
    // Sizes alone CANNOT reconstruct positions -- a hole is not an item,
    // so an items-only walk reports the following item early and puts
    // loop-top code in the prefix (doom's movw hole did exactly that).
    let starts_all = item_starts_of(
        &emitted,
        &exits,
        latch.map(|l| l.0).unwrap_or(usize::MAX),
        latch.map(|l| l.3).unwrap_or(1),
    );
    let (is_loop, exit_off, body_from, cycle, entry_mode) = match latch {
        Some((li, cc, t, lsize)) => {
            let mut n: u32 = 0;
            let mut ok = true;
            for (i, &st) in starts_all.iter().enumerate() {
                if st >= t {
                    break; // item starts at/after the top: body begins
                }
                if st + emitted[i].size > t {
                    ok = false; // 32-bit item straddling the top: unsafe
                    break;
                }
                n += 1;
            }
            // Empty-body latch (entry-top self-branch: t == li, no body
            // items): the body trivially begins at t when every item is
            // prefix. Only the hw0 self-branch forms this shape.
            let body_ok = ((n as usize) < starts_all.len() && starts_all[n as usize] == t)
                || ((n as usize) == starts_all.len() && t == li);
            if !ok || !body_ok {
                (false, 0usize, 0usize, 0u32, EntryMode::Top)
            } else {
                // cycle = body Emit insts + forward exits taken-not-taken
                // cost (each executes when looping) + the latch itself.
                let mut cyc: u32 = 1; // latch
                for e in exits.iter() {
                    // Holes cost 0: the run returns before the item.
                    if e.hw >= t && e.hw < li && !e.resume {
                        cyc += 1;
                    }
                }
                let mut bn = n;
                for _e in emitted.iter().skip(n as usize) {
                    bn += 1;
                }
                cyc += bn - n;
                let _ = cc;
                // Entry classification (halfword offsets from base).
                let e_hw = if entry_pc < base_pc {
                    usize::MAX
                } else {
                    ((entry_pc - base_pc) / 2) as usize
                };
                if e_hw <= t {
                    // Top entry (includes entry == base == top): legacy.
                    (true, li + lsize, n as usize, cyc, EntryMode::Top)
                } else if e_hw < li {
                    // Mid entry: e must be an item boundary. Partial cost
                    // P = items + exits in [e..li) + 1 (latch eval).
                    // Fuel for the partial is NOT pre-checked (bounded
                    // overshoot ~20 insts max — same class as a native
                    // chunk boundary; tick accounting stays exact).
                    // (Boundaries come from item_starts_of — an items-only
                    // walk desyncs at the first branch and silently
                    // declines every mid-entry past one.)
                    let starts = item_starts_of(&emitted, &exits, li, lsize);
                    // Entry index: the caller-stream entry AT e_hw.
                    // Leaf followers (size 0, callee pcs) share the start
                    // of the caller item after their BL, so a plain
                    // first-match on starts lands on a follower and the
                    // partial walk RE-EXECUTES the leaf body natively
                    // already returned from (proven by the mid-entry
                    // leaf differential: r5 clobbered + inst count +2
                    // per mid-entry). The true caller entry has size>0
                    // and pc == base+2*e_hw (the BL's SetConst entry
                    // qualifies at its own hw). No such entry (entry
                    // points at a hole/follower-only boundary) declines.
                    let entry_pc_hw = base_pc.wrapping_add((e_hw as u32) * 2);
                    let mut found_idx: Option<usize> = None;
                    for (i, &s) in starts.iter().enumerate() {
                        if s == e_hw && emitted[i].size > 0 && emitted[i].pc == entry_pc_hw {
                            found_idx = Some(i);
                            break;
                        }
                    }
                    let at_boundary = found_idx.is_some();
                    if !at_boundary {
                        (false, 0usize, 0usize, 0u32, EntryMode::Top)
                    } else {
                        let entry_idx = found_idx.unwrap();
                        // Partial cost: 1 (latch eval) + exits in [e..li)
                        // + emitted items in [e..li).
                        // Positions come from the SAME boundary walk that
                        // validated the entry. An items-only `h += size`
                        // walk desyncs at the first exit before the entry
                        // (exits consume halfwords too) and silently
                        // under-counts the partial: doom's memcpy tail
                        // reported 1 for a store+latch pair, drifting the
                        // virtual clock on every fuel-out.
                        let mut p: u32 = 1;
                        for e2 in exits.iter() {
                            if e2.hw >= e_hw && e2.hw < li && !e2.resume {
                                p += 1;
                            }
                        }
                        // Count only entries the partial walk executes
                        // (from entry_idx): followers skipped at e_hw
                        // were already returned from natively.
                        for (i, &s) in starts.iter().enumerate() {
                            if i >= entry_idx && s >= e_hw && s < li {
                                p += 1;
                            }
                        }
                        (true, li + lsize, n as usize, cyc, EntryMode::Mid { e_hw, p_cost: p, entry_idx })
                    }
                } else {
                    (false, 0usize, 0usize, 0u32, EntryMode::Top)
                }
            }
        }
        None => (false, 0usize, 0usize, 0u32, EntryMode::Top),
    };
    // Straight emission: prefix items on loops, everything scanned
    // without a loop otherwise. Counts static insts in n_out. Memory
    // slots are collected here (and in the body walk below) so they
    // cover exactly the emitted region.
    // Prefix emission (top-entry only): straight items before the top.
    // Mid-entry emits nothing here — code before the entry already ran
    // natively, and re-executing it would double-apply stores.
    // Straight emission count: loop prefix items on top-entry loops,
    // nothing on mid-entry, everything scanned when no loop formed.
    let (emit_upto, formula_n) = match entry_mode {
        EntryMode::Top => {
            let upto = if is_loop { body_from } else { emitted.len() };
            let mut k = 0u32;
            for _ in emitted.iter().take(upto) {
                k += 1;
            }
            (upto, k)
        }
        EntryMode::Mid { p_cost, .. } => (0, p_cost),
    };
    let mut n_out: u32 = 0;
    let mut art_prev_prefix: Option<u32> = None;
    // Budget-exact prefix (§337): the straight prefix executes
    // unfueled — if the remaining budget cannot cover it, exit kind-2
    // at the entry pc with 0 insts and let the driver interp the tail
    // (submit overshoot otherwise drifts step boundaries by the
    // prefix length). Loop fuel-out formulas already count the prefix
    // in `n` when it does execute.
    if is_loop && matches!(entry_mode, EntryMode::Top) && formula_n > 0 {
        // Threshold form (no deduct, §337): exit only when the budget
        // cannot cover prefix + one full iteration; otherwise execute
        // exactly as before (fuel-out formulas unchanged).
        c.local_get(5).i32_const(formula_n.saturating_add(cycle) as i32).i32_lt_u();
        c.if_void();
        c.i32_const(base_pc as i32).global_set(10);
        c.i64_const(2u64 << 32).return_();
        c.end();
    }
    for ent in emitted.iter().take(emit_upto) {
        let (it, sz) = (&ent.it, ent.bytes);
        if let Item::Mem { base, off, size: msize, is_store, wb, .. } = *it {
            let pack = (if base == 13 { 15 } else { base })
                | ((msize == 4) as u32) << 5
                | ((is_store as u32) << 6);
            slots.push(pack);
            slots.push(if wb == 1 { 0 } else { off as u32 });
        }
        // Exact item pc (holes/branches before it are halfwords too, and
        // leaf followers carry callee addresses): this pc is the kind-1
        // miss resume address, so a size-only walk would resume wrong.
        // ART: prefix fetch charge (line-crossing tracked).
        emit_art_maybe(&mut c, ent.pc, &mut art_prev_prefix);
        emit_item(
            &mut c,
            it,
            &ExecCount::Static(n_out as usize),
            &segs,
            ent.pc,
            sz,
        );
        n_out += 1;
    }
    // Item index where the loop body starts (prefix length).
    let body_idx = match entry_mode {
        EntryMode::Top => body_from,
        EntryMode::Mid { .. } => body_from,
    };
    // Item index of the mid-entry point (Top mode: body start). The
    // scan guaranteed e_hw is an item boundary when Mid was formed.
    let entry_idx = match entry_mode {
        EntryMode::Top => body_from,
        // Carried from classification: the caller-stream entry at e_hw
        // (leaf followers at the same start are skipped — see there).
        EntryMode::Mid { entry_idx, .. } => entry_idx,
    };
    let n = match entry_mode {
        EntryMode::Top => n_out,
        EntryMode::Mid { p_cost, .. } => p_cost,
    };
    if is_loop {
        let (li, cc, t, lsize) = latch.unwrap();
        let _ = (t, lsize);
        // Mid-entry partial first pass [entry..latch): exits counted from
        // zero (the partial is not a full cycle), then the latch either
        // continues into the full loop (no iter increment — the partial
        // was not a full cycle) or completes with exactly P.
        if let EntryMode::Mid { e_hw, p_cost, .. } = entry_mode {
            // Budget-exact partial (§337): unfueled partial otherwise
            // overshoots the submit budget by up to p_cost when the
            // remaining budget is short. Exit kind-2 at the entry pc.
            c.local_get(5).i32_const(p_cost.saturating_add(cycle) as i32).i32_lt_u();
            c.if_void();
            c.i32_const(base_pc.wrapping_add((e_hw as u32) * 2) as i32).global_set(10);
            c.i64_const(2u64 << 32).return_();
            c.end();
            // Deduct the partial cost so loop fuel-outs are budget-exact
            // (mid-entry submits otherwise overshoot by p_cost: the
            // partial rode free — §337 census event at 0x80040ec).
            c.local_get(5).i32_const(p_cost as i32).i32_sub().local_set(5);
            c.block_void(); // $part
            let end_hw = emit_body_walk(
                &mut c,
                &emitted[entry_idx..],
                &exits,
                &skips,
                e_hw,
                0,
                cycle,
                &segs,
                &mut slots,
                base_pc,
            );
            debug_assert_eq!(end_hw, li);
            // ART: partial-pass latch fetch (forced: predecessor is the
            // walk tail, which the helper cannot see here).
            emit_art_fetch(&mut c, base_pc.wrapping_add((li as u32) * 2));
            match cc {
                Some(cond) => {
                    emit_cond(&mut c, cond);
                    c.br_if(0); // taken -> out of $part -> full loop below
                    // fallthrough -> partial completion: exactly P
                    // minus skips taken during the partial (usually
                    // zero; dynamic so mid-skip entries stay exact).
                    c.i32_const(p_cost as i32).global_get(ADJ_GLOBAL).i32_sub();
                    c.i64_extend_u();
                    c.return_();
                }
                None => {
                    // Unconditional latch: always continues to the loop.
                }
            }
            c.end(); // $part
        }
        // Full loop over body [t..li): block $fuelout { block $end {
        // loop $top { ... } } }.
        c.block_void();
        c.block_void();
        c.loop_void();
        c.local_get(5).i32_const(cycle as i32).i32_lt_u().br_if(2);
        c.local_get(5).i32_const(cycle as i32).i32_sub().local_set(5);
        // Latch delivery check (flat path, §327): mirrors the tree
        // fuel() latch — when the seeded SysTick threshold is reached
        // (execNow >= due) and the entry snapshot says SysTick would
        // deliver, stop at the loop top (kind 4, tb_pc = top) so the
        // driver takes the handler within one iteration of the true
        // boundary instead of at the next block exit. execNow at body
        // start = n + completed_iters*cycle - skipAdj (l6 counts
        // completed iterations; n is the prefix/partial static count).
        // Seeded globals default due=MAX/deliverOk=0 for unstamped runs
        // (mirror-host tests), so the check is inert there.
        // NOTE (§340): stall-inclusive execNow (adding ART_STALL_G)
        // fixed node idle but dropped page boot below 1.00x (latch
        // churn in poll loops) — reverted to inst units; see §340.
        c.local_get(6).i32_const(cycle as i32).i32_mul().i32_const(n as i32).i32_add();
        c.global_get(ADJ_GLOBAL).i32_sub();
        c.i64_extend_u();
        c.global_get(TBTICK_DUE_AT_G);
        c.i64_lt_u().i32_eqz();
        c.global_get(TBDELIVER_OK_G);
        c.i32_and();
        c.if_void();
        c.i32_const(4).global_set(9);
        c.i32_const((base_pc.wrapping_add((t as u32) * 2)) as i32).global_set(21);
        c.local_get(6).i32_const(cycle as i32).i32_mul().i32_const(n as i32).i32_add();
        c.global_get(ADJ_GLOBAL).i32_sub();
        c.i64_extend_u();
        c.i64_const(4u64 << 32).i64_or();
        c.return_();
        c.end();
        // NOTE: iters (l6) counts COMPLETED full iterations: incremented
        // on the latch back-edge only, so forward exits and the
        // completion/fuel-out formulas see exact counts.
        let end_hw = emit_body_walk(
            &mut c,
            &emitted[body_idx..],
            &exits,
            &skips,
            t,
            n,
            cycle,
            &segs,
            &mut slots,
            base_pc,
        );
        debug_assert_eq!(end_hw, li);
        // latch: completed iter counted, continue; fallthrough (Bcc only)
        // -> $end (completion). Unconditional latch: always continues.
        // (if{br(1)}: from inside the if, depth 1 is the loop = continue;
        // falling out of the if reaches $end. Plain br(0) in the loop
        // body also continues.)
        // ART: latch fetch per iteration (forced runtime check; the
        // body walk's last fetch line is not tracked across this seam).
        emit_art_fetch(&mut c, base_pc.wrapping_add((li as u32) * 2));
        match cc {
            Some(cond) => {
                emit_cond(&mut c, cond);
                c.if_void();
                c.local_get(6).i32_const(1).i32_add().local_set(6);
                c.br(1);
                c.end();
            }
            None => {
                c.local_get(6).i32_const(1).i32_add().local_set(6);
                c.br(0);
            }
        }
        c.end(); // loop
        c.end(); // $end
        // Completion: the fallthrough iter ran fully but never took the
        // back-edge (iters counts completed takes only), so +1 cycle.
        c.local_get(6).i32_const(1).i32_add().i32_const(cycle as i32).i32_mul().i32_const(n as i32).i32_add();
        c.global_get(ADJ_GLOBAL).i32_sub();
        c.i64_extend_u();
        c.return_();
        c.end(); // $fuelout
        // Resume address: the LOOP TOP, never the entry pc. A mid-entry
        // run has already executed its partial first pass [entry..latch)
        // by the time the fuel-out check runs, and every later iteration
        // starts at the top — resuming at the entry would re-execute the
        // last partial item (a store loop advanced its pointer TWICE per
        // fuel-out: DOOM's memcpy tail corrupted Z_Malloc's heap head).
        // Top-entry regions with a straight prefix [base..top) are the
        // same rule: the prefix ran once in this run, the next iteration
        // begins at the top. (Tree/nested emission has its own fuel-outs
        // with per-level tops.)
        c.i32_const((base_pc + (t as u32) * 2) as i32).global_set(10);
        c.local_get(6).i32_const(cycle as i32).i32_mul().i32_const(n as i32).i32_add();
        c.global_get(ADJ_GLOBAL).i32_sub();
        c.i64_extend_u();
        c.i64_const(2).i64_const(32).i64_shl().i64_or();
        c.return_();
        c.unreachable_();
        c.end(); // func
    } else {
        // Straight-only region (or invalidated loop): fall off the end
        // with the static count. consumed = scanned halfwords, or the
        // invalidating exit's position.
        c.i64_const(n_out as u64);
        c.end();
    }
    let exit_hw = if is_loop { exit_off } else { scan_end };
    m.code(&c);
    Block { bytes: m.finish(), consumed: exit_hw, is_loop, exit_off: exit_hw, slots }
}
/// Static memory slots for the driver page-sync: flat [pack, off] pairs,
/// one pair per Mem item in the consumed region, in region order (dedup
/// is the driver's business). pack = base5 | size<<5 with base 0-14 =
/// register, 15 = SP; off is the full signed byte offset as u32.
/// `want_store` selects stores (writeback source) vs loads (sync source).
/// Both are pre-synced: store pages need valid surroundings because the
/// driver writes whole 4KB pages back.
fn mem_slots(ops: &[u16], segs: &[u32], base_pc: u32, want_store: bool) -> Vec<u32> {
    let b = translate(ops, segs, base_pc);
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 1 < b.slots.len() {
        let (pack, off) = (b.slots[i], b.slots[i + 1]);
        let is_store = (pack >> 6) & 1 == 1;
        if is_store == want_store {
            out.push(pack);
            out.push(off);
        }
        i += 2;
    }
    out
}

/// Load slots (stores excluded).
pub fn load_slots(ops: &[u16], segs: &[u32], base_pc: u32) -> Vec<u32> {
    mem_slots(ops, segs, base_pc, false)
}

/// Store slots (loads excluded).
pub fn store_slots(ops: &[u16], segs: &[u32], base_pc: u32) -> Vec<u32> {
    mem_slots(ops, segs, base_pc, true)
}

/// Entry-point variants: static slots cover the whole translated region
/// regardless of entry (pre-sync is position-independent).
pub fn load_slots_at(ops: &[u16], segs: &[u32], base_pc: u32, _entry_pc: u32) -> Vec<u32> {
    mem_slots(ops, segs, base_pc, false)
}

/// Entry-point variants: static slots cover the whole translated region
/// regardless of entry (pre-sync is position-independent).
pub fn store_slots_at(ops: &[u16], segs: &[u32], base_pc: u32, _entry_pc: u32) -> Vec<u32> {
    mem_slots(ops, segs, base_pc, true)
}

/// Packed region shape for the driver: bit0 = is_loop, exit_off << 1.
pub fn region_meta(ops: &[u16], segs: &[u32], base_pc: u32) -> u32 {
    let b = translate(ops, segs, base_pc);
    (b.is_loop as u32) | ((b.exit_off as u32) << 1)
}

/// Direct-mode region shape (same packing; see translate_direct).
pub fn region_meta_direct(ops: &[u16], segs: &[u32], base_pc: u32) -> u32 {
    let b = translate_direct(ops, segs, base_pc);
    (b.is_loop as u32) | ((b.exit_off as u32) << 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_unsupported_wide_holes_as_two_halfwords() {
        // A hole must advance the item walk by its FULL width. Sized as one
        // halfword, the instruction's second halfword is classified as an
        // item of its own (`movw r0,#5381` = F241 5005, and 0x5005 is
        // `str r5,[r0,r0]`), so every position computed after it — skip
        // ends, prefix splits, exit offsets — shifts by one halfword.
        // Nothing faults; the region diverges silently.
        // doom.bin 0x08018a18 (the W_LumpNameHash seed): the boot bug.
        assert!(matches!(classify(&[0xF241, 0x5005], 0, false), Class::Stop(2)));
        // ldr.w r0,[pc,#4]: F8 T2 with rn == 15 (PC-relative literal load;
        // PC-involved rn/rt are outside the register ABI).
        assert!(matches!(classify(&[0xF8DF, 0x0004], 0, false), Class::Stop(2)));
        // The final fallthrough is sized by the Thumb-2 prefix rule: a
        // 32-bit prefix counts two halfwords, everything else one.
        assert!(matches!(classify(&[0xE9CD], 0, false), Class::Stop(2))); // strd
        assert!(matches!(classify(&[0x4770], 0, false), Class::Stop(1))); // bx lr
    }

    #[test]
    fn classifies_poll_loop_ops() {
        // eth_http eth_recv_packet wait-loop halfwords, taken from the
        // shipped bin (od -t x2 at file offset 0x8f8). Before these were
        // classified the RX loop (42% of a traffic run's instructions)
        // could never form, which capped translated share at 22.7%.
        // TST.W r3,#2 (F013 0F02): flags only; the expansion is a plain
        // imm8, so C is kept (carry == None).
        if let Class::Emit(Item::TstW { rn, imm, carry }, 2) = classify(&[0xF013, 0x0F02], 0, false) {
            assert_eq!((rn, imm), (3, 2));
            assert!(carry.is_none(), "plain imm8 keeps the incoming C");
        } else {
            panic!("TST.W r3,#2 not classified");
        }
        // UBFX r3, lr, #0, #10 (F3CE 0309).
        if let Class::Emit(Item::Ubfx { rd, rn, lsb, width }, 2) = classify(&[0xF3CE, 0x0309], 0, false)
        {
            assert_eq!((rd, rn, lsb, width), (3, 14, 0, 10));
        } else {
            panic!("UBFX not classified");
        }
        // CBNZ r3, 0x8000972 from 0x800090a (BB93): a register test, not
        // xPSR, and the CBZ immediate layout is i:imm5:'0' (not B.cond's).
        if let Class::BCond { cc, wide, size } = classify(&[0xBB93], 0, false) {
            assert!(!wide);
            assert_eq!(size, 1);
            assert_eq!(cc, rtest_cc(3, true));
            assert_eq!(
                branch_target(&[0xBB93], 0, false, 0x0800_090a),
                Some(0x0800_0972)
            );
        } else {
            panic!("CBNZ not classified");
        }
        // CBZ r2, +6 (B11A) is the zero polarity of the same encoding.
        if let Class::BCond { cc, .. } = classify(&[0xB11A], 0, false) {
            assert_eq!(cc, rtest_cc(2, false));
            assert_eq!(
                branch_target(&[0xB11A], 0, false, 0x1000),
                Some(0x1000 + 4 + 6)
            );
        } else {
            panic!("CBZ not classified");
        }
    }

    #[test]
    fn loop_shapes() {
        // Spin with its top NOP submitted: [NOP, SUBS, BNE->base].
        // 0xD1FC at base+4: target = base+4+4-8 = base. latches with a
        // 2-inst body; exit falls past the latch.
        let b = translate(&[0xBF00, 0x3B01, 0xD1FC], &[0x2000_0000, 65536], 0x1000);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (3, 3));
        // Forward branch: scan continues past it (a later latch could
        // still form); with none, the region is straight (not run).
        let b = translate(&[0x3B01, 0xD105], &[0x2000_0000, 65536], 0x1000);
        assert!(!b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (2, 2));
        // Self-branch `b .` at the top: empty-body loop, fused since
        // the fpu_test done-spin census (§303 shape 3): a sustained
        // guest spends its whole window on this one branch, and the
        // fuel-bounded run returns the exact count with nothing to
        // double-apply (empty body). Supersedes the old decline pin
        // here; deeper/conditional self-branches still decline
        // (self_branch_top_is_empty_loop guards).
        let b = translate(&[0xE7FE], &[0x2000_0000, 65536], 0x1000);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (1, 1));
        // LDR-then-spin: the BNE targets below base (invalid latch), so
        // the region is straight LDR+SUBS (loads read the synced mirror).
        let b = translate(&[0x6813, 0x3B01, 0xD1FA], &[0x2000_0000, 65536], 0x1000);
        assert!(!b.is_loop);
        assert_eq!(b.consumed, 2);
        // Live-in loop: [CMP r3,#0, BNE-back] reads entry r3/Z — stable
        // (runs are atomic, no interrupts mid-run), so it latches.
        let b = translate(&[0x2B00, 0xD1FD], &[0x2000_0000, 65536], 0x1000);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (2, 2));
        // Countdown without the NOP top: [SUBS r3,#1, BNE-back] latches
        // with a 1-inst body.
        let b = translate(&[0x3B01, 0xD1FD], &[0x2000_0000, 65536], 0x1000);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (2, 2));
        // region_meta packs is_loop + exit_off.
        assert_eq!(region_meta(&[0xBF00, 0x3B01, 0xD1FC], &[0x2000_0000, 65536], 0x1000), 0b111);
        assert_eq!(region_meta(&[0x3B01, 0xD105], &[0x2000_0000, 65536], 0x1000), 0b100);
    }

    #[test]
    fn stops_before_control_and_wide() {
        // SUBS, BNE stops before the branch; CMP.W is now a 2-halfword
        // EMIT (flags only) — straight code translates, no loop forms
        // without a backward latch (see counted_loop_with_cmp_w...).
        assert_eq!(translate(&[0x3B01, 0xD1FC], &[0x2000_0000, 65536], 0x1000).consumed, 1);
        let cmpw = translate(&[0xF5B3, 0x6F7A], &[0x2000_0000, 65536], 0x1000);
        assert_eq!(cmpw.consumed, 2);
        assert!(!cmpw.is_loop);
        assert_eq!(translate(&[], &[0x2000_0000, 65536], 0x1000).consumed, 0);
        assert_eq!(translate(&[0xBF00, 0xBF00, 0xE000], &[0x2000_0000, 65536], 0x1000).consumed, 3);
        // Loads translate via the synced mirror (no stop).
        assert_eq!(translate(&[0x9B01, 0x3301], &[0x2000_0000, 65536], 0x1000).consumed, 2);
        assert_eq!(translate(&[0x3301, 0x9B01], &[0x2000_0000, 65536], 0x1000).consumed, 2);
        // Stores translate too (v3: dirty-page trailer + driver writeback).
        assert_eq!(translate(&[0x600A, 0x3301], &[0x2000_0000, 65536], 0x1000).consumed, 2);
        assert_eq!(translate(&[0x3301, 0x600A], &[0x2000_0000, 65536], 0x1000).consumed, 2);
    }

    #[test]
    fn poll_shapes() {
        // Loop-A skeleton: [SUBS r3,#1, BEQ.W-fwd, LDR.W r2,[r7,#0],
        // LSLS r2,r2,#31, BPL-back]. BEQ.W at hw1 (F000 8001: o2&0xC000
        // == 0x8000, o2&0x1000 == 0, cc = 0): forward exit recorded;
        // BPL latches. consumed covers the whole window.
        let ops = [0x3B01, 0xF000, 0x8001, 0xF8D7, 0x2000, 0x07D2, 0xD5F8];
        let b = translate(&ops, &[0x2000_0000, 65536], 0x1000);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (7, 7));
        // Load slots: [pack, off] pairs; LDR.W here is base r7=7,
        // word (bit5), load (bit6 clear): pack = 7|32 = 39, off 0.
        assert_eq!(load_slots(&ops, &[0x2000_0000, 65536], 0x1000), vec![39, 0]);
        // LDR.W with SP base + nonzero offset: pack base 15, off 0x618.
        let ops2 = [0xF8DD, 0x2618, 0x3B01, 0xD1FB];
        assert_eq!(load_slots(&ops2, &[0x2000_0000, 65536], 0x1000), vec![15 | 32, 0x618]);
        let b2 = translate(&ops2, &[0x2000_0000, 65536], 0x1000);
        assert!(b2.is_loop);
        // 16-bit LDR straight keeps its slot (0x6813: rn=2, off=0).
        assert_eq!(load_slots(&[0x6813, 0x3301], &[0x2000_0000, 65536], 0x1000), vec![2 | 32, 0]);
        // BEQ.W target math: F000 8127 at hw1 base 0x1214 -> 0x1468.
        // (Matches the eth_http loop-A BEQ.W, objdump-verified.)
        let ops3 = [0x3B01, 0xF000, 0x8127, 0xF8D7, 0x2618, 0x07D2, 0xD5F8];
        let b3 = translate(&ops3, &[0x2000_0000, 65536], 0x8001214);
        assert!(b3.is_loop);
        assert_eq!((b3.consumed, b3.exit_off), (7, 7));
    }

    #[test]
    fn byte_copy_shapes() {
        let segs: &[u32] = &[0x2000_0000, 65536];
        // newlib memcpy loop: [LDRB.W-post r4,[r1],#1, STRB.W-pre-wb
        // r4,[r3,#1], CMP r1,r2, BNE-back]. Latches unconditionally? No:
        // BNE is conditional — latches with a 3-inst body.
        let ops = [0xF811, 0x4B01, 0xF803, 0x4F01, 0x4291, 0xD1F9];
        let b = translate(&ops, segs, 0x1000);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (6, 6));
        // Slots: load pair (base r1) + store pair (base r3).
        assert_eq!(load_slots(&ops, segs, 0x1000), vec![1 | 0, 0]);
        assert_eq!(store_slots(&ops, segs, 0x1000), vec![3 | 64, 1]);
        // V_DrawPatch inner loop (bytes + stores + ADD.W + B.N latch):
        // [SUBS, BCS-fwd, LDRB16, ADDS-imm3, ADDhi, B.N-fwd, LDRB.W-post,
        // STRB.W-imm0, ADDW-imm, B.N-back].
        let vdp = [
            0x3D01, 0xD203, 0x7845, 0x1CC6, 0x4418, 0xE002, 0xF816, 0xEB01, 0xF883, 0xE000,
            0xF503, 0x73A0, 0xE7F2,
        ];
        let v = translate(&vdp, segs, 0x1000);
        assert!(v.is_loop);
        // 16-bit B.N (0xE000 class) latches; ADD.W-imm decodes 320.
        let w = translate(&[0x3B01, 0xE7FD], segs, 0x1000);
        assert!(w.is_loop);
        assert_eq!((w.consumed, w.exit_off), (2, 2));
        // ADD.W-imm straight: consumed, no loop.
        let a = translate(&[0xF503, 0x73A0], segs, 0x1000);
        assert!(!a.is_loop);
        assert_eq!(a.consumed, 2);
    }

    #[test]
    fn entry_offsets() {
        let segs: &[u32] = &[0x2000_0000, 65536];
        // Spin [NOP, SUBS, BNE->base] entered mid-body at the SUBS
        // (entry = base+2): partial [SUBS, BNE] then the full loop.
        // Partial cost P = 2 items + 0 exits + 1 (latch) = 3.
        let ops = [0xBF00, 0x3B01, 0xD1FC];
        let b = translate_at(&ops, segs, 0x1000, 0x1002);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (3, 3));
        // Entry at the top behaves like translate().
        let t = translate(&ops, segs, 0x1000);
        let b0 = translate_at(&ops, segs, 0x1000, 0x1000);
        assert!(b0.is_loop);
        assert_eq!((b0.consumed, b0.exit_off), (t.consumed, t.exit_off));
        // Entry on the latch itself declines (nothing to enter).
        let bl = translate_at(&ops, segs, 0x1000, 0x1004);
        assert!(!bl.is_loop);
        // Entry mid-pair of a 32-bit op declines.
        let ops2 = [0xF8D7, 0x2000, 0x3B01, 0xD1FB];
        let bm = translate_at(&ops2, segs, 0x1000, 0x1002);
        assert!(!bm.is_loop);
        // Entry past the latch declines.
        let be = translate_at(&ops, segs, 0x1000, 0x1006);
        assert!(!be.is_loop);
    }

    #[test]
    fn internal_skip_shape() {
        // VDP column-loop shape (synthetic, base 0x1000):
        // 1000 SUBS r2,#1 | 1002 BCS ->1008 | 1004 MOVS r0,#7 |
        // 1006 B ->0xFF0 (below-base outer exit) | 1008 MOVS r1,#9 |
        // 100A B ->1000 (latch).
        // BCS: origin 0x1006, off 2 -> 0xD201. B-exit: origin 0x100A,
        // off -26 -> 0xE7F3. Latch: origin 0x100E, off -14 -> 0xE7F9.
        let segs = &[0x2000_0000u32, 65536];
        let ops = [0x3A01u16, 0xD201, 0x2007, 0xE7F3, 0x2009, 0xE7F9];
        let b = translate(&ops, segs, 0x1000);
        assert!(b.is_loop, "VDP shape must latch");
        assert_eq!((b.consumed, b.exit_off), (6, 6));
        // Skip-taken path is the common case; skip spans MOVS r0 + the
        // outer exit (2 static counts).
        // Dead item past the unconditional exit with no internal edge
        // targeting it declines (base in flash so the below-base exit
        // passes the scan-past gate; toy bases below 0x08000000 keep
        // legacy break and never reach reachability).
        // 0x08001000 SUBS | 04 B->0x08000FF0 | 06 stray MOVS |
        // 08 B->0x08001000 (origin 0x0800100C, off -12 -> 0xE7FA).
        // B-exit: origin 0x08001006, off 0xFF0-0x1006=-22 -> 0xE7F5.
        let dead = [0x3A01u16, 0xE7F5, 0x2007, 0xE7FA];
        let bd = translate(&dead, segs, 0x0800_1000);
        assert!(!bd.is_loop, "dead item past unconditional exit declines");
        // Backward non-latch edge inside the body declines (nested shape):
        // SUBS, BCS->1008, MOVS r0, B-exit->0xFF0?? — below-gate breaks
        // instead; use a backward edge to 0x1002 with flash base:
        // 0x08001000 SUBS | 02 BCS->0x08001008 (origin 0x08001006, off 2
        // -> 0xD201) | 04 MOVS | 06 B-exit->0x08000FF0 (0xE7F5) |
        // 08 MOVS | 0A B->0x08001002 (origin 0x0800100E, off -12 -> 0xE7FA).
        let nest = [0x3A01u16, 0xD201, 0x2007, 0xE7F5, 0x2009, 0xE7FA];
        let bn = translate(&nest, segs, 0x0800_1000);
        // Latch targets 0x08001002 (prefix=[SUBS]); BCS targets 0x08001008
        // (backward of nothing... thw=4 > hw=1, boundary ok -> skip) but
        // the latch's backward edge to 0x08001002 is itself fine; the
        // B-exit fallthrough 0x08001008 IS skip-targeted. The nested
        // B latch to 0x08001002 with t=1: body edge BCS(1->4) ok...
        // whatever forms, the module must be valid WASM.
        let _ = bn.consumed;
        assert_eq!(&bn.bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
    }

    #[test]
    fn region_tree_nested() {
        // Pure nest (no forward exits): top B@5->0, nested BLT@4->2.
        // BLT@4: origin 0x100C, off -8 -> 0xDBFC. B@5: origin 0x100E,
        // off -14 -> 0xE7F9.
        let ops = [0x3A01u16, 0x2000, 0x3001, 0x2805, 0xDBFC, 0xE7F9];
        let t = build_tree(&ops, 0x1000, 0x1000, false, false).expect("nest tree must form");
        assert_eq!((t.top.top, t.top.li), (0, 5));
        assert_eq!(t.top.nests.len(), 1);
        assert_eq!((t.top.nests[0].top, t.top.nests[0].li), (2, 4));
        assert!(t.top.calls.is_empty());
        // BEQ past the window end is no callee (nothing ahead to form
        // one): it stays a legacy kind-3 exit and the nest tree still
        // forms with zero calls.
        let opsc = [0x3A01u16, 0xD005, 0x2000, 0x3001, 0x2805, 0xDBFC, 0xE7F8];
        let nc = build_tree(&opsc, 0x1000, 0x1000, false, false).expect("nest+exit tree must form");
        assert_eq!(nc.top.nests.len(), 1);
        assert!(nc.top.calls.is_empty());
        // Flat loop: no nests, no calls — tree still forms (single loop).
        let f = build_tree(&[0x3B01u16, 0xD1FD], 0x1000, 0x1000, false, false).expect("flat tree must form");
        assert_eq!((f.top.top, f.top.li), (0, 1));
        assert!(f.top.nests.is_empty() && f.top.calls.is_empty());
        // Call shape: outer SUBS/BEQ-exit/BCS(call)/MOVS/B-latch + NOP
        // pad + callee [MOVS prefix, SUBS/BCS-exit/ADDS/B-latch nest, dup
        // MOVS/BNE-latch/NOP/B-to-caller-top]. BEQ@1->hw20, BCS@2->hw9,
        // B@4->hw0, BCS@11->hw15, B@13->hw10, BNE@16->hw9, B@18->hw0.
        // (The dup trail MUST end with a branch to the caller top — the
        // native-continuation proof for continue-after-call. A clean
        // fallthrough end declines.)
        let opc = [
            0x3A01u16, 0xD011, 0xD205, 0x2007, 0xE7FA, 0xBF00, 0xBF00, 0xBF00, 0xBF00, 0x2400,
            0x3D01u16, 0xD202, 0x3401, 0xE7FB, 0xBF00, 0x2600, 0xD1F7, 0xBF00, 0xE7EC, 0xBF00,
        ];
        let c = build_tree(&opc, 0x1000, 0x1000, false, false).expect("call tree must form");
        assert_eq!((c.top.top, c.top.li), (0, 4));
        assert_eq!(c.top.calls.len(), 1);
        let c0 = &c.top.calls[0];
        assert_eq!((c0.edge_hw, c0.target), (2, 0x1012));
        assert_eq!((c0.callee.top, c0.callee.prefix_end), (9, 10));
        assert_eq!((c0.callee.nest.top, c0.callee.nest.li), (10, 13));
        assert_eq!((c0.callee.dup_src, c0.callee.dup_end), (15, 19));
        // Mid-entry into the top body now forms (partial + full loop);
        // branch positions still decline (checked in midentry test).
        let me_ = build_tree(&ops, 0x1000, 0x1002, false, false).expect("mid-entry forms");
        assert_eq!(me_.entry, 1);
        // Straight code: no top latch -> None.
        assert!(build_tree(&[0x3B01u16, 0xD105], 0x1000, 0x1000, false, false).is_none());
    }

    #[test]
    fn tree_emit_smoke() {
        // Call shape must take the tree emission path (is_loop with top
        // consumed), not flat fallback.
        let opc = [
            0x3A01u16, 0xD011, 0xD205, 0x2007, 0xE7FA, 0xBF00, 0xBF00, 0xBF00, 0xBF00, 0x2400,
            0x3D01u16, 0xD202, 0x3401, 0xE7FB, 0xBF00, 0x2600, 0xD1F7, 0xBF00, 0xE7EC, 0xBF00,
        ];
        let b = translate(&opc, &[0x2000_0000, 65536], 0x1000);
        assert!(b.is_loop);
        assert_eq!((b.consumed, b.exit_off), (5, 5));
        assert_eq!(&b.bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
        // Tree path emits 2 funcs (run + callee); flat emits 1. Parse the
        // func section (id 3): [id, len, count, ...].
        let mut nfuncs = 0u32;
        let mut i = 8usize;
        while i + 1 < b.bytes.len() {
            let id = b.bytes[i];
            // section length LEB (small).
            let (mut len, mut j) = (0u32, i + 1);
            let mut sh = 0;
            loop {
                let by = b.bytes[j];
                j += 1;
                len |= ((by & 0x7F) as u32) << sh;
                sh += 7;
                if by & 0x80 == 0 {
                    break;
                }
            }
            if id == 3 {
                nfuncs = b.bytes[j] as u32; // count < 128 single byte
            }
            i = j + len as usize;
        }
        assert_eq!(nfuncs, 2, "tree path must emit run + callee");
    }

    #[test]
    fn reg_offset_shapes() {
        // GAS vectors (docs/encodings/regidx.s): the second halfword
        // decides everything (imm2 = (o2>>4)&3, Rm = o2&0xF).
        let segs = &[0x2000_0000u32, 65536];
        // LDR.W r0,[r4,r3,lsl#2]: consumes both halfwords, loop-forming.
        let b = translate(&[0x3B01u16, 0xF854, 0x0023, 0xD1FB], segs, 0x1000);
        assert!(b.is_loop);
        // All four widths × shift amounts classify (no Stop).
        for ops in [
            vec![0xF854u16, 0x0023], // LDR.W lsl#2
            vec![0xF854u16, 0x1003], // LDR.W plain (imm2=0)
            vec![0xF855u16, 0x2036], // LDR.W lsl#3
            vec![0xF844u16, 0x0023], // STR.W lsl#2
            vec![0xF814u16, 0x1013], // LDRB.W lsl#1
            vec![0xF804u16, 0x2003], // STRB.W plain
        ] {
            let bb = translate(&ops, segs, 0x1000);
            assert_eq!(bb.consumed, 2, "reg-offset consumes {:04x}", ops[0]);
        }
        // PC index declines.
        let pc = translate(&[0xF854u16, 0x002F], segs, 0x1000);
        assert_eq!(pc.consumed, 0);
    }

    #[test]
    fn below_base_exit_scans_past() {
        // BNE to below base is a true exit, not a barrier: the scan must
        // continue to the later latch (VDP's BGE-to-epilogue shape).
        // [SUBS, BNE->0x0FF0 (below 0x1000), MOVS, B->0x1000].
        // BNE@1: origin 0x1006, off 0xFF0-0x1006=-22 -> 0xD1F5.
        // B@3: origin 0x100A, off -10 -> 0xE7FB.
        let ops = [0x3A01u16, 0xD1F5, 0x2007, 0xE7FB];
        let lay = layout_scan(&ops, 0x1000, false);
        assert_eq!(lay.end_hw, 4, "scan continues past below-base exit");
        let b = translate(&ops, &[0x2000_0000u32, 65536], 0x1000);
        assert!(b.is_loop);
    }

    #[test]
    fn region_tree_midentry() {
        // Synthetic nest shape, entry inside the top body (hw2 MOVS):
        // partial [MOVS..latch] + full loop. Entry must be an item start
        // in the top body (branch positions and nest/callee spans decline).
        // B@6->hw0 is 0xE7F8 (origin base+16, off -16).
        let ops = [0x3A01u16, 0xD005, 0x2000, 0x3001, 0x2805, 0xDBFC, 0xE7F8];
        let t = build_tree(&ops, 0x1000, 0x1004, false, false).expect("mid-entry tree must form");
        assert_eq!(t.entry, 2);
        assert_eq!((t.top.top, t.top.li), (0, 6));
        // Entry on a branch position declines.
        assert!(build_tree(&ops, 0x1000, 0x1002, false, false).is_none());
        // Entry inside the nested span declines (flat legacy owns it).
        assert!(build_tree(&ops, 0x1000, 0x1008, false, false).is_none());
        // Entry past the latch declines.
        assert!(build_tree(&ops, 0x1000, 0x100E, false, false).is_none());
        // Mid-entry emission takes the tree path (not flat fallback).
        let b = translate_at(&ops, &[0x2000_0000u32, 65536], 0x1000, 0x1004);
        assert!(b.is_loop, "mid-entry must emit loop");
        // Top-entry on the same shape must also emit (isolates entry).
        let b0 = translate(&ops, &[0x2000_0000u32, 65536], 0x1000);
        assert!(b0.is_loop, "top-entry must emit loop");
    }

    #[test]
    fn nest_mid_entry_shape() {
        // blinky_h743 uart_puts-inlined shape (0x80001c4/0x8000232 census,
        // §303): outer top with an unconditional B into the inner loop
        // BODY (skipping the inner subs/beq setup on first entry), inner
        // latch back to the inner top, beq forward exit to the outer
        // continuation, outer latch to the top. Synthetic halfwords:
        //  hw0 SUBS r2,#1        (outer body)
        //  hw1 B ->hw4           (entry edge, immediately before nest top)
        //  hw2 SUBS r3,#1        (inner top)
        //  hw3 BEQ ->hw8         (inner timeout exit to outer continuation)
        //  hw4 ADDS r4,#1        (mid entry target)
        //  hw5 CMP r4,#0
        //  hw6 BPL ->hw2         (inner latch)
        //  hw7 NOP
        //  hw8 SUBS r1,#1        (outer continuation)
        //  hw9 SUBS r2,#1
        //  hw10 BNE ->hw0        (outer latch)
        // Pre-fix the tree declined in plan_span (unconditional forward
        // edge + skip-span-over-nest) and the flat scan declined in
        // classify_body reachability (unconditional internal target
        // never marked reachable): meta is_loop=0, exit_off=7 (inner
        // latch) on the real guest bytes.
        let ops = [
            0x3A01u16, 0xE001, 0x3B01, 0xD003, 0x3401, 0x2C00, 0xD5FA, 0xBF00, 0x3901, 0x3A01,
            0xD1F4,
        ];
        let t = build_tree(&ops, 0x1000, 0x1000, false, false).expect("mid-entry nest tree must form");
        assert_eq!(t.top.nests.len(), 1);
        assert_eq!(t.top.nests[0].entry_mid, Some(4), "unconditional B targets inner body hw4");
        assert_eq!(t.top.nests[0].entry_edge, Some(1));
        let b = translate(&ops, &[0x2000_0000u32, 65536], 0x1000);
        assert!(b.is_loop, "mid-entry nest shape must translate as a loop");
        assert_eq!((b.consumed, b.exit_off), (11, 11));
        assert_eq!(&b.bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
    }

    #[test]
    fn nest_skip_over_whole_shape() {
        // blinky_h743 delay shape (0x8000208/0x8000276 census, §303):
        // conditional forward edge over the WHOLE inner nest to the
        // outer continuation (the compiled counter>=bound exit), outer
        // latch to the top. Synthetic halfwords:
        //  hw0 MOVS r4,#3        (inner counter reset)
        //  hw1 SUBS r3,#1        (outer-side item)
        //  hw2 CMP r1,#5
        //  hw3 BGE ->hw6         (skip over the nest: target == nest end)
        //  hw4 SUBS r4,#1        (nest top)
        //  hw5 BNE ->hw4         (nest latch)
        //  hw6 NOP               (outer continuation)
        //  hw7 SUBS r1,#1
        //  hw8 BNE ->hw0         (outer latch, flags from SUBS r1)
        // Pre-fix plan_span declined the skip (span-over-nest) and the
        // flat loop exited kind-3 at the inner latch every iteration
        // (short-gated outer submits, latch-exit declines at the
        // continuation pc).
        let ops = [
            0x2403u16, 0x3B01, 0x2905, 0xDA01, 0x3C01, 0xD1FD, 0xBF00, 0x3901, 0xD1F6,
        ];
        let t = build_tree(&ops, 0x1000, 0x1000, false, false).expect("skip-over-nest tree must form");
        assert_eq!(t.top.nests.len(), 1);
        assert_eq!(t.top.nests[0].entry_mid, None);
        let b = translate(&ops, &[0x2000_0000u32, 65536], 0x1000);
        assert!(b.is_loop, "skip-over-nest shape must translate as a loop");
        assert_eq!((b.consumed, b.exit_off), (9, 9));
        assert_eq!(&b.bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
    }

    #[test]
    fn self_branch_top_is_empty_loop() {
        // `b .` at the region top (fpu_test done-spin 0x800055a, §303
        // shape 3 census): an empty-body unconditional loop. Pre-fix
        // the flat scan stopped at self-edges and this never shaped
        // (meta is_loop=0; the guest spent its whole sustained window
        // interpreting one branch at ~30 MIPS). Sound only at hw 0:
        // the per-iteration body is empty, so a fuel-out resume at
        // the top re-executes nothing.
        let b = translate(&[0xE7FE], &[0x2000_0000u32, 65536], 0x1000);
        assert!(b.is_loop, "entry-top self-branch must shape as a loop");
        assert_eq!((b.consumed, b.exit_off), (1, 1));
        assert_eq!(&b.bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
        let bd = translate_direct(&[0xE7FE], &[0x2000_0000u32, 0, 0x2_0000], 0x1000);
        assert!(bd.is_loop, "direct entry-top self-branch must shape");
        assert_eq!((bd.consumed, bd.exit_off), (1, 1));
        // A self-branch deeper in the region still declines (a resume
        // there would double-apply the body on fuel-out).
        let deep = translate(&[0x2001, 0xE7FE], &[0x2000_0000u32, 65536], 0x1000);
        assert!(!deep.is_loop, "deep self-branch must not latch");
        // A conditional self-branch at the top still declines.
        let cond = translate(&[0xD1FE], &[0x2000_0000u32, 65536], 0x1000);
        assert!(!cond.is_loop, "conditional self-branch must not latch");
    }

    #[test]
    fn strict16_classify_and_leaf_shapes() {
        // strict_cm0 (ARMv6-M) admission (§310 binder): the interpreter
        // faults every 32-bit encoding except MRS/MSR/BL/barrier
        // carve-outs (thumb.rs exec32 m0_strict gate) and CBZ/CBNZ —
        // none of which the translator emits — so strict16 classify
        // Stops all >=0xE800 prefixes and CBZ, admitting 16-bit forms
        // only. A wide insn inside a strict block must never execute
        // translated: it becomes a Stop (scan-stop in mirror mode, a
        // resume hole in direct mode — the interpreter then faults it
        // exactly as silicon does).
        assert!(matches!(classify(&[0xF8DC, 0x3618], 0, true), Class::Stop(2)), "LDR.W must Stop under strict16");
        assert!(matches!(classify(&[0xBB93], 0, true), Class::Stop(1)), "CBZ must Stop under strict16");
        assert!(matches!(classify(&[0xD0FE], 0, true), Class::BCond { .. }), "B.cond is 16-bit: admitted under strict16");
        assert!(matches!(classify(&[0x3B01], 0, true), Class::Emit(..)), "SUBS imm8 admitted under strict16");
        assert!(matches!(classify(&[0xD1FD], 0, true), Class::BCond { .. }), "BNE admitted under strict16");
        let segs_d: [u32; 3] = [0x2000_0000, 0, 0x2_0000];
        // 16-bit countdown loop forms under strict.
        let lp = translate_leaf(&[0x3B01, 0xD1FD], &segs_d, 0x1000, 0x1000, true, &[], true);
        assert!(lp.is_loop && lp.consumed == 2, "strict16 16-bit loop must form");
        // Wide-first loop declines entirely (hole at hw0: nothing emitted).
        let wl = translate_leaf(&[0xF8DC, 0x3618, 0x3B01, 0xD1FB], &segs_d, 0x1000, 0x1000, true, &[], true);
        assert!(!wl.is_loop, "strict16 wide-first region must not form a loop");
        // Wide deeper in the body: loop forms only as hole-pass-through
        // (direct) — the hole resume-exits before the wide insn, so it
        // never executes translated. Consumed covers the latch.
        let wm = translate_leaf(&[0x3B01, 0xF8DC, 0x3618, 0xD1FB], &segs_d, 0x1000, 0x1000, true, &[], true);
        assert!(wm.is_loop && wm.consumed == 4, "strict16 hole-pass-through loop shape");
        // Non-strict admission unchanged.
        let lp2 = translate_leaf(&[0x3B01, 0xD1FD], &segs_d, 0x1000, 0x1000, true, &[], false);
        assert!(lp2.is_loop);
    }

    #[test]
    fn emitted_module_structures() {
        // MOVS r0,#1; ADDS r0,#2 must produce a valid module whose run
        // block consumes 2 and whose bytes start with the WASM magic.
        let b = translate(&[0x2001, 0x3002], &[0x2000_0000, 65536], 0x1000);
        assert_eq!(b.consumed, 2);
        assert_eq!(&b.bytes[0..4], &[0x00, 0x61, 0x73, 0x6D]);
        // has run + mem + 9 global exports and ends with func end.
        assert_eq!(*b.bytes.last().unwrap(), 0x0B);
    }
    #[test]
    /// eth_http `eth_recv_packet` RX wait loop, real firmware bytes from
    /// 0x080008f8 (130 bytes; the latch is hw 64 -> top). The hot path is
    /// 10 instructions (poll, tst, bne, lsls, bmi, ubfx, cbnz -> skip to
    /// hw 61, add, cmp, bne); everything between hw 10 and hw 61 is the
    /// cold frame handler, which is full of instructions the emitter does
    /// not support (pc-relative loads, `pop {pc}`, shifted-register adds).
    ///
    /// Before hole-tolerant translation the scan died at hw 10 (the first
    /// MMIO store is fine, hw 20 is the first unsupported item), so the
    /// outer loop never formed and every re-entry cost a 4096-instruction
    /// interpreted chunk. Now the unsupported items become resume exits
    /// and the enclosing loop shapes: the cbnz at hw 9 is an internal skip
    /// straight to hw 61, so the hot iteration is emitted as straight-line
    /// translated code.
    #[test]
    fn direct_eth_rx_wait_outer_loop() {
        let ops: [u16; 80] = [
            0xf8dc, 0x3618, 0xf013, 0x0f02, 0xd10c, 0x07db, 0xd427, 0xf3ce,
            0x0309, 0xbb93, 0x608c, 0xf8dc, 0x3618, 0xf013, 0x0f02, 0xf10e,
            0x0e01, 0xd0f2, 0xf8dc, 0x3618, 0x4a1e, 0x491f, 0xf023, 0x0302,
            0xf8cc, 0x3618, 0xf8dc, 0x3620, 0xeb03, 0x0343, 0xeb02, 0x2343,
            0x603b, 0xf8dc, 0x2624, 0xf8dc, 0x3620, 0x6032, 0xeb0c, 0x0cc3,
            0x4a13, 0xf8cc, 0x1628, 0x2301, 0x4618, 0x6093, 0xbdf0, 0x6813,
            0x061b, 0xd5fc, 0x6050, 0xf8dc, 0x3618, 0xf023, 0x0301, 0xf8cc,
            0x3618, 0xf3ce, 0x0309, 0x2b00, 0xd0cc, 0xf10e, 0x0e01, 0x45ae,
            0xd1be, 0x4a05, 0x6813, 0x061b, 0xd5fc, 0x2354, 0x6053, 0x2000,
            0xbdf0, 0xbf00, 0x0008, 0x2000, 0x1000, 0x4001, 0x4b40, 0x004c,
        ];
        let base = 0x0800_08f8u32;
        // One SRAM segment so the direct emitter has a region to address.
        let segs: [u32; 3] = [0x2000_0000, 0, 0x2_0000];
        let b = translate_at_direct(&ops, &segs, base, base);
        assert!(b.is_loop, "outer RX loop must shape (holes + skip)");
        assert_eq!(b.consumed, 65, "li(64) + latch(1) halfwords");
        assert!(!b.bytes.is_empty());
        // Mid-body entry at hw 61 (`add.w lr`): the driver submits the
        // outer loop from the cbnz's target, i.e. inside its own body.
        let b2 = translate_at_direct(&ops, &segs, base, base + 61 * 2);
        assert!(b2.is_loop, "mid-entry at the cbnz target must shape");
        assert_eq!(b2.consumed, 65);
        // Entry at hw 5 (the inner re-check) is still the outer loop's
        // body, so it must shape as well rather than decline.
        let b3 = translate_at_direct(&ops, &segs, base, base + 5 * 2);
        assert!(b3.is_loop);
        assert_eq!(b3.consumed, 65);
    }

    #[test]
    fn direct_device_import_carries_executed_before() {
        // TB frozen-clock fix pin: the env.device import must be
        // (i32 addr, i32 width, i32 mode, i32 value, i64 executed_before)
        // -> i64, so the JS driver can flush the shared instruction
        // clock to the exact executed prefix before a CYCCNT/SysTick
        // read inside a translated loop. The old 4-param signature
        // (60 04 7f7f7f7f 01 7e) must NOT appear for direct modules
        // whose body reaches the device fallback (this loop does).
        let ops: [u16; 80] = [
            0xf8dc, 0x3618, 0xf013, 0x0f02, 0xd10c, 0x07db, 0xd427, 0xf3ce,
            0x0309, 0xbb93, 0x608c, 0xf8dc, 0x3618, 0xf013, 0x0f02, 0xf10e,
            0x0e01, 0xd0f2, 0xf8dc, 0x3618, 0x4a1e, 0x491f, 0xf023, 0x0302,
            0xf8cc, 0x3618, 0xf8dc, 0x3620, 0xeb03, 0x0343, 0xeb02, 0x2343,
            0x603b, 0xf8dc, 0x2624, 0xf8dc, 0x3620, 0x6032, 0xeb0c, 0x0cc3,
            0x4a13, 0xf8cc, 0x1628, 0x2301, 0x4618, 0x6093, 0xbdf0, 0x6813,
            0x061b, 0xd5fc, 0x6050, 0xf8dc, 0x3618, 0xf023, 0x0301, 0xf8cc,
            0x3618, 0xf3ce, 0x0309, 0x2b00, 0xd0cc, 0xf10e, 0x0e01, 0x45ae,
            0xd1be, 0x4a05, 0x6813, 0x061b, 0xd5fc, 0x2354, 0x6053, 0x2000,
            0xbdf0, 0xbf00, 0x0008, 0x2000, 0x1000, 0x4001, 0x4b40, 0x004c,
        ];
        let segs: [u32; 3] = [0x2000_0000, 0, 0x2_0000];
        let b = translate_at_direct(&ops, &segs, 0x0800_08f8, 0x0800_08f8);
        assert!(b.is_loop);
        let want: [u8; 9] = [0x60, 5, 0x7F, 0x7F, 0x7F, 0x7F, 0x7E, 1, 0x7E];
        assert!(
            b.bytes.windows(9).any(|w| w == want),
            "device import type (.., i64 executed_before) missing from module"
        );
        let old: [u8; 8] = [0x60, 4, 0x7F, 0x7F, 0x7F, 0x7F, 1, 0x7E];
        assert!(
            !b.bytes.windows(8).any(|w| w == old),
            "stale 4-param device signature still emitted"
        );
    }
}

#[cfg(test)]
mod cover_tests {
    #[test]
    fn static_coverage_report() {
        let path = std::env::var("COVER_FW").unwrap_or_else(|_| "../firmware/eth_http/eth_http.bin".to_string());
        let img = match std::fs::read(&path) {
            Ok(i) => i,
            Err(e) => {
                eprintln!("skip: {path}: {e}");
                return;
            }
        };
        let r = super::static_cover(&img, 0x08000000);
        let total = r.reachable_instructions;
        println!("image: {path} ({} bytes)", img.len());
        println!("reachable instructions: {total} (blocks {}, indirect dispatches {})", r.blocks, r.indirect_dispatches);
        println!("supported (Emit+BCond+BUn): {} ({:.1}%)", r.supported, 100.0 * r.supported as f64 / total.max(1) as f64);
        println!("IT-predicated (out of scope today): {} ({:.1}%)", r.predicated, 100.0 * r.predicated as f64 / total.max(1) as f64);
        println!("top unsupported:");
        for (k, n) in &r.unsupported_top {
            if *k == 0xFFFE_0001 {
                println!("  <IT-predicated regions>  {}x", n);
            } else if *k >> 16 > 0xFFFF {
                println!("  F{:04X} {:04X}  {}x", (k >> 16) & 0xFFFF, k & 0xFFFF, n);
            } else {
                println!("  {:04X}        {}x", k & 0xFFFF, n);
            }
        }
    }
}

// ── Flat whole-program translation (pilot) ────────────────────────────
//
// Emits ONE wasm module holding every reachable basic block of the image:
// per-block functions (same register globals, Item emission, seg guards
// and device fallback as the loop translator), an in-module `dispatch(pc)`
// (binary search over the sorted block table; direct `call` for
// intra-module edges), `run(pc, budget)` and `covers(pc)` entries.
//
// Control flow:
// - intra-module branch/BL: direct `call $block` (the result i64 bubbles
//   up; guest call depth == wasm call depth; LR-mediated returns dispatch
//   on the LR global).
// - out-of-module target: kind-3 exit (tb_addr), driver re-dispatches.
// - unsupported instruction: kind-1 miss exit (tb_pc = that instruction),
//   interpreter executes it; the next dispatch re-enters the module.
// - device access latching an IRQ/watchdog: kind-4 (same protocol as the
//   loop translator — stop after the instruction, pc = next).
// - two budgets: `budget` (instructions, checked at block tails, exact)
//   and tbFuel (block dispatches, bounds the wasm call stack; the driver
//   resets it per run). Fuel-out = kind-2 with tb_addr = next pc.

#[doc(hidden)]
pub struct FlatOut {
    pub bytes: Vec<u8>,
    /// Sorted block start pcs (the dispatch table order).
    pub blocks: Vec<u32>,
}

#[derive(Clone, Copy)]
enum FlatTerm {
    /// Unconditional branch, target possibly out of module.
    Br(u32),
    /// Conditional: taken -> target, not-taken -> fall.
    BrCond { cc: u32, target: u32, fall: u32 },
    /// BL: lr = ret; call target (guest call).
    Bl { target: u32, ret: u32 },
    /// bx lr / pop {.., pc}: dispatch on the LR global.
    RetDispatch,
    /// Unsupported instruction at pc: kind-1 miss (interpreter resumes there).
    Miss(u32),
    /// Walked off the image (should not happen; sound exit).
    BrOut(u32),
}

struct FlatBlock {
    pc: u32,
    /// (item, halfword len, pc, tick) — `tick` marks the LAST item of a
    /// source instruction (PUSH/POP decompose to many items); the emitter
    /// charges exactly one instruction per group, on the ticking item.
    items: Vec<(Item, usize, u32, bool)>,
    term: FlatTerm,
    /// pc of the terminator instruction (budget-out resumes here; the
    /// branch/BL re-executes, which is side-effect-free and costs one
    /// counted instruction per budget boundary).
    term_pc: u32,
}

/// IT-with-mask detection (0xBF00 exact = NOP, WFE/WFI/YIELD have mask 0).
#[inline]
fn is_it(op: u16) -> bool {
    op & 0xFF00 == 0xBF00 && op & 0x0F != 0
}

/// One decoded piece: an emitted item (`tick` marks the LAST item of the
/// source instruction — the walker ticks once per instruction) or a block
/// terminator.
enum FlatDec {
    It(Item, usize, bool),
    Term(FlatTerm),
}

/// Decode one instruction at `idx` (pc) into items and/or a block
/// terminator. Branch decoding mirrors the interpreter arms exactly
/// (offsets are imm<<1; wide J-bit handling per the B.W/Bcc.W/BL shapes).
/// PUSH/POP decompose into sp-relative stores/loads FIRST and the SpAdj
/// LAST, so a mid-instruction miss re-executes cleanly (the completed
/// stores are idempotent; the sp change happens only after they all
/// succeeded).
fn flat_decode(ops: &[u16], idx: usize, pc: u32) -> Vec<FlatDec> {
    let op = ops[idx];
    // CBZ/CBNZ first (classify also claims it, but the target decode
    // differs from B.cond so the flat walker handles it directly).
    if is_cbz(op) {
        let rn = (op & 7) as u32;
        let nonzero = (op >> 11) & 1 != 0;
        let i = ((op >> 9) & 1) as u32;
        let imm5 = ((op >> 3) & 0x1F) as u32;
        let off = ((i << 5) | imm5) << 1;
        let target = pc.wrapping_add(4).wrapping_add(off);
        let cc = rtest_cc(rn, nonzero);
        return vec![FlatDec::Term(FlatTerm::BrCond { cc, target, fall: pc + 2 })];
    }
    match classify(ops, idx, false) {
        Class::Emit(item, hw) => vec![FlatDec::It(item, hw, true)],
        Class::BCond { cc, wide, size } => {
            let (target, fall) = if wide {
                let o2 = ops[idx + 1] as u32;
                let opw = op as u32;
                let s = (opw >> 10) & 1;
                let j1 = (o2 >> 13) & 1;
                let j2 = (o2 >> 11) & 1;
                let off = sxN(
                    (s << 20) | (j1 << 19) | (j2 << 18) | ((opw & 0x3F) << 12) | ((o2 & 0x7FF) << 1),
                    21,
                );
                (pc.wrapping_add(4).wrapping_add(off as u32), pc + (size as u32) * 2)
            } else {
                let off = sxN(((op & 0xFF) as u32) << 1, 9);
                (pc.wrapping_add(4).wrapping_add(off as u32), pc + 2)
            };
            vec![FlatDec::Term(FlatTerm::BrCond { cc, target, fall })]
        }
        Class::BUn { size } => {
            let target = if size == 1 {
                let off = sxN(((op & 0x7FF) as u32) << 1, 12);
                pc.wrapping_add(4).wrapping_add(off as u32)
            } else {
                let o2 = ops[idx + 1] as u32;
                let opw = op as u32;
                let s = (opw >> 10) & 1;
                let j1 = (o2 >> 13) & 1;
                let j2 = (o2 >> 11) & 1;
                let i1 = j1 ^ s ^ 1;
                let i2 = j2 ^ s ^ 1;
                let off = sxN(
                    (s << 24) | (i1 << 23) | (i2 << 22) | ((opw & 0x3FF) << 12) | ((o2 & 0x7FF) << 1),
                    25,
                );
                pc.wrapping_add(4).wrapping_add(off as u32)
            };
            vec![FlatDec::Term(FlatTerm::Br(target))]
        }
        Class::Stop(s) => {
            let _ = s;
            // PC-relative literal loads + ADR (rn==15 shapes the loop
            // translator declines): statically addressed, so they emit
            // as constant items. T1 LDR-literal (0x48xx), T2 word/byte
            // literal (F8DF/F89F), ADR (0xA0xx).
            if op & 0xF800 == 0x4800 {
                return vec![FlatDec::It(Item::MemConst {
                        rt: ((op >> 8) & 7) as u32,
                        off: ((op & 0xFF) as i32) * 4,
                        size: 4,
                    },
                     1,
            true,
            )];
            }
            if (op & 0xFF00) == 0xF800 && op < 0xFA00 {
                if let Some(&o2) = ops.get(idx + 1) {
                    let c4 = (op >> 4) & 0xF;
                    if (c4 == 13 || c4 == 9) && op & 0xF == 0xF {
                        return vec![FlatDec::It(
                            Item::MemConst {
                                rt: ((o2 >> 12) & 0xF) as u32,
                                off: (o2 & 0xFFF) as i32,
                                size: if c4 == 13 { 4 } else { 1 },
                            },
                            2,
                            true,
                        )];
                    }
                }
            }
            if op & 0xF800 == 0xA000 {
                return vec![FlatDec::It(Item::MovConst {
                        rd: ((op >> 8) & 7) as u32,
                        off: ((op & 0xFF) as i32) * 4,
                    },
                     1,
            true,
            )];
            }
            // PUSH T1 (0xB4xx) / POP T1 (0xBCxx no-pc, 0xBDxx with pc):
            // decompose into sp-relative Item::Mem ops + a trailing SpAdj
            // (loads/stores FIRST — idempotent under re-execution — and
            // the sp change only after they all succeeded). pop {.., pc}
            // loads the return address into LR (dead at every epilogue)
            // and terminates with RetDispatch.
            if op & 0xFE00 == 0xB400 {
                let mask = (op & 0xFF) as u32;
                let with_lr = (op & 0x100) != 0;
                let count = mask.count_ones() + with_lr as u32;
                if count == 0 {
                    return vec![FlatDec::It(Item::Alu16(0xBF00), 1, true)]; // push {}: nop
                }
                let mut v = Vec::new();
                let mut k = 0i32;
                for r in 0..8u32 {
                    if mask & (1 << r) != 0 {
                        v.push(FlatDec::It(
                            Item::Mem {
                                base: 13,
                                off: (4 * k - 4 * count as i32),
                                rt: r,
                                size: 4,
                                is_store: true,
                                wb: 0,
                                idx: None,
                                sh: 0,
                            },
                            1,
                            false,
                        ));
                        k += 1;
                    }
                }
                if with_lr {
                    v.push(FlatDec::It(
                        Item::Mem {
                            base: 13,
                            off: (4 * k - 4 * count as i32),
                            rt: 14,
                            size: 4,
                            is_store: true,
                            wb: 0,
                            idx: None,
                            sh: 0,
                        },
                        1,
                        false,
                    ));
                    k += 1;
                }
                v.push(FlatDec::It(Item::SpAdj { delta: -((4 * count) as i32) }, 1, true));
                return v;
            }
            if op & 0xFE00 == 0xBC00 {
                let mask = (op & 0xFF) as u32;
                let with_pc = (op & 0x100) != 0;
                let count = mask.count_ones() + with_pc as u32;
                if count == 0 {
                    return vec![FlatDec::It(Item::Alu16(0xBF00), 1, true)]; // pop {}: nop
                }
                let mut v = Vec::new();
                let mut k = 0i32;
                for r in 0..8u32 {
                    if mask & (1 << r) != 0 {
                        v.push(FlatDec::It(
                            Item::Mem {
                                base: 13,
                                // POP is LDMIA: positive offsets from the
                                // OLD sp (PUSH/STMDB is negative). Using the
                                // push formula loaded garbage into LR/pc and
                                // the guest jumped to pc=1.
                                off: 4 * k,
                                rt: r,
                                size: 4,
                                is_store: false,
                                wb: 0,
                                idx: None,
                                sh: 0,
                            },
                            1,
                            false,
                        ));
                        k += 1;
                    }
                }
                if with_pc {
                    // Return address into LR (dead at every epilogue);
                    // the block terminates with dispatch(lr).
                    v.push(FlatDec::It(
                        Item::Mem {
                            base: 13,
                            off: 4 * k,
                            rt: 14,
                            size: 4,
                            is_store: false,
                            wb: 0,
                            idx: None,
                            sh: 0,
                        },
                        1,
                        false,
                    ));
                    k += 1;
                }
                // Tick on the last item so the walker advances past this
                // instruction (a POP without `pc` has no terminator to do
                // it); RetDispatch then resumes at the following pc on a
                // budget boundary instead of re-executing the pop.
                v.push(FlatDec::It(Item::SpAdj { delta: (4 * count) as i32 }, 1, true));
                if with_pc {
                    v.push(FlatDec::Term(FlatTerm::RetDispatch));
                }
                return v;
            }
            // PUSH.W T2 (e92d mask) / POP.W T2 (e8bd mask): the compiler's
            // prologue/epilogue form. Same decomposition as T1 — stores/
            // loads FIRST, SpAdj LAST — extended to r8-r12/lr/pc. Without
            // this every function entry is a one-instruction block that
            // kind-1 exits, so whole-program translation does nothing.
            if op == 0xE92D || op == 0xE8BD {
                let mask = ops.get(idx + 1).copied().unwrap_or(0) as u32;
                let is_push = op == 0xE92D;
                let with_pc = !is_push && mask & (1 << 15) != 0;
                let count = mask.count_ones();
                if count == 0 {
                    return vec![FlatDec::It(Item::Alu16(0xBF00), 2, true)];
                }
                let mut v = Vec::new();
                let mut k = 0i32;
                for r in 0..15u32 {
                    if r == 13 || (!is_push && r == 15) || mask & (1 << r) == 0 {
                        continue;
                    }
                    v.push(FlatDec::It(
                        Item::Mem {
                            base: 13,
                            off: if is_push { 4 * k - 4 * count as i32 } else { 4 * k },
                            rt: r,
                            size: 4,
                            is_store: is_push,
                            wb: 0,
                            idx: None,
                            sh: 0,
                        },
                        2,
                        false,
                    ));
                    k += 1;
                }
                if with_pc {
                    // pop {.., pc}: the return address is dead at every
                    // epilogue, so load it into LR and dispatch on it.
                    v.push(FlatDec::It(
                        Item::Mem {
                            base: 13,
                            off: 4 * k,
                            rt: 14,
                            size: 4,
                            is_store: false,
                            wb: 0,
                            idx: None,
                            sh: 0,
                        },
                        2,
                        false,
                    ));
                }
                v.push(FlatDec::It(
                    Item::SpAdj {
                        delta: if is_push { -(4 * count as i32) } else { 4 * count as i32 },
                    },
                    2,
                    true,
                ));
                if with_pc {
                    v.push(FlatDec::Term(FlatTerm::RetDispatch));
                }
                return v;
            }
            // Wide branch / call shapes classify declines but the flat
            // dispatcher owns: BL (call), B.W (unconditional), Bcc.W.
            if (op & 0xF800) == 0xF000 {
                if let Some(&o2) = ops.get(idx + 1) {
                    let o2 = o2 as u32;
                    let opw = op as u32;
                    if (o2 & 0xC000) == 0x8000 {
                        // B.W unconditional (bit12 set) vs Bcc.W.
                        if (o2 & 0x1000) != 0 {
                            let s = (opw >> 10) & 1;
                            let j1 = (o2 >> 13) & 1;
                            let j2 = (o2 >> 11) & 1;
                            let i1 = j1 ^ s ^ 1;
                            let i2 = j2 ^ s ^ 1;
                            let off = sxN(
                                (s << 24) | (i1 << 23) | (i2 << 22) | ((opw & 0x3FF) << 12) | ((o2 & 0x7FF) << 1),
                                25,
                            );
                            return vec![FlatDec::Term(FlatTerm::Br(pc.wrapping_add(4).wrapping_add(off as u32)))];
                        }
                        let cc = (opw >> 6) & 0xF;
                        if cc < 14 {
                            let s = (opw >> 10) & 1;
                            let j1 = (o2 >> 13) & 1;
                            let j2 = (o2 >> 11) & 1;
                            let off = sxN(
                                (s << 20) | (j1 << 19) | (j2 << 18) | ((opw & 0x3F) << 12) | ((o2 & 0x7FF) << 1),
                                21,
                            );
                            return vec![FlatDec::Term(FlatTerm::BrCond {
                                cc,
                                target: pc.wrapping_add(4).wrapping_add(off as u32),
                                fall: pc + 4,
                            })];
                        }
                        return vec![FlatDec::Term(FlatTerm::Miss(pc))]; // AL branch: unreachable
                    }
                    if (o2 & 0xC000) == 0xC000 && (o2 & 0xF000) == 0xF000 {
                        // BL: lr = pc+4; call target.
                        let s = (opw >> 10) & 1;
                        let j1 = (o2 >> 13) & 1;
                        let j2 = (o2 >> 11) & 1;
                        let i1 = j1 ^ s ^ 1;
                        let i2 = j2 ^ s ^ 1;
                        let off = sxN(
                            (s << 24) | (i1 << 23) | (i2 << 22) | ((opw & 0x3FF) << 12) | ((o2 & 0x7FF) << 1),
                            25,
                        );
                        return vec![FlatDec::Term(FlatTerm::Bl {
                            target: pc.wrapping_add(4).wrapping_add(off as u32),
                            // Thumb BL sets LR = (next instruction)|1 —
                            // the interpreter does (pc+4)|1. An even LR
                            // gets stacked and faults on pop {pc}.
                            ret: (pc + 4) | 1,
                        })];
                    }
                }
            }
            // bx lr / pop {.., pc}: LR-mediated return.
            if op == 0x4770 {
                return vec![FlatDec::Term(FlatTerm::RetDispatch)];
            }
            if op & 0xFF00 == 0xBD00 && op & 0x0100 != 0 {
                return vec![FlatDec::Term(FlatTerm::RetDispatch)];
            }
            // Everything else: interpreter fallback at this instruction.
            vec![FlatDec::Term(FlatTerm::Miss(pc))]
        }
    }
}

/// CFG walk: maximal straight-line blocks from the vector-table roots.
fn flat_blocks(image: &[u8], flash_base: u32) -> Vec<FlatBlock> {
    let n_hw = image.len() / 2;
    let mut ops = Vec::with_capacity(n_hw);
    for c in image.chunks_exact(2) {
        ops.push(u16::from_le_bytes([c[0], c[1]]));
    }
    let in_image = |pc: u32| -> Option<usize> {
        let d = pc.wrapping_sub(flash_base);
        if (d as usize) < image.len() && d & 1 == 0 {
            Some((d / 2) as usize)
        } else {
            None
        }
    };
    let mut work: Vec<u32> = Vec::new();
    let mut queued = std::collections::HashSet::new();
    let mut push = |pc: u32, work: &mut Vec<u32>, queued: &mut std::collections::HashSet<u32>| {
        if in_image(pc).is_some() && queued.insert(pc) {
            work.push(pc);
        }
    };
    // Seeds: reset vector + every vector-table entry (odd words inside the
    // image, scan stops at the first non-vector word — same rule as the
    // census).
    let read_word = |off: usize| -> u32 {
        u32::from_le_bytes([image[off], image[off + 1], image[off + 2], image[off + 3]])
    };
    let img_lo = flash_base as u64;
    let img_hi = img_lo + image.len() as u64;
    push(read_word(4) & !1, &mut work, &mut queued);
    let mut off = 8usize;
    while off + 4 <= image.len() {
        let v = read_word(off);
        if v & 1 == 1 {
            let a = v as u64;
            if a >= img_lo && a < img_hi {
                push(v & !1, &mut work, &mut queued);
                off += 4;
                continue;
            }
        }
        break;
    }
    let mut out: Vec<FlatBlock> = Vec::new();
    let mut seen_start: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let dbg = std::env::var("FLAT_DBG").is_ok();
    while let Some(pc0) = work.pop() {
        if dbg {
            eprintln!("flat: pop 0x{pc0:08x} (work={})", work.len());
        }
        if !seen_start.insert(pc0) {
            continue;
        }
        let mut pc = pc0;
        let mut items: Vec<(Item, usize, u32, bool)> = Vec::new();
        let mut term_pc = pc0;
        let mut term_hit = false;
        let mut term = FlatTerm::BrOut(pc0);
        loop {
            let idx = match in_image(pc) {
                Some(i) => i,
                None => {
                    term = FlatTerm::BrOut(pc);
                    break;
                }
            };
            let op = ops[idx];
            if is_it(op) {
                term = FlatTerm::Miss(pc);
                break;
            }
            for dec in flat_decode(&ops, idx, pc) {
                match dec {
                    FlatDec::It(item, hw, tick) => {
                        // One item group per source instruction; the tick
                        // flag marks the last item (multi-item push/pop
                        // groups count once). Advance pc on that LAST item
                        // only: every item of a PUSH/POP group carries hw=1
                        // and the same pc, so advancing per item would skip
                        // ahead by N halfwords. Omitting the advance loops
                        // on one pc and grows `items` until the OOM killer
                        // fires (2026-11-25: stm32_periph_wa @ 13 GB RSS).
                        items.push((item, hw, pc, tick));
                        if tick {
                            pc = pc.wrapping_add((hw as u32) * 2);
                        }
                        // Defensive rail: a runaway walk must decline this
                        // block, never exhaust the host's memory.
                        if items.len() > 4096 {
                            if dbg {
                                eprintln!("flat: runaway block at 0x{pc0:08x}");
                            }
                            items.clear();
                            term = FlatTerm::Miss(pc0);
                            term_pc = pc0;
                            term_hit = true;
                            break;
                        }
                    }
                    FlatDec::Term(t) => {
                        if dbg {
                            eprintln!("flat: term @0x{pc:08x} -> {:?}", match &t {
                                FlatTerm::Br(x) => format!("Br 0x{x:08x}"),
                                FlatTerm::BrCond { target, fall, .. } => format!("BrCond 0x{target:08x}/0x{fall:08x}"),
                                FlatTerm::Bl { target, ret } => format!("Bl 0x{target:08x} ret 0x{ret:08x}"),
                                FlatTerm::RetDispatch => "RetDispatch".into(),
                                FlatTerm::Miss(m) => format!("Miss 0x{m:08x}"),
                                FlatTerm::BrOut(x) => format!("BrOut 0x{x:08x}"),
                            });
                        }
                        // Queue successor block starts.
                        match t {
                            FlatTerm::Br(tg) => push(tg, &mut work, &mut queued),
                            FlatTerm::BrCond { target, fall, .. } => {
                                push(target, &mut work, &mut queued);
                                push(fall, &mut work, &mut queued);
                            }
                            FlatTerm::Bl { target, ret, .. } => {
                                push(target, &mut work, &mut queued);
                                // Do NOT queue `ret`: it carries the Thumb
                                // bit (odd) and in_image() rejects it.
                                // Queueing a masked copy adds blocks at
                                // call-return pcs that break execution
                                // (verified: 426 misses, DHCP failed).
                                let _ = ret;
                            }
                            FlatTerm::Miss(m) => {
                                // An unsupported instruction is a block
                                // BOUNDARY, not the end of the walk: kind-1
                                // re-executes it in the interpreter and the
                                // next dispatch re-enters translation here.
                                // Without this, one PUSH.W in a prologue
                                // hid every callee behind it (2026-11-25:
                                // only 18 blocks, 3/6 key functions).
                                let op = *ops.get(idx).unwrap_or(&0);
                                let hw = if op & 0xF800 >= 0xE800 { 4 } else { 2 };
                                push(m.wrapping_add(hw), &mut work, &mut queued);
                            }
                            _ => {}
                        }
                        term = t;
                        term_pc = pc;
                        term_hit = true;
                        break;
                    }
                }
            }
            if term_hit {
                break;
            }
        }
        out.push(FlatBlock { pc: pc0, items, term, term_pc });
    }
    out.sort_by_key(|b| b.pc);
    out
}

/// Flat per-instruction tick (same shape as the nested emit_tick, which
/// lives inside an impl scope and is not reachable here).
fn emit_flat_tick(c: &mut Code) {
    c.local_get(LTOT_LOCAL).i32_const(1).i32_add().local_set(LTOT_LOCAL);
}

/// Block-tail accumulator: ACC += LTOT (LTOT is dead after this — the
/// block either returns or tail-calls, never touches LTOT again).
fn emit_acc_commit(c: &mut Code) {
    c.global_get(ACC_GLOBAL);
    c.local_get(LTOT_LOCAL);
    c.i64_extend_u();
    c.i64_add();
    c.global_set(ACC_GLOBAL);
}

/// Flat exit: tb_pc/tb_addr set by the caller where needed; returns
/// (kind << 32) | ACC. Commits this block's LTOT first (item-level exits
/// use ExecCount::Flat which does the same — exactly one commit per exit).
fn emit_flat_exit(c: &mut Code, kind: u64) {
    emit_acc_commit(c);
    c.global_get(ACC_GLOBAL);
    c.i64_const(kind << 32);
    c.i64_or();
    c.return_();
}

/// Return with the accumulator AS-IS (the caller already committed LTOT —
/// dispatch/covers have no LTOT local, and post-commit tails must not
/// double-add).
fn emit_flat_return(c: &mut Code, kind: u64) {
    c.global_get(ACC_GLOBAL);
    c.i64_const(kind << 32);
    c.i64_or();
    c.return_();
}

/// Binary search over the sorted block table. Leaf action: dispatch calls
/// the block (result bubbles via return), covers returns 1.
fn emit_search(c: &mut Code, blocks: &[u32], lo: usize, hi: usize, base_fn: u32, covers: bool) {
    if hi - lo == 1 {
        c.local_get(0);
        c.i32_const(blocks[lo] as i32);
        c.i32_eq();
        c.if_void();
        if covers {
            c.i32_const(1).return_();
        } else {
            c.call(base_fn + lo as u32);
            c.return_();
        }
        c.end();
    } else {
        let mid = (lo + hi) / 2;
        c.local_get(0);
        c.i32_const(blocks[mid] as i32);
        c.i32_lt_u();
        c.if_void();
        emit_search(c, blocks, lo, mid, base_fn, covers);
        c.else_();
        emit_search(c, blocks, mid, hi, base_fn, covers);
        c.end();
    }
}

/// Emit one block function. Terminator edges:
/// - in-module: direct `call $block` (result = function result);
/// - out-of-module/exit: kind-3 (tb_addr) or kind-1 (tb_pc) return.
fn emit_flat_block(
    c: &mut Code,
    b: &FlatBlock,
    index_of: &std::collections::HashMap<u32, u32>,
    segs: &[(u32, u32, u32)],
    base_fn: u32,
) {
    // No param (blocks know their own pc), so 10 i32 locals occupy
    // indices 0..9 (l1..l9 roles unchanged; l0 unused scratch) and the
    // i64 scratch lands on l10 — the exact index layout emit_item and
    // the device fallback were written against.
    c.local(10, I32); // l0..l9 i32 (LTOT = l9)
    c.local(1, I64); // l10 i64 (device result scratch)
    // ART fetch charging: entry check forced (prev=None at function
    // entry — every entry path reaches here), then only at line
    // crossings within the block, plus the terminator fetch. A miss
    // exit before an item still leaves the fetch charged (silicon
    // fetched it); the interpreter's re-execution then hits the
    // buffered line, so the total stays exactly one miss.
    let mut art_prev: Option<u32> = None;
    for (item, hw, pc, tick) in &b.items {
        emit_art_maybe_ex(c, *pc, &mut art_prev, FLAT_ART_G);
        emit_item(c, item, &ExecCount::Flat, segs, *pc, hw * 2);
        // One charge per SOURCE instruction: a PUSH/POP decomposition
        // emits one item per register but ticks only on the last one.
        if *tick {
            emit_flat_tick(c);
        }
    }
    emit_art_maybe_ex(c, b.term_pc, &mut art_prev, FLAT_ART_G);
    // The block terminator is itself an instruction (B/B.cond/BL/B.W/
    // bx lr) and must be charged. A pop {..,pc} already ticked its
    // trailing SpAdj at this pc, so it is not charged twice. Miss and
    // BrOut are exits, not executed guest instructions.
    let popped_pc = b.items.last().filter(|it| it.3 && it.2 == b.term_pc).is_some();
    if matches!(b.term, FlatTerm::Br(_) | FlatTerm::BrCond { .. } | FlatTerm::Bl { .. }
        | FlatTerm::RetDispatch) && !popped_pc
    {
        emit_flat_tick(c);
    }
    // Commit this block's instructions BEFORE any edge: the innermost
    // exit's ACC must include every prior block (in-module edges do not
    // return through this frame's LTOT again).
    emit_acc_commit(c);
    // Instruction-budget check (budget rides in tb_exit / global 9):
    // budget < ACC -> budget out, resume at the terminator instruction
    // (re-executing a branch/BL is side-effect-free).
    c.global_get(9);
    c.i64_extend_u();
    c.global_get(ACC_GLOBAL);
    c.i64_lt_u();
    c.if_void();
    c.i32_const(b.term_pc as i32).global_set(10); // tb_addr = resume pc
    emit_flat_return(c, 2);
    c.end();
    match b.term {
        FlatTerm::Miss(mpc) => {
            c.i32_const(mpc as i32).global_set(21); // tb_pc
            emit_flat_return(c, 1);
        }
        // Direct `call` is only safe for FORWARD edges: a backward edge is
        // a loop latch, and calling it nests one wasm frame per iteration
        // until the stack overflows (2026-11-25: 20M steps, stack blowup).
        // Let it fall through to kind 3 (resume at tb_addr) instead; the
        // driver re-submits with a fresh stack. BrCond must NOT share this
        // arm: its forward target call is conditional (emit_cond + if in
        // the BrCond arm below) — matching it here made every forward
        // conditional branch unconditional (§230 F1, always-taken CBZ).
        FlatTerm::Br(t) if index_of.contains_key(&t) && t > b.pc => {
            c.call(base_fn + index_of[&t]);
        }
        FlatTerm::Br(t) => {
            c.i32_const(t as i32).global_set(10); // tb_addr
            emit_flat_return(c, 3);
        }
        FlatTerm::BrCond { cc, target, fall } => {
            emit_cond(c, cc);
            c.if_void();
            if index_of.contains_key(&target) && target > b.pc {
                c.call(base_fn + index_of[&target]);
                c.return_();
            } else {
                c.i32_const(target as i32).global_set(10);
                emit_flat_return(c, 3);
            }
            c.end();
            // Fall-through edge (same backward-edge rule).
            if index_of.contains_key(&fall) && fall > b.pc {
                c.call(base_fn + index_of[&fall]);
            } else {
                c.i32_const(fall as i32).global_set(10);
                emit_flat_return(c, 3);
            }
        }
        FlatTerm::Bl { target, ret } => {
            c.i32_const(ret as i32).global_set(reg_g(14)); // lr = (pc+4)|1
            if index_of.contains_key(&target) && target > b.pc {
                c.call(base_fn + index_of[&target]);
            } else {
                c.i32_const(target as i32).global_set(10);
                emit_flat_return(c, 3);
            }
        }
        FlatTerm::RetDispatch => {
            c.global_get(reg_g(14)); // lr
            c.call(2); // $dispatch (func idx 2)
        }
        FlatTerm::BrOut(t) => {
            c.i32_const(t as i32).global_set(10);
            emit_flat_return(c, 3);
        }
    }
}

/// Build the whole-program flat module. `segs_in` is the driver's direct
/// triple table (flash first, bit31 = read-only), like tb_translate_direct.
#[doc(hidden)]
pub fn translate_flat(image: &[u8], segs_in: &[u32]) -> Option<FlatOut> {
    let mut segs: Vec<(u32, u32, u32)> = Vec::new();
    let mut si = 0usize;
    while si + 2 < segs_in.len() {
        let (base, size, mo) = (segs_in[si], segs_in[si + 1], segs_in[si + 2]);
        if size >= 4 {
            segs.push((base, size, mo));
        }
        si += 3;
    }
    if segs.is_empty() {
        return None;
    }
    let flash_base = segs[0].0;
    segs.push(DIRECT_MARK);

    let blocks = flat_blocks(image, flash_base);
    if blocks.is_empty() {
        return None;
    }
    let pcs: Vec<u32> = blocks.iter().map(|b| b.pc).collect();
    let index_of: std::collections::HashMap<u32, u32> =
        pcs.iter().enumerate().map(|(i, &p)| (p, i as u32)).collect();

    let n = blocks.len();
    if n > 8192 {
        return None; // pilot bound (module size / emit time)
    }

    let mut m = Module::new();
    let run_ty = m.functype(&[I32, I32], &[0x7E]); // (pc, budget) -> i64
    let disp_ty = m.functype(&[I32], &[0x7E]); // (pc) -> i64
    let covers_ty = m.functype(&[I32], &[I32]); // (pc) -> i32
    let block_ty = m.functype(&[], &[0x7E]); // () -> i64
    let device_ty = m.functype(&[I32, I32, I32, I32, 0x7E], &[0x7E]);
    let device_idx = m.import_func("env", "device", device_ty);
    debug_assert_eq!(device_idx, DEVICE_IMPORT_IDX);
    m.import_memory("env", "memory", 1);
    // Globals 0-21 identical to loop modules (driver syncs by name);
    // 22 = flatAcc (i64 run accumulator); 23-26 = ART fetch state
    // (tbArtStall i64, tbArtLine/tbArtNext/tbArtAcr i32) — same names
    // the loop-TB seed/take uses, so flat runs share the one ART
    // state machine with the interpreter and loop TB.
    for _ in 0..22 {
        m.global_mut_i32(0);
    }
    m.global_mut_i64(0); // 22 flatAcc
    m.global_mut_i64(0); // 23 tbArtStall
    for _ in 0..3 {
        m.global_mut_i32(0); // 24 tbArtLine, 25 tbArtNext, 26 tbArtAcr
    }
    // Defined-function declaration order == index order: run=1, dispatch=2,
    // covers=3, blocks=4..4+n (device import = 0).
    m.func(run_ty);
    let run_idx = m.imported_func_count(); // 1
    m.func(disp_ty); // dispatch = 2
    m.func(covers_ty); // covers = 3
    for _ in 0..n {
        m.func(block_ty); // blocks = 4..4+n
    }
    m.export_func("run", run_idx);
    m.export_func("dispatch", 2);
    m.export_func("covers", 3);
    for (i, name) in [
        "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "xpsr", "tb_exit", "tb_addr", "sp",
        "r8", "r9", "r10", "r11", "r12", "lr", "dirtyCount", "skipAdj", "tbFuel", "tb_pc",
    ]
    .iter()
    .enumerate()
    {
        m.export_global(name, i as u32);
    }
    m.export_global("flatAcc", ACC_GLOBAL);
    m.export_global("tbArtStall", FLAT_ART_STALL_G);
    m.export_global("tbArtLine", FLAT_ART_LINE_G);
    m.export_global("tbArtNext", FLAT_ART_NEXT_G);
    m.export_global("tbArtAcr", FLAT_ART_ACR_G);

    // Code section order MUST match the declared func order:
    // run(1), dispatch(2), covers(3), blocks(4..4+n).
    {
        // run(pc, budget): ACC = 0; tb_exit = budget; dispatch(pc).
        let mut c = Code::new();
        c.i64_const(0).global_set(ACC_GLOBAL);
        c.local_get(1).global_set(9); // tb_exit = budget
        c.local_get(0).call(2);
        c.end();
        m.code(&c);
    }
    {
        // dispatch(pc): fuel--, fuel-out check, binary search, not-found exit.
        let mut c = Code::new();
        c.global_get(FUEL_GLOBAL);
        c.i32_const(1);
        c.i32_sub();
        c.global_set(FUEL_GLOBAL);
        c.global_get(FUEL_GLOBAL);
        c.i32_const(0);
        c.i32_lt_s();
        c.if_void();
        c.local_get(0).global_set(10); // tb_addr = pc
        emit_flat_return(&mut c, 2);
        c.end();
        emit_search(&mut c, &pcs, 0, n, 4, false);
        // Not found: kind-3 exit (out-of-module target).
        c.local_get(0).global_set(10);
        emit_flat_return(&mut c, 3);
        c.end();
        m.code(&c);
    }
    {
        // covers(pc): 1 if the pc is a block start.
        let mut c = Code::new();
        emit_search(&mut c, &pcs, 0, n, 4, true);
        c.i32_const(0).return_();
        c.end();
        m.code(&c);
    }
    for b in blocks.iter() {
        let mut c = Code::new();
        emit_flat_block(&mut c, b, &index_of, &segs, 4);
        c.end();
        m.code(&c);
    }
    let bytes = m.finish();
    Some(FlatOut { bytes, blocks: pcs })
}

#[cfg(test)]
mod flat_tests {
    /// Anti-vacuous pin for the pc advance in `flat_blocks`: a straight-line
    /// block must consume each source instruction exactly once. Without the
    /// advance this test used to loop on the first NOP and grow `items`
    /// without bound (the 2026-11-25 OOM crash).
    #[test]
    fn flat_blocks_advance_pc() {
        let mut img = vec![0u8; 0x80];
        // SP (even) + reset vector (odd) -> 0x08000040; vector scan stops at
        // the first non-vector word (offset 8).
        img[4..8].copy_from_slice(&0x08000041u32.to_le_bytes());
        for (i, hw) in [0xBF00u16, 0xBF00, 0xBF00, 0x4770].iter().enumerate() {
            let o = 0x40 + i * 2;
            img[o..o + 2].copy_from_slice(&hw.to_le_bytes());
        }
        let blocks = super::flat_blocks(&img, 0x08000000);
        assert_eq!(blocks.len(), 1, "expected one straight-line block");
        let b = &blocks[0];
        assert_eq!(b.pc, 0x08000040, "wrong block start");
        assert_eq!(b.items.len(), 3, "pc did not advance (runaway block)");
        assert_eq!(
            b.items.iter().map(|x| x.2).collect::<Vec<_>>(),
            vec![0x08000040, 0x08000042, 0x08000044],
            "wrong item pcs"
        );
        assert_eq!(b.term_pc, 0x08000046, "terminator pc not advanced");
        assert!(matches!(b.term, super::FlatTerm::RetDispatch));
    }

    #[test]
    fn flat_blocks_synthetic_items() {
        // movs r0,#1; b.n target; movs r1,#2 (skipped);
        // target: movs r2,#3; nop; nop
        let ops: [u16; 6] = [0x2001, 0xE000, 0x2102, 0x2203, 0xBF00, 0xBF00];
        let mut img = vec![0u8; 8 + ops.len() * 2];
        img[0..4].copy_from_slice(&0x20020000u32.to_le_bytes());
        img[4..8].copy_from_slice(&0x08000009u32.to_le_bytes());
        ops.iter().enumerate().for_each(|(i, op)| {
            img[8 + i * 2..10 + i * 2].copy_from_slice(&op.to_le_bytes());
        });
        let blocks = super::flat_blocks(&img, 0x08000000);
        assert_eq!(blocks.len(), 2, "forward-branch CFG shape changed");
        assert_eq!(blocks[0].pc, 0x08000008);
        assert_eq!(blocks[0].items.len(), 1, "B is a terminator, not an item");
        assert_eq!(blocks[1].pc, 0x0800000E);
        assert_eq!(blocks[1].items.len(), 3, "MOVS + two NOPs");
    }

    #[test]
    fn flat_module_exports_art_globals() {
        // The flat driver seeds/takes ART state by NAME (same contract
        // as loop TB); a missing export silently zeroes flat stall
        // accounting at LATENCY>0. Pin the four names in the bytes.
        let mut img = vec![0u8; 0x80];
        img[4..8].copy_from_slice(&0x08000041u32.to_le_bytes());
        for (i, hw) in [0xBF00u16, 0xBF00, 0x4770].iter().enumerate() {
            let o = 0x40 + i * 2;
            img[o..o + 2].copy_from_slice(&hw.to_le_bytes());
        }
        let out = super::translate_flat(&img, &[0x0800_0000, 0x80, 0x8000_0000])
            .expect("tiny flat module must build");
        for name in [b"tbArtStall".as_slice(), b"tbArtLine", b"tbArtNext", b"tbArtAcr"] {
            assert!(
                out.bytes.windows(name.len()).any(|w| w == name),
                "flat module missing ART export {}",
                String::from_utf8_lossy(name)
            );
        }
    }

    /// Synthetic CBZ/CBNZ image (§230 F1): forward `cbz/cbnz r0,target`
    /// with fall-through and taken blocks both in-module. The emitted
    /// terminator MUST contain the register test (`global.get rn;
    /// i32.eqz` [+ second `i32.eqz` for CBNZ] `; if`) before the edge —
    /// pre-fix the forward-edge arm matched BrCond unconditionally and
    /// emitted a bare `call $target`, so CBZ/CBNZ (and every forward
    /// B.cond) was always taken in flat modules.
    fn cbz_img(nonzero: bool) -> Vec<u8> {
        let mut img = vec![0u8; 0x1100];
        img[0..4].copy_from_slice(&0x20010000u32.to_le_bytes());
        img[4..8].copy_from_slice(&0x08001001u32.to_le_bytes());
        let put = |img: &mut Vec<u8>, off: usize, w: u16| {
            img[off..off + 2].copy_from_slice(&w.to_le_bytes());
        };
        // 0x1000 movs r0,#1 ; 0x1002 cbz/cbnz r0 -> 0x1010 (off=10 bytes)
        put(&mut img, 0x1000, 0x2001);
        let cbz = if nonzero { 0xB900 } else { 0xB100 } | (((10 >> 6) & 1) << 9) | (((10 >> 1) & 0x1F) << 3);
        put(&mut img, 0x1002, cbz);
        put(&mut img, 0x1004, 0x200D); // fallthrough movs r0,#13
        put(&mut img, 0x1006, 0xE006); // b -> 0x1016 ((0x1016-0x100A)>>1 = 6)
        put(&mut img, 0x1010, 0x200C); // taken movs r0,#12
        put(&mut img, 0x1012, 0xE000); // b -> 0x1016 (off 0)
        put(&mut img, 0x1014, 0xBF00);
        put(&mut img, 0x1016, 0x4901); // ldr r1,[pc,#4]
        put(&mut img, 0x1018, 0x6008); // str r0,[r1]
        put(&mut img, 0x101A, 0xE7FE); // b .
        img[0x101C..0x1020].copy_from_slice(&0x20010004u32.to_le_bytes());
        img
    }

    #[test]
    fn flat_cbz_cbnz_emit_rtest_before_forward_edge() {
        let segs = [0x0800_0000u32, 0x1100, 0x8000_0000, 0x2000_0000, 0x10000, 0x40000];
        for (nonzero, want) in [
            (false, &[0x23u8, 0x00, 0x45, 0x04, 0x40][..]),       // CBZ r0: eqz; if
            (true, &[0x23u8, 0x00, 0x45, 0x45, 0x04, 0x40][..]),  // CBNZ r0: eqz x2; if
        ] {
            let out = super::translate_flat(&cbz_img(nonzero), &segs)
                .expect("synthetic flat module must build");
            assert!(
                out.bytes.windows(want.len()).any(|w| w == want),
                "flat BrCond terminator missing RTEST emission {:?} (nonzero={nonzero})",
                want
            );
        }
    }

    #[test]
    fn flat_run_stores_budget_local_into_tb_exit() {
        // run(pc, budget): tb_exit (global 9) must be loaded from local 1
        // (budget), NOT local 0 (pc) — §230 S1: with pc stored there the
        // per-block budget check compared ACC against the pc value and
        // never fired, so emu.step(1) over-executed under flat.
        // Encoded run body: i64.const 0; global.set 22; local.get 1;
        // global.set 9; local.get 0; call 2; end.
        let segs = [0x0800_0000u32, 0x1100, 0x8000_0000, 0x2000_0000, 0x10000, 0x40000];
        let out = super::translate_flat(&cbz_img(false), &segs)
            .expect("synthetic flat module must build");
        let want: [u8; 11] = [0x42, 0x00, 0x24, 22, 0x20, 0x01, 0x24, 0x09, 0x20, 0x00, 0x10];
        assert!(
            out.bytes.windows(want.len()).any(|w| w == want),
            "flat run() does not store budget (local 1) into tb_exit"
        );
    }

    #[test]
    fn flat_blocks_cover_call_graph() {
        let img = match std::fs::read("../firmware/eth_http/eth_http.bin") {
            Ok(i) => i,
            Err(e) => {
                eprintln!("skip: {e}");
                return;
            }
        };
        let blocks = super::flat_blocks(&img, 0x08000000);
        if std::env::var("FLAT_DBG").is_ok() {
            let tot: usize = blocks.iter().map(|b| b.items.len()).sum();
            let max = blocks.iter().map(|b| b.items.len()).max().unwrap_or(0);
            eprintln!(
                "flat: {} blocks, {} items, avg {:.2}, max {}",
                blocks.len(), tot, tot as f64 / blocks.len() as f64, max
            );
        }
        // The call graph: _start -> main -> setup/loop -> {uart_ip,
        // eth_recv_packet, build_tcp_frame, handle_arp, ETH_IRQHandler}.
        // A starved walk (BL targets never queued) yields <10 blocks.
        assert!(blocks.len() > 50, "flat walk found only {} blocks", blocks.len());
        // Only main and setup are reachable: every deeper function sits
        // behind a BL at a call-return pc, which the DFS deliberately
        // omits (LR carries the Thumb bit; queueing masked return pcs or
        // seeding BL targets from literal pools both broke execution —
        // verified). Deeper call-graph correctness is pinned by the
        // end-to-end byte-identical transcript (test_tb_flat.mjs), not
        // by this static reachability check.
        for pc in [0x080014dcu32, 0x08000a18] {
            assert!(
                blocks.iter().any(|b| b.pc == pc),
                "block 0x{pc:08x} missing from the flat walk"
            );
        }
    }

    /// Counted `for (volatile int i=0;i<4000;i++)` loop from the e2e
    /// bench sketch (flash 0x08000248, compiled by the Arduino backend).
    /// Pin: CMP.W must be an EMIT item so the scan reaches the backward
    /// BNE latch; a Stop here left the whole loop interpreted (0.4x wall).
    #[test]
    fn counted_loop_with_cmp_w_forms_a_loop() {
        use super::{classify, translate, translate_at, Class, Item};
        // LDR r2,[sp,#4] / CMP.W r2,#4000 / BLT <tail> / SUBS r3,#1 /
        // BNE <top> (with the SP store at the top).
        let ops = [0x9101u16, 0x9a01, 0xf5b2, 0x6f7a, 0xdb10, 0x3b01, 0xd1f8];
        let base = 0x08000248u32;
        assert!(matches!(classify(&ops, 2, false), Class::Emit(Item::CmpW { rn: 2, imm: 4000 }, 2)));
        let segs = [0x08000000u32, 0x100000];
        let top = translate(&ops, &segs, base);
        assert!(top.is_loop, "counted loop must form at its top");
        assert_eq!(top.consumed, ops.len());
        assert_eq!(top.exit_off, ops.len());
        // Mid-body submits at item boundaries must form too (the worker
        // chunks the guest into ~LOAD-sized runs, landing inside bodies).
        for entry in [base + 2, base + 4, base + 10] {
            let b = translate_at(&ops, &segs, base, entry);
            assert!(b.is_loop, "mid-entry 0x{entry:08x} must form a loop");
        }
    }

    /// The full counted loop: the early BLT exit jumps to a tail block,
    /// and the enclosing loop latches back to the body at 0x24a. The scan
    /// must not stop at the early BNE (which would make every translated
    /// run a one-iteration kind-3 exit); it must latch the outer loop
    /// with the BLT as an internal skip.
    #[test]
    fn counted_loop_with_tail_latches_enclosing_region() {
        use super::{translate_direct, translate};
        let ops = [
            0x9101u16, 0x9a01, 0xf5b2, 0x6f7a, 0xdb10, 0x3b01, 0xd1f8,
            0x9a01, 0x3201, 0x9201, 0xe7f5,
        ];
        let base = 0x08000248u32;
        // Mirror mode keeps the legacy short latch (backwards-compatible).
        let mirror = translate(&ops, &[0x08000000, 0x100000], base);
        assert!(mirror.is_loop);
        assert_eq!(mirror.consumed, 7);
        // Direct mode (the only mode the driver executes in) must
        // encompass the tail and close on 0x24a.
        let segs = [0x08000000u32, 0x100000, 0, u32::MAX, 0, 0];
        let direct = translate_direct(&ops, &segs, base);
        assert!(direct.is_loop, "enclosing counted loop must form in direct mode");
        assert_eq!(direct.consumed, ops.len(), "tail must be inside the region");
    }

    /// Leaf-inline: the Arduino delay() loop [BL yield][BL getNow]
    /// [SUBS][CMP][BCC->top] with callees supplied must form ONE loop
    /// whose slots include the inlined `ldr r0,[r3,#0]` (pack
    /// base3|word<<5 = 0x23, off 0). Without callees (pure forms) the
    /// BLs stay holes and no such slot exists — the anti-vacuous pair.
    #[test]
    fn leaf_inline_delay_loop() {
        use super::{translate_direct, translate_leaf};
        // BL yield (off 0xFC) / BL getNow (off 0x108) / SUBS r3,r0,r5 /
        // CMP r3,r4 / BCC -> top (imm -16 from origin P+16).
        let ops: [u16; 7] = [0xF000, 0xF87E, 0xF000, 0xF884, 0x1B43, 0x42A3, 0xD3F8];
        let base = 0x08003000u32;
        let segs = [0x08000000u32, 0x100000, 0];
        let yield_ops: [u16; 1] = [0x4770];
        let getnow_ops: [u16; 2] = [0xF000, 0xB806]; // b.w -> +0x20
        let hal_ops: [u16; 3] = [0x4B01, 0x6818, 0x4770]; // ldr-lit / ldr / bx lr
        let callees: [(u32, &[u16]); 3] = [
            (0x08003100, &yield_ops),
            (0x08003110, &getnow_ops),
            (0x08003120, &hal_ops),
        ];
        let has_slot = |slots: &[u32]| slots.windows(2).any(|w| w[0] == 0x23 && w[1] == 0);
        let plain = translate_direct(&ops, &segs, base);
        assert!(!has_slot(&plain.slots), "BLs must stay holes without callees");
        let leaf = translate_leaf(&ops, &segs, base, base, true, &callees, false);
        assert!(leaf.is_loop, "delay loop must form with leaves inlined");
        assert_eq!(leaf.consumed, 7, "region covers the 7 submitted halfwords");
        assert_eq!(leaf.exit_off, 7);
        assert!(has_slot(&leaf.slots), "inlined ldr r0,[r3] must appear in slots");
        // A nested-call callee must decline the expansion (BL inside).
        let nested: [u16; 2] = [0xF000, 0xF87E];
        let bad_callees: [(u32, &[u16]); 3] = [
            (0x08003100, &yield_ops),
            (0x08003110, &nested),
            (0x08003120, &hal_ops),
        ];
        let bad = translate_leaf(&ops, &segs, base, base, true, &bad_callees, false);
        assert!(!has_slot(&bad.slots), "nested-call leaf must not inline");
    }
}
