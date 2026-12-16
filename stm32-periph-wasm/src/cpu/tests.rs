//! Native bring-up tests for the WASM-native Thumb-2 CPU.
//!
//! These run the real firmware binaries through `WasmCpu` + the real
//! peripheral model (SVD map) without any JS/Unicorn involvement, so the
//! edit-compile-debug loop stays inside `cargo test`. They deliberately do
//! NOT call `tick_n` (no INSTRUCTION_COUNT movement) and only drain their
//! own UART output, so they are independent of the other (parallel) tests.
//! The two tests serialize on `BOOT_LOCK` because they share the process
//! `SYS` instance.

use super::{Cpu, mem::FlatMemory};
use super::mem::Memory;
use crate::system::WasmSystem;

static BOOT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn lock_boot() -> std::sync::MutexGuard<'static, ()> {
    BOOT_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn boot(bin: &[u8]) -> (Cpu, FlatMemory) {
    assert!(bin.len() >= 8);
    let sp = u32::from_le_bytes([bin[0], bin[1], bin[2], bin[3]]);
    let pc = u32::from_le_bytes([bin[4], bin[5], bin[6], bin[7]]);
    assert!(sp != 0 && pc != 0, "bad vector table");
    // Install a fresh SVD system as the process instance (what init_svd
    // does on the JS path; called directly here to stay test-local).
    let sys = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys);
    let mut cpu = Cpu::new(sp, pc | 1);
    let mut mem = FlatMemory::new(0x100000, 0x20000);
    mem.load(bin, 0x08000000);
    assert_eq!(mem.read32(0x08000000), sp, "flash load failed");
    // drain stale UART
    let _ = crate::system::get_uart_output().lock().unwrap().clone();
    crate::system::get_uart_output().lock().unwrap().clear();
    (cpu, mem)
}

fn no_fault(cpu: &Cpu, mem: &FlatMemory) {
    assert!(
        cpu.fault.is_none(),
        "cpu faulted: pc={:08x} op1={:04x} op2={:04x} len={}",
        cpu.fault.map(|f| f.pc).unwrap_or(0),
        cpu.fault.map(|f| f.op1).unwrap_or(0),
        cpu.fault.map(|f| f.op2).unwrap_or(0),
        cpu.fault.map(|f| f.len).unwrap_or(0),
    );
    assert_eq!(
        mem.bad.get(),
        None,
        "bad memory access at pc={:08x}",
        cpu.regs.r[15] & !1
    );
}

#[test]
fn blinky_boots_and_blinks() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    let mut uart = String::new();
    let mut on = false;
    let mut off = false;
    for _ in 0..30 {
        let done = cpu.run(sys, &mut mem, 1_000_000);
        uart.push_str(&crate::system::get_uart_output().lock().unwrap().clone());
        crate::system::get_uart_output().lock().unwrap().clear();
        let odr = mem.read32(0x40020014);
        if odr & 0x20 != 0 {
            on = true;
        } else {
            off = true;
        }
        no_fault(&cpu, &mem);
        if uart.contains("tick 2") && on && off {
            break;
        }
        assert!(done > 0, "cpu stopped making progress");
    }
    assert!(uart.contains("=== Blinky ==="), "no banner: {uart:?}");
    assert!(uart.contains("tick 0"), "no ticks: {uart:?}");
    assert!(on && off, "PA5 never toggled");
}

#[test]
fn eth_http_dhcp_offer_parse() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/eth_http/eth_http.bin"));
    let sys = crate::sys();
    // Offer/Ack captured from a live netsim run (XID is the firmware's fixed
    // 0x87654321, so they replay deterministically). Regenerate via
    // `node site/save_rx.mjs` if netsim's replies change.
    let offer = include_bytes!("../../../site/testdata_offer.bin");
    let ack = include_bytes!("../../../site/testdata_ack.bin");
    let mut n_tx = 0u32;
    let mut uart = String::new();
    for _ in 0..300 {
        cpu.run(sys, &mut mem, 200_000);
        no_fault(&cpu, &mem);
        if crate::system::eth_is_tx_poll() {
            let desc = crate::system::eth_get_tx_desc_addr();
            let tdes0 = mem.read32(desc);
            let tdes1 = mem.read32(desc + 4);
            if tdes0 & 0x80000000 != 0 {
                let len = (tdes0 & 0x3FFF) as usize;
                mem.write32(desc, (tdes0 & !0x80000000) | 0x20000000);
                crate::system::eth_clear_tx_poll();
                crate::system::eth_set_done(1);
                let f = mem.read32(0x20000620);
                mem.write32(0x20000620, f | 1);
                if len > 0 {
                    // DHCP (UDP dport 67): 1st TX = Discover -> Offer,
                    // 2nd TX = Request -> Ack.
                    let buf = tdes1;
                    let udp_dport =
                        (mem.read8(buf + 36) as u16) << 8 | mem.read8(buf + 37) as u16;
                    if udp_dport == 67 {
                        n_tx += 1;
                        let reply = if n_tx == 1 { &offer[..] } else { &ack[..] };
                        for (i, &b) in reply.iter().enumerate() {
                            mem.write8(0x20000660 + i as u32, b);
                        }
                        mem.write32(0x20000630, (reply.len() as u32) << 16);
                        mem.write32(0x20000628, 0);
                        mem.write32(0x2000062c, reply.len() as u32);
                        let f2 = mem.read32(0x20000620);
                        mem.write32(0x20000620, f2 | 2);
                        crate::system::eth_clear_rx_poll();
                        crate::system::eth_set_done(2);
                    }
                }
            } else {
                crate::system::eth_clear_tx_poll();
                crate::system::eth_set_done(1);
            }
        }
        uart.push_str(&crate::system::get_uart_output().lock().unwrap().clone());
        crate::system::get_uart_output().lock().unwrap().clear();
        if uart.contains("DHCP Ack") {
            return;
        }
        if uart.contains("DHCP failed") || uart.contains("TX timeout") {
            panic!("round failed: {uart:?}");
        }
    }
    panic!("no DHCP Ack, uart: {uart:?}");
}

#[test]
fn eth_http_reaches_dhcp_discover() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/eth_http/eth_http.bin"));
    let sys = crate::sys();
    let mut uart = String::new();
    for _ in 0..40 {
        let done = cpu.run(sys, &mut mem, 1_000_000);
        uart.push_str(&crate::system::get_uart_output().lock().unwrap().clone());
        crate::system::get_uart_output().lock().unwrap().clear();
        no_fault(&cpu, &mem);
        if uart.contains("DHCP Discover") {
            break;
        }
        assert!(done > 0, "cpu stopped making progress");
    }
    assert!(uart.contains("DHCP Discover"), "no discover: {uart:?}");
}













#[test]
fn exception_svc_roundtrip() {
    let _g = lock_boot();
    // Minimal image in RAM (executable here): main does SVC #0 then loops;
    // SVC handler (vector 11) bumps a counter and returns via EXC_RETURN.
    // Layout: vector table at 0x20000000 is NOT used (CPU vectors come from
    // flash VTOR); instead point VTOR at RAM by writing the model SCB? The
    // model SCB defaults VTOR=0x08000000, so install vectors in flash image.
    let mut img = vec![0u8; 0x200];
    // SP=0x20002000, reset PC=0x08000100
    img[0..4].copy_from_slice(&0x20002000u32.to_le_bytes());
    img[4..8].copy_from_slice(&0x08000100u32.to_le_bytes());
    // SVC vector (11) -> handler at 0x08000110
    img[11 * 4..11 * 4 + 4].copy_from_slice(&0x08000111u32.to_le_bytes());
    // main at 0x100: svc #0 (0xDF00), then b.n loop (0xE7FE)
    img[0x100] = 0x00;
    img[0x101] = 0xDF;
    img[0x102] = 0xFE;
    img[0x103] = 0xE7;
    // handler at 0x110: ldr r0, [pc, #8] (counter addr); ldr r1,[r0]; adds r1,#1;
    // str r1,[r0]; bx lr. Counter at 0x130.
    // 0x110: 4802 (ldr r0,[pc,#8] -> 0x11C); 0x112: 6801 (ldr r1,[r0]); 0x114: 3101 (adds r1,#1)
    // 0x116: 6001 (str r1,[r0]); 0x118: 4770 (bx lr); 0x11A: bf00; 0x11C: 00 01 00 20
    let h: [u8; 16] = [0x02, 0x48, 0x01, 0x68, 0x01, 0x31, 0x01, 0x60, 0x70, 0x47, 0x00, 0xBF, 0x00, 0x01, 0x00, 0x20];
    img[0x110..0x120].copy_from_slice(&h);
    // counter at 0x20001000? use RAM 0x20001000 (in 128K SRAM).
    // patch handler literal to point there:
    img[0x11C..0x120].copy_from_slice(&0x20001000u32.to_le_bytes());
    let (mut cpu, mut mem) = boot(&img);
    // VTOR is 0x08000000 by default: vectors above are in flash image ✓.
    // SP/PC already at reset vector from boot():
    assert_eq!(cpu.regs.r[13], 0x20002000);
    assert_eq!(cpu.regs.r[15] & !1, 0x08000100);
    cpu.deliver_irqs = true;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    assert!(cpu.fault.is_none(), "fault: {:?}", cpu.fault);
    // SVC handler should have run exactly once (counter==1) and main resumed
    // into its branch-to-self loop at 0x102.
    assert_eq!(mem.read32(0x20001000), 1, "SVC handler did not run");
    assert_eq!(cpu.regs.r[15] & !1, 0x08000102, "did not resume after SVC");
    assert_eq!(cpu.ipsr, 0, "still in handler mode");
}

#[test]
fn svc_stacked_pc_is_even() {
    let _g = lock_boot();
    // Silicon stacks PC with bit0 CLEAR (the architectural PC is even;
    // the Thumb state lives in xPSR.T). TF-M's SPM SVC integrity check
    // reads byte[stackedPC-2] (the SVC imm8) and panics when bit0 is
    // set (it lands on the 0xDF opcode byte instead). Handler here
    // stores the stacked PC to RAM; it must be svc_addr+2, even.
    let mut img = vec![0u8; 0x200];
    img[0..4].copy_from_slice(&0x20002000u32.to_le_bytes());
    img[4..8].copy_from_slice(&0x08000100u32.to_le_bytes());
    img[11 * 4..11 * 4 + 4].copy_from_slice(&0x08000111u32.to_le_bytes());
    img[0x100] = 0x00;
    img[0x101] = 0xDF; // svc #0 at 0x08000100
    img[0x102] = 0xFE;
    img[0x103] = 0xE7; // b.n self
    // handler: ldr r2,[pc,#8] (0x11C); ldr r0,[sp,#24]; str r0,[r2]; bx lr
    let h: [u8; 16] = [0x02, 0x4A, 0x06, 0x98, 0x10, 0x60, 0x70, 0x47, 0x00, 0xBF, 0x00, 0xBF, 0x00, 0x10, 0x00, 0x20];
    img[0x110..0x120].copy_from_slice(&h);
    let (mut cpu, mut mem) = boot(&img);
    cpu.deliver_irqs = true;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    assert!(cpu.fault.is_none(), "fault: {:?}", cpu.fault);
    assert_eq!(mem.read32(0x20001000), 0x0800_0102,
        "stacked PC must be even svc+2 (silicon bit0=0)");
}

#[test]
fn stacked_xpsr_ipsr_is_interrupted_context() {
    let _g = lock_boot();
    // S6 class 11 (a15): PushStack stacks the INTERRUPTED context's
    // IPSR (DDI 0403E.b B1.5.6; rsemu exec.rs entry + tz.rs tz_entry
    // preserve the live EXCEPTION field), then ExceptionTaken
    // installs the new one. regs.xpsr[8:0] is never maintained
    // (self.ipsr is), so composing from regs.xpsr stacked a frozen 0
    // for every handler-interrupted entry. Three legs, each handler
    // reads its own frame's xPSR ([sp,#28]) into a RAM slot:
    // (a) thread -> SVC: interrupted IPSR = 0.
    // (b) IRQ1 preempting IRQ0: interrupted IPSR = 16 (IRQ0 vector).
    // (c) v8-M illegal EXC_RETURN (v7 0xFFFFFFFD) in the SVC handler:
    //     the INVPC UsageFault entry stacks the returning handler's
    //     11 (the a15 ram word: ours 0x01000000 vs rsemu 0x0100000B).
    // Handler shape (a/c): ldr r0,[sp,#28] (9807); ldr r1,[pc,#8]
    // (4902); str r0,[r1] (6008); bx lr (4770); pad; pad; pool.
    let store_xpsr: [u8; 12] = [
        0x07, 0x98, 0x02, 0x49, 0x08, 0x60, 0x70, 0x47, 0x00, 0xBF, 0x00, 0xBF,
    ];
    {
        let mut img = vec![0u8; 0x200];
        img[0..4].copy_from_slice(&0x20002000u32.to_le_bytes());
        img[4..8].copy_from_slice(&0x08000101u32.to_le_bytes());
        img[11 * 4..11 * 4 + 4].copy_from_slice(&0x08000111u32.to_le_bytes());
        img[0x100..0x104].copy_from_slice(&[0x00u8, 0xDF, 0xFE, 0xE7]);
        img[0x110..0x11C].copy_from_slice(&store_xpsr);
        img[0x11C..0x120].copy_from_slice(&0x20001000u32.to_le_bytes());
        let (mut cpu, mut mem) = boot(&img);
        cpu.deliver_irqs = true;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 20);
        no_fault(&cpu, &mem);
        let sx = mem.read32(0x20001000);
        assert_eq!(sx & 0x1FF, 0, "thread entry must stack IPSR=0, got {sx:#x}");
        assert_ne!(sx & 0x0100_0000, 0, "stacked xPSR.T clear");
    }
    {
        // (b): nested_push_image with B replaced by the frame reader.
        let mut img = nested_push_image();
        img[0x140..0x14C].copy_from_slice(&store_xpsr);
        img[0x14C..0x150].copy_from_slice(&0x20001004u32.to_le_bytes());
        let (mut cpu, mut mem) = boot(&img);
        cpu.deliver_irqs = true;
        let sys = crate::sys();
        mem.write32(0xE000E100, 0x3); // ISER0: IRQ0+IRQ1
        mem.write32(0xE000E400, 0x000000C0); // A=0xC0 (low), B=0x00 (high)
        sys.p.nvic.borrow_mut().set_intr_pending(0);
        cpu.run(sys, &mut mem, 400);
        no_fault(&cpu, &mem);
        assert_eq!(mem.read32(0x20001000), 0xA5, "outer handler must resume after nesting");
        let sx = mem.read32(0x20001004);
        assert_eq!(sx & 0x1FF, 16,
            "nested entry must stack the interrupted outer IPSR (IRQ0=16), got {sx:#x}");
    }
    {
        // (c): the a15 shape on a v8-M (Absent-tier) core.
        let mut img = vec![0u8; 0x200];
        img[0..4].copy_from_slice(&0x20002000u32.to_le_bytes());
        img[4..8].copy_from_slice(&0x08000101u32.to_le_bytes());
        img[11 * 4..11 * 4 + 4].copy_from_slice(&0x08000111u32.to_le_bytes()); // SVC
        img[6 * 4..6 * 4 + 4].copy_from_slice(&0x08000141u32.to_le_bytes()); // UsageFault
        img[0x100..0x104].copy_from_slice(&[0x00u8, 0xDF, 0xFE, 0xE7]);
        // SVC handler: ldr r0,[pc,#4]; bx r0; pad; pad; literal 0xFFFFFFFD
        img[0x110..0x118].copy_from_slice(&[0x01u8, 0x48, 0x00, 0x47, 0x00, 0xBF, 0x00, 0xBF]);
        img[0x118..0x11C].copy_from_slice(&0xFFFF_FFFDu32.to_le_bytes());
        // UsageFault handler: store_xpsr shape, then park (no return:
        // the SVC entry was deactivated by the return-fault path).
        img[0x140..0x14C].copy_from_slice(&store_xpsr);
        img[0x14C..0x150].copy_from_slice(&0x20001000u32.to_le_bytes());
        img[0x146..0x148].copy_from_slice(&[0xFEu8, 0xE7]); // b . parks (bx lr slot)
        let (mut cpu, mut mem) = boot(&img);
        cpu.deliver_irqs = true;
        cpu.v8m = true;
        crate::system::set_v8m_active(true);
        let sys = crate::sys();
        let shcsr = sys.p.read(sys, 0xE000ED24, 4);
        sys.p.write(sys, 0xE000ED24, 4, shcsr | (1 << 18)); // USGFAULTENA
        cpu.run(sys, &mut mem, 40);
        crate::system::set_v8m_active(false);
        let sx = mem.read32(0x20001000);
        assert_eq!(sx & 0x1FF, 11,
            "INVPC entry must stack the returning SVC handler's IPSR=11, got {sx:#x}");
        let cfsr = sys.p.read(sys, 0xE000_ED28, 4);
        assert_ne!(cfsr & (1 << 18), 0, "UFSR.INVPC not latched");
    }
}

#[test]
fn svc_via_zero_vtor_alias() {
    let _g = lock_boot();
    // Same synthetic image as exception_svc_roundtrip, but VTOR is
    // zeroed before the SVC (Flipper WB55 SystemInit writes VTOR=0
    // deliberately): the vector fetch at VTOR=0 must resolve through
    // the boot flash alias at [0, flash.len()).
    let mut img = vec![0u8; 0x200];
    img[0..4].copy_from_slice(&0x20002000u32.to_le_bytes());
    img[4..8].copy_from_slice(&0x08000100u32.to_le_bytes());
    img[11 * 4..11 * 4 + 4].copy_from_slice(&0x08000111u32.to_le_bytes());
    img[0x100] = 0x00;
    img[0x101] = 0xDF;
    img[0x102] = 0xFE;
    img[0x103] = 0xE7;
    let h: [u8; 16] = [0x02, 0x48, 0x01, 0x68, 0x01, 0x31, 0x01, 0x60, 0x70, 0x47, 0x00, 0xBF, 0x00, 0x01, 0x00, 0x20];
    img[0x110..0x120].copy_from_slice(&h);
    img[0x11C..0x120].copy_from_slice(&0x20001000u32.to_le_bytes());
    let (mut cpu, mut mem) = boot(&img);
    cpu.deliver_irqs = true;
    let sys = crate::sys();
    sys.p.write(sys, 0xE000_ED08, 4, 0);
    assert_eq!(mem.read32(0xE000_ED08), 0, "VTOR zeroed via model");
    cpu.run(sys, &mut mem, 10);
    assert!(cpu.fault.is_none(), "fault: {:?}", cpu.fault);
    assert_eq!(mem.read32(0x20001000), 1, "SVC handler did not run via alias");
    assert_eq!(cpu.regs.r[15] & !1, 0x08000102, "did not resume after SVC");
    assert_eq!(cpu.ipsr, 0, "still in handler mode");
}


#[test]
fn freertos_tasks_run() {
    // Full FreeRTOS bring-up on the wasm CPU: SVC start, PendSV task
    // switches, TIM2 ISR semaphore give, TASK1/TASK2 ticks. Guards the
    // exception-entry/return + PSP-banking fixes (even stacked PC, CONTROL
    // update, bank sync, post-frame PSP advance).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/freertos_test/freertos_test.bin"));
    cpu.deliver_irqs = true;
    let sys = crate::sys();
    let mut uart_all = String::new();
    for _ in 0..100 {
        cpu.run(sys, &mut mem, 100_000);
        crate::tick_n(100_000);
        uart_all.push_str(&crate::system::get_uart_output().lock().unwrap().clone());
        crate::system::get_uart_output().lock().unwrap().clear();
        no_fault(&cpu, &mem);
    }
    for m in ["start scheduler", "Hhigh start", "TIM TEST PASS", "TASK1", "TASK2"] {
        assert!(uart_all.contains(m), "missing marker {m:?}: {uart_all:?}");
    }
}


/// Resolve a symbol address from doom.elf's symtab at test time, so tests
/// never hardcode firmware addresses (any rebuild that changes code size
/// shifts them; a stale constant jumps mid-function and fails spuriously,
/// looking exactly like a CPU regression — this bit us on strcasecmp).
fn doom_sym(name: &str) -> u32 {
    let elf: &[u8] = include_bytes!("../../../firmware/doom/doom.elf");
    let u16le = |o: usize| u16::from_le_bytes([elf[o], elf[o + 1]]) as usize;
    let u32le = |o: usize| u32::from_le_bytes([elf[o], elf[o + 1], elf[o + 2], elf[o + 3]]);
    let shoff = u32le(0x20) as usize;
    let shentsize = u16le(0x2E);
    let shnum = u16le(0x30);
    let mut symoff = 0usize;
    let mut symsize = 0usize;
    let mut strtab = 0usize;
    for i in 0..shnum {
        let h = shoff + i * shentsize;
        let ty = u32le(h + 4);
        if ty == 2 {
            // SHT_SYMTAB; sh_link = associated strtab section index
            symoff = u32le(h + 16) as usize;
            symsize = u32le(h + 20) as usize;
            let link = u32le(h + 24) as usize;
            let sh = shoff + link * shentsize;
            strtab = u32le(sh + 16) as usize;
            break;
        }
    }
    assert!(symoff != 0 && strtab != 0, "no symtab in doom.elf");
    let want = name.as_bytes();
    let mut o = symoff;
    while o + 16 <= symoff + symsize {
        let noff = u32le(o) as usize;
        let val = u32le(o + 4);
        let mut ok = elf[strtab + noff..].starts_with(want);
        ok = ok && elf[strtab + noff + want.len()] == 0;
        if ok {
            return val;
        }
        o += 16;
    }
    panic!("symbol {name:?} not found in doom.elf");
}

fn boot_doom() -> (Cpu, FlatMemory) {
    let doom = include_bytes!("../../../firmware/doom/doom.bin");
    let wad = include_bytes!("../../../site/doom1.wad");
    let sp = u32::from_le_bytes([doom[0], doom[1], doom[2], doom[3]]);
    let pc = u32::from_le_bytes([doom[4], doom[5], doom[6], doom[7]]);
    let sys = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys);
    let mut cpu = Cpu::new(sp, pc | 1);
    let mut mem = FlatMemory::new(0x100000, 0x20000);
    mem.load(doom, 0x08000000);
    mem.map_extra(0xC0000000, 16 * 1024 * 1024);
    mem.map_extra(0xB8000000, 8 * 1024 * 1024);
    mem.load(wad, 0xB8000000);
    crate::system::get_uart_output().lock().unwrap().clear();
    (cpu, mem)
}

#[test]
fn doom_title_renders() {
    // DOOM boots through R_InitTextures to a rendered TITLEPIC on the wasm
    // CPU. Guards the decoder fixes this took (T3 register-offset writeback,
    // SDIV/SMLAL select, ADDW/SUBW, USAT/SSAT, TBB index + unmasked base):
    // each produced silent wrongness (garbage textures, skipped divides,
    // wrong demo, undrawn title) rather than faults.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot_doom();
    let sys = crate::sys();
    let mut drew = false;
    for _ in 0..100 {
        cpu.run(sys, &mut mem, 1_000_000);
        assert!(cpu.fault.is_none(), "doom faulted: {:?}", cpu.fault);
        assert!(mem.bad.get().is_none(), "bad mem access");
        let fb = mem.read32(0x20002510);
        if fb != 0 {
            let nz: u32 = (0..64000u32).map(|i| (mem.read8(fb + i) != 0) as u32).sum();
            if nz > 10000 {
                drew = true;
                break;
            }
        }
    }
    assert!(drew, "title never rendered");
    // and it is really the title (not garbage): pagename == TITLEPIC
    let pn = mem.read32(0xC00143A0);
    let nm: Vec<u8> = (0..8u32).map(|i| mem.read8(pn + i)).collect();
    assert_eq!(&nm, b"TITLEPIC");
}

fn run_snippet(code: &[u16], regs: &[(usize, u32)]) -> (Cpu, FlatMemory) {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in code.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    for &(r, v) in regs {
        cpu.regs.r[r] = v;
    }
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, code.len() as u32 / 2 + 2);
    (cpu, mem)
}

#[test]
fn tbb_index_by_value() {
    // tbb [pc,r3] indexes by r3's VALUE with an unmasked pc+4 base.
    // Table at (pc+4): [0x04 -> case0][0x10 -> case1]; r3=1 -> case1.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write16(0x20002000, 0xE8DF);
    mem.write16(0x20002002, 0xF003);
    mem.write8(0x20002004, 0x04);
    mem.write8(0x20002005, 0x10);
    cpu.regs.r[3] = 1;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.r[15] & !1, 0x20002024);
}

#[test]
fn f8_pc_literal_loads() {
    // F8xF PC-literal loads for every class (GAS encodings): Rn==15 is
    // ALWAYS the literal form (U=c bit3: c>=8 add / c<8 subtract imm12),
    // never T3 register-offset. Rt==15 in the word space branches
    // (long-call veneers: STM32F7DISC `ldr.w pc,[pc]` = F85F F000 faulted
    // here pre-fix); in byte/half/signed spaces Rt==15 is PLD/PLI (a hint
    // that writes nothing). Target stub at 0x20002010: movs r1,#42; b .
    let _g = lock_boot();
    // veneer target stub: movs r1,#0x2A (212A); b . (E7FE)
    let veneer = |mem: &mut FlatMemory| {
        mem.write16(0x20002010, 0x212A);
        mem.write16(0x20002012, 0xE7FE);
    };
    // A: subtract-form word veneer F85F F000 (the F7DISC fault shape).
    // R0 holds garbage: the pre-fix register-offset misroute added it.
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    veneer(&mut mem);
    mem.write16(0x20002000, 0xF85F);
    mem.write16(0x20002002, 0xF000);
    mem.write32(0x20002004, 0x20002011);
    cpu.regs.r[0] = 0x2004FF70;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 2);
    assert!(cpu.fault.is_none(), "subtract veneer faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.r[1], 42);
    // B: add-form word veneer F8DF F000 (pre-fix: PLD-skipped, no branch).
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    veneer(&mut mem);
    mem.write16(0x20002000, 0xF8DF);
    mem.write16(0x20002002, 0xF000);
    mem.write32(0x20002004, 0x20002011);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 2);
    assert!(cpu.fault.is_none(), "add veneer faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.r[1], 42);
    // C: subtract-form word data load F85F 0008 at 0x20002010:
    // addr = Align(0x20002014) - 8 = 0x2000200C.
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write16(0x20002010, 0xF85F);
    mem.write16(0x20002012, 0x0008);
    mem.write32(0x2000200C, 0xDEADBEEF);
    cpu.regs.r[0] = 0x11111111;
    cpu.regs.r[15] = 0x20002011;
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_none(), "subtract data load faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.r[0], 0xDEADBEEF);
    // D: subtract-form byte load F81F 0008, same address math.
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write16(0x20002010, 0xF81F);
    mem.write16(0x20002012, 0x0008);
    mem.write8(0x2000200C, 0x5A);
    cpu.regs.r[0] = 0x11111111;
    cpu.regs.r[15] = 0x20002011;
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_none(), "byte literal faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.r[0], 0x5A);
    // E: PLD literal F89F F000 must hint-skip (no write, pc advances);
    // PLI literal F99F F000 likewise.
    for op2_first in [0xF89Fu16, 0xF99F] {
        let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
        mem.write16(0x20002000, op2_first);
        mem.write16(0x20002002, 0xF000);
        cpu.regs.r[0] = 0x11111111;
        cpu.regs.r[15] = 0x20002001;
        cpu.run(sys, &mut mem, 1);
        assert!(cpu.fault.is_none(), "PLD/PLI faulted: {:?}", cpu.fault);
        assert_eq!(cpu.regs.r[0], 0x11111111);
        assert_eq!(cpu.regs.r[15] & !1, 0x20002004);
    }
    // F: word load-to-PC with register base F8D0 F008 (pre-fix: PLD-skip).
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    veneer(&mut mem);
    mem.write16(0x20002000, 0xF8D0);
    mem.write16(0x20002002, 0xF008);
    mem.write32(0x20002008, 0x20002011);
    cpu.regs.r[0] = 0x20002000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 2);
    assert!(cpu.fault.is_none(), "reg-base veneer faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.r[1], 42);
}

#[test]
fn sdiv_plain_and_it() {
    // sdiv r1,r1,r3 (FB91 F1F3): plain, IT-taken, IT-skipped (sentinel kept).
    let (mut cpu, _) = run_snippet(&[0xFB91, 0xF1F3], &[(1, 1680), (3, 10)]);
    assert_eq!(cpu.regs.r[1], 168);
    // cmp r1,#11 (NE, r1=1680) ; ite gt (BFCC) ; sdivne (taken: 168)
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    for (i, w) in [0x290Bu16, 0xBFCC, 0xFB91, 0xF1F3].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[1] = 1680;
    cpu.regs.r[3] = 10;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 4); // cmp,it,sdiv(taken) + 1 nop to consume ite slot2
    assert_eq!(cpu.regs.r[1], 168);
    // EQ: cmp r1,#11 (r1=11) ; ite gt ; sdivne must NOT run
    cpu.regs.r[1] = 11;
    cpu.regs.r[3] = 10;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    // sdivne skipped -> r1 stays 11
    assert_eq!(cpu.regs.r[1], 11);
}

#[test]
fn usat_ssat_q() {
    let (mut cpu, _) = run_snippet(&[0xF380, 0x0005], &[(0, 100)]);
    assert_eq!(cpu.regs.r[0], 31);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    let (mut cpu, _) = run_snippet(&[0xF380, 0x0005], &[(0, 20)]);
    assert_eq!(cpu.regs.r[0], 20);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // SSAT sat field encodes N-1 (ssat#8 = o2 0x0007)
    let (mut cpu, _) = run_snippet(&[0xF300, 0x0007], &[(0, 1000)]);
    assert_eq!(cpu.regs.r[0], 127);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    let (mut cpu, _) = run_snippet(&[0xF300, 0x0007], &[(0, 0xFFFFFC18)]);
    assert_eq!(cpu.regs.r[0], 0xFFFFFF80);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
}

#[test]
fn saturate16_halfword_q() {
    // GAS (arm-none-eabi-as 13.2 / clang thumbv7em, -mcpu=cortex-m4):
    // ssat16 r4,#8,r0 = F320 0407; ssat16 r4,#16,r0 = F320 040F;
    // usat16 r4,#8,r0 = F3A0 0408; usat16 r4,#0,r0 = F3A0 0400.
    // DDI0403E A7-416/491: each halfword saturated independently from
    // its signed 16-bit value; Q set if either half saturates.
    // SSAT16 #8: lo=1000 -> 127, hi=-200 -> -128 (0xFF80), Q set.
    // (Pre-fix this executed as SSAT32 ASR#0 -> 0xFFFFFF80.)
    let (mut cpu, _) = run_snippet(&[0xF320, 0x0407], &[(0, 0xFF38_03E8)]);
    assert_eq!(cpu.regs.r[4], 0xFF80_007F);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // SSAT16 #8 no saturation: lo=100, hi=-100, Q clear.
    let (mut cpu, _) = run_snippet(&[0xF320, 0x0407], &[(0, 0xFF9C_0064)]);
    assert_eq!(cpu.regs.r[4], 0xFF9C_0064);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // SSAT16 #16 identity boundary (sat_imm=15): extremes pass, Q clear.
    let (mut cpu, _) = run_snippet(&[0xF320, 0x040F], &[(0, 0x8001_7FFF)]);
    assert_eq!(cpu.regs.r[4], 0x8001_7FFF);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // USAT16 #8: lo=-5 -> 0 (+Q), hi=1000 -> 255.
    // (Pre-fix this faulted in the F3 misc block.)
    let (mut cpu, _) = run_snippet(&[0xF3A0, 0x0408], &[(0, 0x03E8_FFFB)]);
    assert_eq!(cpu.regs.r[4], 0x00FF_0000);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // USAT16 #8 no saturation: lo=10, hi=20, Q clear.
    let (mut cpu, _) = run_snippet(&[0xF3A0, 0x0408], &[(0, 0x0014_000A)]);
    assert_eq!(cpu.regs.r[4], 0x0014_000A);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // USAT16 #0: saturate_to=0, any nonzero half saturates to 0 + Q.
    let (mut cpu, _) = run_snippet(&[0xF3A0, 0x0400], &[(0, 0x0001_0000)]);
    assert_eq!(cpu.regs.r[4], 0);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
}

#[test]
fn rand931_f7804788_undefined() {
    // S6 seed4 rand931: F780 4788 is UNDEFINED, not USAT16. SSAT/USAT
    // T1 (DDI0403E A7-415/490) fixes hw1 bit10=(0); F780 has bit10=1
    // with op[8:4]=11000 (USAT shape). GAS objdump: <UNDEFINED>;
    // LLVM: <unknown>. rsemu dp_plain_imm ignores bit10 (lax retire
    // as USAT r7,#8,r0,LSL#18); ours faults with no write.
    let (mut cpu, _) = run_snippet(&[0xF780, 0x4788], &[(0, 0xE366_3B9D), (7, 0x1122_3344)]);
    assert!(cpu.fault.is_some(), "F780 4788 executed instead of faulting undefined");
    assert_eq!(cpu.regs.r[7], 0x1122_3344, "undefined F780 wrote its destination");
}

#[test]
fn smlald_dual_add_long() {
    // smlald r0,r1,r2,r3 = fbc2 01c3: acc += lo*lo + hi*hi (signed).
    let (mut cpu, _) = run_snippet(
        &[0xFBC2, 0x01C3],
        &[(0, 0), (1, 0), (2, 0x00020001), (3, 0x00040003)],
    );
    assert_eq!(cpu.regs.r[0], 11); // 1*3 + 2*4
    assert_eq!(cpu.regs.r[1], 0);
    // Mixed signs: 1*1 + (-1)*1 = 0.
    let (mut cpu, _) = run_snippet(
        &[0xFBC2, 0x01C3],
        &[(0, 0), (1, 0), (2, 0xFFFF0001), (3, 0x00010001)],
    );
    assert_eq!(cpu.regs.r[0], 0);
    assert_eq!(cpu.regs.r[1], 0);
}

#[test]
fn smlsld_dual_sub_long() {
    // smlsld r0,r1,r2,r3 = fbd2 01c3: acc += lo*lo - hi*hi.
    // 1*3 - 2*4 = -5.
    let (mut cpu, _) = run_snippet(
        &[0xFBD2, 0x01C3],
        &[(0, 0), (1, 0), (2, 0x00020001), (3, 0x00040003)],
    );
    assert_eq!(cpu.regs.r[0], 0xFFFFFFFB);
    assert_eq!(cpu.regs.r[1], 0xFFFFFFFF);
}

#[test]
fn umaal_dual_accumulate() {
    // umaal r4,r5,r6,r7 = fbe6 4567: acc += Rn*Rm + RdLo + RdHi.
    // (2^32-1)^2 + 1 + 2 = 0xFFFFFFFE00000004.
    let (mut cpu, _) = run_snippet(
        &[0xFBE6, 0x4567],
        &[(4, 1), (5, 2), (6, 0xFFFFFFFF), (7, 0xFFFFFFFF)],
    );
    assert_eq!(cpu.regs.r[4], 4);
    assert_eq!(cpu.regs.r[5], 0xFFFFFFFE);
    // Small: 2*3 + 10 + 0 = 16 (exercises both Rd adds).
    let (mut cpu, _) = run_snippet(
        &[0xFBE6, 0x4567],
        &[(4, 10), (5, 0), (6, 2), (7, 3)],
    );
    assert_eq!(cpu.regs.r[4], 16);
    assert_eq!(cpu.regs.r[5], 0);
}

#[test]
fn smmul_rounding() {
    // smmul r0,r1,r2 = fb51 f002: top32(prod). 0x40000000^2 top = 0x10000000.
    let (mut cpu, _) = run_snippet(&[0xFB51, 0xF002], &[(1, 0x40000000), (2, 0x40000000)]);
    assert_eq!(cpu.regs.r[0], 0x10000000);
    // smmulr (fb51 f012) rounds: (-2^31)*(-1) = 2^31 -> top 0...
    // prod = 0x80000000, +0x80000000 = 0x100000000 -> top 1.
    let (mut cpu, _) = run_snippet(&[0xFB51, 0xF012], &[(1, 0x80000000), (2, 0xFFFFFFFF)]);
    assert_eq!(cpu.regs.r[0], 1);
    let (mut cpu, _) = run_snippet(&[0xFB51, 0xF002], &[(1, 0x80000000), (2, 0xFFFFFFFF)]);
    assert_eq!(cpu.regs.r[0], 0);
    // smmla r0,r1,r2,r3 = fb51 3002: Ra + top.
    let (mut cpu, _) = run_snippet(
        &[0xFB51, 0x3002],
        &[(1, 0x40000000), (2, 0x40000000), (3, 5)],
    );
    assert_eq!(cpu.regs.r[0], 0x10000005);
    // smmlar (fb51 3012) vs smmla on the rounding edge (prod = 0x80000000).
    let (mut cpu, _) = run_snippet(
        &[0xFB51, 0x3012],
        &[(1, 0x80000000), (2, 0xFFFFFFFF), (3, 7)],
    );
    assert_eq!(cpu.regs.r[0], 8);
    let (mut cpu, _) = run_snippet(
        &[0xFB51, 0x3002],
        &[(1, 0x80000000), (2, 0xFFFFFFFF), (3, 7)],
    );
    assert_eq!(cpu.regs.r[0], 7);
    // smmls r0,r1,r2,r3 = fb61 3002: Ra - top.
    let (mut cpu, _) = run_snippet(
        &[0xFB61, 0x3002],
        &[(1, 0x40000000), (2, 0x40000000), (3, 5)],
    );
    assert_eq!(cpu.regs.r[0], 0xF0000005);
    // smmlsr (fb61 3012): 7 - 1 = 6 with rounding, 7 - 0 = 7 without.
    let (mut cpu, _) = run_snippet(
        &[0xFB61, 0x3012],
        &[(1, 0x80000000), (2, 0xFFFFFFFF), (3, 7)],
    );
    assert_eq!(cpu.regs.r[0], 6);
    let (mut cpu, _) = run_snippet(
        &[0xFB61, 0x3002],
        &[(1, 0x80000000), (2, 0xFFFFFFFF), (3, 7)],
    );
    assert_eq!(cpu.regs.r[0], 7);
}

#[test]
fn usad8_accumulate() {
    // usad8 r0,r1,r2 = fb71 f002: |1-4|+|2-3|+|3-2|+|4-1| = 8.
    let (mut cpu, _) = run_snippet(&[0xFB71, 0xF002], &[(1, 0x01020304), (2, 0x04030201)]);
    assert_eq!(cpu.regs.r[0], 8);
    // usada8 r0,r1,r2,r3 = fb71 3002: + Ra.
    let (mut cpu, _) = run_snippet(
        &[0xFB71, 0x3002],
        &[(1, 0x01020304), (2, 0x04030201), (3, 100)],
    );
    assert_eq!(cpu.regs.r[0], 108);
}

#[test]
fn parallel_qadd_qsub() {
    // qadd8 r0,r1,r2 = fa81 f012: 0x7F+1 saturates per lane + Q.
    let (mut cpu, _) = run_snippet(&[0xFA81, 0xF012], &[(1, 0x7F7F7F7F), (2, 0x01010101)]);
    assert_eq!(cpu.regs.r[0], 0x7F7F7F7F);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // No saturation: exact + Q clear.
    let (mut cpu, _) = run_snippet(&[0xFA81, 0xF012], &[(1, 0x01010101), (2, 0x02020202)]);
    assert_eq!(cpu.regs.r[0], 0x03030303);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // qsub8 r0,r1,r2 = fac1 f012: -128-1 saturates to -128 + Q.
    let (mut cpu, _) = run_snippet(&[0xFAC1, 0xF012], &[(1, 0x80808080), (2, 0x01010101)]);
    assert_eq!(cpu.regs.r[0], 0x80808080);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // qadd16 r0,r1,r2 = fa91 f012: 0x7FFF+1 saturates + Q.
    let (mut cpu, _) = run_snippet(&[0xFA91, 0xF012], &[(1, 0x7FFF7FFF), (2, 0x00010001)]);
    assert_eq!(cpu.regs.r[0], 0x7FFF7FFF);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // qsub16 r0,r1,r2 = fad1 f012: 0x8000-1 saturates to 0x8000 + Q.
    let (mut cpu, _) = run_snippet(&[0xFAD1, 0xF012], &[(1, 0x80008000), (2, 0x00010001)]);
    assert_eq!(cpu.regs.r[0], 0x80008000);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // uqadd16 r0,r1,r2 = fa91 f052: 0xFFFF+1 saturates + Q (lo exact).
    let (mut cpu, _) = run_snippet(&[0xFA91, 0xF052], &[(1, 0xFFFF0001), (2, 0x00010000)]);
    assert_eq!(cpu.regs.r[0], 0xFFFF0001);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // uqsub16 r0,r1,r2 = fad1 f052: underflow saturates to 0 + Q.
    let (mut cpu, _) = run_snippet(&[0xFAD1, 0xF052], &[(1, 0x00010000), (2, 0x00020001)]);
    assert_eq!(cpu.regs.r[0], 0x00000000);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // uqadd8/uqsub8 (fa81/fac1 f052).
    let (mut cpu, _) = run_snippet(&[0xFA81, 0xF052], &[(1, 0xFF00FF00), (2, 0x01000100)]);
    assert_eq!(cpu.regs.r[0], 0xFF00FF00);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    let (mut cpu, _) = run_snippet(&[0xFAC1, 0xF052], &[(1, 0x01000100), (2, 0x02000200)]);
    assert_eq!(cpu.regs.r[0], 0x00000000);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
}

#[test]
fn parallel_halving() {
    // shadd8 r0,r1,r2 = fa81 f022: (2+4)>>1 = 3, no Q.
    let (mut cpu, _) = run_snippet(&[0xFA81, 0xF022], &[(1, 0x02020202), (2, 0x04040404)]);
    assert_eq!(cpu.regs.r[0], 0x03030303);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // Arithmetic shift keeps sign: (-2 + -4)>>1 = -3.
    let (mut cpu, _) = run_snippet(&[0xFA81, 0xF022], &[(1, 0xFEFEFEFE), (2, 0xFCFCFCFC)]);
    assert_eq!(cpu.regs.r[0], 0xFDFDFDFD);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // shsub8 r0,r1,r2 = fac1 f022: (4-2)>>1 = 1.
    let (mut cpu, _) = run_snippet(&[0xFAC1, 0xF022], &[(1, 0x04040404), (2, 0x02020202)]);
    assert_eq!(cpu.regs.r[0], 0x01010101);
    // uhadd8 r0,r1,r2 = fa81 f062: (255+255)>>1 = 255 (logical).
    let (mut cpu, _) = run_snippet(&[0xFA81, 0xF062], &[(1, 0xFFFFFFFF), (2, 0xFFFFFFFF)]);
    assert_eq!(cpu.regs.r[0], 0xFFFFFFFF);
    // uhsub8 r0,r1,r2 = fac1 f062: (4-6)>>1 logical = 0x7FFFFFFF[lane] = 0xFF.
    let (mut cpu, _) = run_snippet(&[0xFAC1, 0xF062], &[(1, 0x04040404), (2, 0x06060606)]);
    assert_eq!(cpu.regs.r[0], 0xFFFFFFFF);
    // shadd16 r0,r1,r2 = fa91 f022: (2+6)>>1=4, (4+8)>>1=6.
    let (mut cpu, _) = run_snippet(&[0xFA91, 0xF022], &[(1, 0x00020004), (2, 0x00060008)]);
    assert_eq!(cpu.regs.r[0], 0x00040006);
    // shsub16 r0,r1,r2 = fad1 f022.
    let (mut cpu, _) = run_snippet(&[0xFAD1, 0xF022], &[(1, 0x00040006), (2, 0x00020004)]);
    assert_eq!(cpu.regs.r[0], 0x00010001);
    // uhadd16 r0,r1,r2 = fa91 f062: (0xFFFE+4)>>1 = 0x8001, (2+6)>>1 = 4.
    let (mut cpu, _) = run_snippet(&[0xFA91, 0xF062], &[(1, 0xFFFE0002), (2, 0x00040006)]);
    assert_eq!(cpu.regs.r[0], 0x80010004);
    // uhsub16 r0,r1,r2 = fad1 f062: (4-2)>>1 = 1, (6-8)>>1 logical = 0xFFFF.
    let (mut cpu, _) = run_snippet(&[0xFAD1, 0xF062], &[(1, 0x00040006), (2, 0x00020008)]);
    assert_eq!(cpu.regs.r[0], 0x0001FFFF);
}

#[test]
fn parallel_asx_sax() {
    // qasx r0,r1,r2 = faa1 f012: top = hi+lo, bottom = lo-hi.
    // Rn=0x00020001, Rm=0x00040003 -> top 2+3=5, bot 1-4=-3.
    let (mut cpu, _) = run_snippet(&[0xFAA1, 0xF012], &[(1, 0x00020001), (2, 0x00040003)]);
    assert_eq!(cpu.regs.r[0], 0x0005FFFD);
    assert_eq!(cpu.regs.xpsr & 0x08000000, 0);
    // Saturating: top 0x7FFF+1 -> 0x7FFF + Q; bot 1-0x7FFF fits.
    let (mut cpu, _) = run_snippet(&[0xFAA1, 0xF012], &[(1, 0x7FFF0001), (2, 0x7FFF0001)]);
    assert_eq!(cpu.regs.r[0], 0x7FFF8002);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // qsax r0,r1,r2 = fae1 f012: top = hi-lo, bot = lo+hi.
    let (mut cpu, _) = run_snippet(&[0xFAE1, 0xF012], &[(1, 0x00020001), (2, 0x00040003)]);
    assert_eq!(cpu.regs.r[0], 0xFFFF0005);
    // uqasx r0,r1,r2 = faa1 f052: top 0xFFFF+0xFFFF saturates + Q.
    let (mut cpu, _) = run_snippet(&[0xFAA1, 0xF052], &[(1, 0xFFFF0001), (2, 0x0001FFFF)]);
    assert_eq!(cpu.regs.r[0], 0xFFFF0000);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // uqsax r0,r1,r2 = fae1 f052: bot 2+0xFFFF saturates + Q.
    let (mut cpu, _) = run_snippet(&[0xFAE1, 0xF052], &[(1, 0x00010002), (2, 0xFFFF0001)]);
    assert_eq!(cpu.regs.r[0], 0x0000FFFF);
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0);
    // shasx r0,r1,r2 = faa1 f022: top (2+8)>>1=5, bot (4-6)>>1=-1.
    let (mut cpu, _) = run_snippet(&[0xFAA1, 0xF022], &[(1, 0x00020004), (2, 0x00060008)]);
    assert_eq!(cpu.regs.r[0], 0x0005FFFF);
    // shsax r0,r1,r2 = fae1 f022: top (2-8)>>1=-3, bot (4+6)>>1=5.
    // (Rm halves exchange: top uses Rm.lo=8, bottom uses Rm.hi=6.)
    let (mut cpu, _) = run_snippet(&[0xFAE1, 0xF022], &[(1, 0x00020004), (2, 0x00060008)]);
    assert_eq!(cpu.regs.r[0], 0xFFFD0005);
    // uhasx r0,r1,r2 = faa1 f062: top (2+8)>>1=5, bot (4-6)>>1 logical=0xFFFF.
    let (mut cpu, _) = run_snippet(&[0xFAA1, 0xF062], &[(1, 0x00020004), (2, 0x00060008)]);
    assert_eq!(cpu.regs.r[0], 0x0005FFFF);
    // uhsax r0,r1,r2 = fae1 f062: top (2-6)>>1 logical=0xFFFE,
    // bot (4+8)>>1=6.
    let (mut cpu, _) = run_snippet(&[0xFAE1, 0xF062], &[(1, 0x00020004), (2, 0x00080006)]);
    assert_eq!(cpu.regs.r[0], 0xFFFE0006);
}

#[test]
fn sxtab16_uxtab16() {    // sxtab16 r0,r1,r2 = fa21 f082: lo = 2+SXTH(4), hi = 1+SXTH(3).
    let (mut cpu, _) = run_snippet(&[0xFA21, 0xF082], &[(1, 0x00010002), (2, 0x00030004)]);
    assert_eq!(cpu.regs.r[0], 0x00040006);
    // ror #8 first: Rm=0x04000300 ror 8 = 0x00040003.
    let (mut cpu, _) = run_snippet(&[0xFA21, 0xF092], &[(1, 0x00010002), (2, 0x04000300)]);
    assert_eq!(cpu.regs.r[0], 0x00050005);
    // uxtab16 r0,r1,r2 = fa31 f082: zero-extend.
    let (mut cpu, _) = run_snippet(&[0xFA31, 0xF082], &[(1, 0x00010002), (2, 0x00FF00FE)]);
    assert_eq!(cpu.regs.r[0], 0x01000100);
}

#[test]
fn extend_rotated_forms() {
    // FA extend arms key on (o2>>4)&0xF == 8+rot (bits[7:6]=10): every
    // rotation must decode, not fault. Crazyflie hit uxtb.w r4,r2,ror#24
    // (fa5f f4b2) in strcmp via eprintf and loud-halted.
    // uxtb.w r4, r2, ror #24 = fa5f f4b2: Rm ror24 low byte = top byte.
    let (mut cpu, _) = run_snippet(&[0xFA5F, 0xF4B2], &[(2, 0x1122_3344)]);
    assert_eq!(cpu.regs.r[4], 0x11);
    // uxtb.w r4, r2, ror #8 = fa5f f492: byte1 becomes low byte.
    let (mut cpu, _) = run_snippet(&[0xFA5F, 0xF492], &[(2, 0x1122_3344)]);
    assert_eq!(cpu.regs.r[4], 0x33);
    // uxtb.w r4, r2, ror #16 = fa5f f4a2: byte2 becomes low byte.
    let (mut cpu, _) = run_snippet(&[0xFA5F, 0xF4A2], &[(2, 0x1122_3344)]);
    assert_eq!(cpu.regs.r[4], 0x22);
    // sxth.w r0, r1, ror #16 = fa0f f0a1: ror16 = 0x12348000, low16 = 0x8000 -> sign-extended.
    let (mut cpu, _) = run_snippet(&[0xFA0F, 0xF0A1], &[(1, 0x8000_1234)]);
    assert_eq!(cpu.regs.r[0], 0xFFFF_8000);
    // uxtah.w r0, r1, r2, ror #24 = fa11 f0b2: 0x100 + (0xAABBCCDD ror24 & 0xFFFF = 0xDDAA).
    let (mut cpu, _) = run_snippet(&[0xFA11, 0xF0B2], &[(1, 0x100), (2, 0xAABB_CCDD)]);
    assert_eq!(cpu.regs.r[0], 0xDEAA);
    // sxtb.w r0, r1, ror #8 = fa4f f091: byte1 (0x80) sign-extended.
    let (mut cpu, _) = run_snippet(&[0xFA4F, 0xF091], &[(1, 0x1200_80FF)]);
    assert_eq!(cpu.regs.r[0], 0xFFFF_FF80);
    // sxtab16 r0, r1, r2, ror #24 = fa21 f0b2: Rm ror24 = 0x03000400.
    let (mut cpu, _) = run_snippet(&[0xFA21, 0xF0B2], &[(1, 0x0001_0002), (2, 0x0003_0004)]);
    assert_eq!(cpu.regs.r[0], 0x0301_0402);
    // uxtab16 r0, r1, r2, ror #16 = fa31 f0a2.
    let (mut cpu, _) = run_snippet(&[0xFA31, 0xF0A2], &[(1, 0x0001_0002), (2, 0x00FF_00FE)]);
    assert_eq!(cpu.regs.r[0], 0x00FF_0101);
}

#[test]
fn shift_reg_flag_setting() {
    // lsls.w r0,r1,r2 = fa11 f002.
    let (mut cpu, _) = run_snippet(&[0xFA11, 0xF002], &[(1, 1), (2, 3)]);
    assert_eq!(cpu.regs.r[0], 8);
    assert_eq!(cpu.regs.xpsr & 0xE0000000, 0);
    // Carry out of bit 31.
    let (mut cpu, _) = run_snippet(&[0xFA11, 0xF002], &[(1, 0x80000000), (2, 1)]);
    assert_eq!(cpu.regs.r[0], 0);
    assert_ne!(cpu.regs.xpsr & 0x60000000, 0); // Z=1, C=1
    // lsrs.w r0,r1,r2 = fa31 f002: 1>>1 = 0, C=1 (bit 0 out), Z=1.
    let (mut cpu, _) = run_snippet(&[0xFA31, 0xF002], &[(1, 1), (2, 1)]);
    assert_eq!(cpu.regs.r[0], 0);
    assert_ne!(cpu.regs.xpsr & 0x60000000, 0);
    // asrs.w r0,r1,r2 = fa51 f002: 0x80000000>>4 arithmetic.
    let (mut cpu, _) = run_snippet(&[0xFA51, 0xF002], &[(1, 0x80000000), (2, 4)]);
    assert_eq!(cpu.regs.r[0], 0xF8000000);
    assert_ne!(cpu.regs.xpsr & 0x80000000, 0); // N=1
    // rors.w r0,r1,r2 = fa71 f002: ror(1, 1) = 0x80000000, C=1.
    let (mut cpu, _) = run_snippet(&[0xFA71, 0xF002], &[(1, 1), (2, 1)]);
    assert_eq!(cpu.regs.r[0], 0x80000000);
    assert_ne!(cpu.regs.xpsr & 0xA0000000, 0); // N=1, C=1
}

#[test]
fn logical_shift_carry() {
    // Logical ops with S take C from the shifter/imm expansion (ARM ARM),
    // never preserve it. Found booting Klipper F407: its sched.c select
    // idiom (ands.w Rd,Rn,Rm,asr#32 + it cc/movcc) read a stale C=1 and
    // the SysTick handler walked the timer list through NULL.
    // cmp r0,#0 = 2800 (r0=5 -> C=1); ands.w r3,r3,r2,asr#32 = ea13 0322.
    let (mut cpu, _) = run_snippet(&[0x2800, 0xEA13, 0x0322], &[(0, 5), (2, 0), (3, 0xDEADBEEF)]);
    assert_eq!(cpu.regs.r[3], 0);
    assert_eq!(cpu.regs.xpsr & 0x20000000, 0, "ASR#32 of 0 must clear C");
    // movs.w r4,r2,asr#32 = ea5f 0422, r2<0: sign fill, C=1.
    let (mut cpu, _) = run_snippet(&[0x2800, 0xEA5F, 0x0422], &[(0, 5), (2, 0x80000000)]);
    assert_eq!(cpu.regs.r[4], 0xFFFFFFFF);
    assert_ne!(cpu.regs.xpsr & 0x20000000, 0);
    // movs.w r6,#0x08000000 = f05f 6600 (rotation imm): bit31=0 -> C=0.
    let (mut cpu, _) = run_snippet(&[0x2800, 0xF05F, 0x6600], &[(0, 5)]);
    assert_eq!(cpu.regs.r[6], 0x08000000);
    assert_eq!(cpu.regs.xpsr & 0x20000000, 0);
    // movs.w r6,#0x80000000 = f05f 4600: bit31=1 -> C=1.
    let (mut cpu, _) = run_snippet(&[0x2800, 0xF05F, 0x4600], &[(0, 5)]);
    assert_eq!(cpu.regs.r[6], 0x80000000);
    assert_ne!(cpu.regs.xpsr & 0x20000000, 0);
}

#[test]
fn ldrex_strex_sizes() {
    // Byte/halfword/word exclusives; single-threaded: STREX always 0.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write8(0x20003000, 0xAB);
    mem.write16(0x20003010, 0xCDEF);
    mem.write32(0x20003020, 0x12345678);
    // ldrexb r0,[r1] = e8d1 0f4f ; ldrexh r2,[r3] = e8d3 2f5f
    // (Rt = o2[15:12]).
    mem.write16(0x20002000, 0xE8D1);
    mem.write16(0x20002002, 0x0F4F);
    mem.write16(0x20002004, 0xE8D3);
    mem.write16(0x20002006, 0x2F5F);
    cpu.regs.r[1] = 0x20003000;
    cpu.regs.r[3] = 0x20003010;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 2);
    assert_eq!(cpu.regs.r[0], 0xAB);
    assert_eq!(cpu.regs.r[2], 0xCDEF);
    // strexb r4,r5,[r6] = e8c6 5f44 ; strexh r7,r8,[r9] = e8c9 8f57
    // (o2 = Rt:F:size:Rd).
    mem.write16(0x20002000, 0xE8C6);
    mem.write16(0x20002002, 0x5F44);
    mem.write16(0x20002004, 0xE8C9);
    mem.write16(0x20002006, 0x8F57);
    cpu.regs.r[5] = 0x12;
    cpu.regs.r[6] = 0x20003000;
    cpu.regs.r[8] = 0x3456;
    cpu.regs.r[9] = 0x20003010;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 2);
    assert_eq!(mem.read8(0x20003000), 0x12);
    assert_eq!(cpu.regs.r[4], 0);
    assert_eq!(mem.read16(0x20003010), 0x3456);
    assert_eq!(cpu.regs.r[7], 0);
    // Word forms: ldrex r0,[r1] = e851 0f00 ;
    // strex r2,r3,[r4,#8] = e844 3208 (word o1 nibble is 0x084x, NOT 0x08Cx;
    // o2 = Rt:Rd:imm8, imm scaled x4).
    // (Reload the word source: the strexb above wrote 0x12 to 0x20003000.)
    mem.write32(0x20003000, 0x12345678);
    mem.write16(0x20002000, 0xE851);
    mem.write16(0x20002002, 0x0F00);
    mem.write16(0x20002004, 0xE844);
    mem.write16(0x20002006, 0x3208);
    cpu.regs.r[1] = 0x20003000;
    cpu.regs.r[3] = 0xDEADBEEF;
    cpu.regs.r[4] = 0x20003000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 2);
    assert_eq!(cpu.regs.r[0], 0x12345678);
    assert_eq!(mem.read32(0x20003020), 0xDEADBEEF);
    assert_eq!(cpu.regs.r[2], 0);
    // Word LDREX with an offset whose imm8 hits the B/H size nibbles
    // (imm8 0x40 -> [7:4]==4): still a word load, addr scaled x4.
    // ldrex r5,[r6,#0x100] = e856 5f40 (nibble stays 0x0850).
    mem.write32(0x20003100, 0xA5A5A5A5);
    mem.write16(0x20002000, 0xE856);
    mem.write16(0x20002002, 0x5F40);
    cpu.regs.r[6] = 0x20003000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.r[5], 0xA5A5A5A5);
}

#[test]
fn addw_subw_plain_imm() {
    let (mut cpu, _) = run_snippet(&[0xF20A, 0x46BC], &[(10, 100)]);
    assert_eq!(cpu.regs.r[6], 100 + 1212);
    let (mut cpu, _) = run_snippet(&[0xF2AA, 0x46BC], &[(10, 100)]);
    assert_eq!(cpu.regs.r[6], (100i32 - 1212) as u32);
    let (mut cpu, _) = run_snippet(&[0xF6A1, 0x71FF], &[(1, 5000)]);
    assert_eq!(cpu.regs.r[1], 5000 - 4095);
}

#[test]
fn t3_reg_no_writeback() {
    // strh.w r2,[r9,r3,lsl#1] (F829 2013) must not write back Rn/Rm.
    let (mut cpu, mem) = run_snippet(&[0xF829, 0x2013], &[(9, 0x20003000), (3, 5), (2, 0xABCD)]);
    assert_eq!(mem.read16(0x2000300A), 0xABCD);
    assert_eq!(cpu.regs.r[9], 0x20003000);
    assert_eq!(cpu.regs.r[3], 5);
}




#[test]
fn it_pred_mov_preserves() {
    // D_PageTicker: cmp sets N=1; itt lt; movlt (taken) must preserve N
    // so strlt (LT) also takes. Unpredicated movs still sets N/Z.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    // cmp r3,#0 (r3=-20) ; itt lt (BFBC) ; movlt r3,#1 ; strlt r3,[r2]
    for (i, w) in [0x2B03u16, 0xBFBC, 0x2301, 0x6013].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[3] = 0xFFFFFFEC;
    cpu.regs.r[2] = 0x20003000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 4);
    assert_eq!(cpu.regs.r[3], 1);
    assert_eq!(mem.read32(0x20003000), 1);
    assert_eq!((cpu.regs.xpsr >> 31) & 1, 1, "N preserved through predicated movs");
}

#[test]
fn bare_movs_sets_nz_preserves_c() {
    // cmp r2,#1 (r2=-6: C=1) ; movs r0,#0 -> N=0,Z=1,C stays 1
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    for (i, w) in [0x2A01u16, 0x2000].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[2] = 0xFFFFFFFA;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 2);
    let x = cpu.regs.xpsr;
    assert_eq!(cpu.regs.r[0], 0);
    assert_eq!((x >> 31) & 1, 0, "N");
    assert_eq!((x >> 30) & 1, 1, "Z");
    assert_eq!((x >> 29) & 1, 1, "C preserved");
}

#[test]
fn it_pred_add_preserves() {
    // cmp r3,#0 (r3=-5, N=1) ; itt mi (BF? mask C cond MI=4: 0xBFC4) ;
    // addmi r6,r6,r3 (taken, r6=0+5, N stays 1)
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    for (i, w) in [0x2B00u16, 0xBF44, 0x18F6].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[3] = 0xFFFFFFFB;
    cpu.regs.r[6] = 0;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[6], 0xFFFFFFFB);
    assert_eq!((cpu.regs.xpsr >> 31) & 1, 1, "N preserved through predicated add");
}

#[test]
fn it_block_16bit_preserves_flags() {
    // cpu_bug #12 (uno-r4 printNumber: ite le; addle r3,#48; addgt r3,#55 —
    // every digit printed +0x37). ARM ARM: 16-bit insns in an IT block,
    // other than CMP/CMN/TST, do NOT set flags. GAS vectors assembled with
    // xpack arm-none-eabi-as (see .pw-scratch/it12_probe.s):
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    // Vector A: N=1,Z=0,C=0,V=0 entry; ite le/addle r3,#48/addgt r3,#55
    // (0xBFD4 0x3330 0x3337), r3=4: addle TAKEN (LE: Z==1||N!=V -> 0!=0? no:
    // N=1,V=0 -> N!=V -> LE true), r3=52, flags UNTOUCHED (N still 1:
    // a flag-setting addle would clear N since 52's bit31 is 0).
    for (i, w) in [0xBFD4u16, 0x3330, 0x3337].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[3] = 4;
    cpu.regs.xpsr = 0x80000000; // N=1 only
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[3], 52, "addle writeback still happens in IT");
    assert_eq!(cpu.regs.xpsr & 0xF0000000, 0x80000000, "addle must not touch flags in IT");
    // Vector B: N=0,Z=0,C=0,V=0 (MI false -> both skipped), r0/r2/r6 fixed.
    // itt mi/addmi r0,r0,r1/addmi r2,#7 (0xBF44 0x1840 0x3207): skipped,
    // regs AND flags unchanged.
    for (i, w) in [0xBF44u16, 0x1840, 0x3207].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[0] = 10;
    cpu.regs.r[1] = 20;
    cpu.regs.r[2] = 30;
    cpu.regs.xpsr = 0x00000000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[0], 10);
    assert_eq!(cpu.regs.r[2], 30);
    assert_eq!(cpu.regs.xpsr & 0xF0000000, 0x00000000);
    // Vector C: CMP inside IT still SETS flags: ite eq/cmpeq r0,#1/addne
    // r1,#2 (0xBF0C 0x2801 0x3102). Entry Z=1 (EQ true): cmpeq TAKEN,
    // r0=5: 5-1 != 0 clears Z (a non-setting CMP would leave Z=1).
    for (i, w) in [0xBF0Cu16, 0x2801, 0x3102].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[0] = 5;
    cpu.regs.r[1] = 100;
    cpu.regs.xpsr = 0x40000000; // Z=1
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!((cpu.regs.xpsr >> 30) & 1, 0, "cmpeq in IT must set flags (Z cleared)");
    // Vector C2: same block, entry Z=0 (EQ false): cmpeq skipped, addne
    // TAKEN; writeback happens (r1=102) but flags are preserved (N=1,Z=0
    // entry stays — a flag-setting addne would clear N).
    for (i, w) in [0xBF0Cu16, 0x2801, 0x3102].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[0] = 5;
    cpu.regs.r[1] = 100;
    cpu.regs.xpsr = 0x80000000; // N=1,Z=0
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[1], 102, "addne writeback still happens in IT");
    assert_eq!(cpu.regs.xpsr & 0xF0000000, 0x80000000, "addne in IT must not touch flags");
    // Vector D: shifts preserve: itt pl/lslpl r0,r0,#1/lsrpl r1,r1,#1
    // (0xBF5C 0x0040 0x0849). Entry N=0,Z=0 (PL true, both taken):
    // r0=0x40000000 -> 0x80000000 (would set N), r1=1 -> 0 (would set
    // Z); flags must stay 0.
    for (i, w) in [0xBF5Cu16, 0x0040, 0x0849].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[0] = 0x40000000;
    cpu.regs.r[1] = 1;
    cpu.regs.xpsr = 0x00000000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[0], 0x80000000, "lslpl writeback still happens in IT");
    assert_eq!(cpu.regs.r[1], 0, "lsrpl writeback still happens in IT");
    assert_eq!(cpu.regs.xpsr & 0xF0000000, 0x00000000, "shifts must not touch flags in IT");
    // Vector E: ALU-reg preserves: itt pl/andpl r0,r1/orrpl r2,r3
    // (0xBF5C 0x4008 0x431A). Entry N=0,Z=0 (PL true, both taken):
    // andpl 0xFF00FF00&0x00FF0000 -> 0 (would set Z), orrpl
    // 0x80000000|0 -> 0x80000000 (would set N); flags must stay 0.
    for (i, w) in [0xBF5Cu16, 0x4008, 0x431A].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[0] = 0xFF00FF00;
    cpu.regs.r[1] = 0x00FF0000;
    cpu.regs.r[2] = 0x80000000;
    cpu.regs.r[3] = 0x00000000;
    cpu.regs.xpsr = 0x00000000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[0], 0x00000000, "andpl writeback still happens in IT");
    assert_eq!(cpu.regs.r[2], 0x80000000, "orrpl writeback still happens in IT");
    assert_eq!(cpu.regs.xpsr & 0xF0000000, 0x00000000, "ALU-reg must not touch flags in IT");
    // Vector F: TST in IT still SETS flags: ite eq/tsteq r0,r1/movne r2,#0
    // (0xBF0C 0x4208 0x2200). Entry Z=1 (EQ true): tsteq TAKEN,
    // r0=0xFF&r1=0x0F -> 0x0F != 0 clears Z (a non-setting TST would
    // leave Z=1). Slot 2 then sees live NE (Z=0) and movne executes
    // (r2=0) without touching flags (stays N=0,Z=0).
    for (i, w) in [0xBF0Cu16, 0x4208, 0x2200].iter().enumerate() {
        mem.write16(0x20002000 + i as u32 * 2, *w);
    }
    cpu.regs.r[0] = 0xFF;
    cpu.regs.r[1] = 0x0F;
    cpu.regs.r[2] = 99;
    cpu.regs.xpsr = 0x40000000; // Z=1
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[2], 0, "movne on live-NE must still write in IT");
    assert_eq!(cpu.regs.xpsr & 0xF0000000, 0x00000000, "tsteq in IT must set flags (Z cleared)");
}

#[test]
fn bare_subreg_sets_flags() {
    // subs r3,r3,r0 (1A1B) unpredicated with equal inputs -> Z=1.
    // Run EXACTLY 1 step: run_snippet's trailing NOPs (movs r0,r0) would
    // clobber Z and mask the assertion.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write16(0x20002000, 0x1A1B);
    cpu.regs.r[3] = 0x64;
    cpu.regs.r[0] = 0x64;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.r[3], 0);
    assert_eq!((cpu.regs.xpsr >> 30) & 1, 1, "Z");
}

#[test]
fn ldrsh_reg_sx() {
    // ldrsh.w r2,[r0,r3,lsl#2] (F930 2023): signed halfword, no writeback.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write16(0x20002000, 0xF930);
    mem.write16(0x20002002, 0x2023);
    mem.write16(0x20003000, 0xFF80); // -128
    cpu.regs.r[0] = 0x20003000;
    cpu.regs.r[3] = 0;
    cpu.regs.r[9] = 0x20003000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.r[2], 0xFFFFFF80);
    assert_eq!(cpu.regs.r[0], 0x20003000, "no writeback to Rn");
}

#[test]
fn cmp13_n_flag() {
    // cmp r3,#3 with r3=1 -> N=1,Z=0,C=0,V=0 (S_Start's LE depends on N).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write16(0x20002000, 0x2B03);
    cpu.regs.r[3] = 1;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    let x = cpu.regs.xpsr;
    assert_eq!((x >> 31) & 1, 1, "N");
    assert_eq!((x >> 30) & 1, 0, "Z");
    assert_eq!((x >> 29) & 1, 0, "C");
    assert_eq!((x >> 28) & 1, 0, "V");
}

#[test]
fn strcasecmp_pairs() {
    // newlib strcasecmp via doom firmware: equal-ci, differ-byte-0,
    // differ-byte-4 (doom1 vs doom2 must differ: D_FindIWAD depends on it).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot_doom();
    let sys = crate::sys();
    for (i, b) in b"doom1.wad\0".iter().enumerate() { mem.write8(0x20003000 + i as u32, *b); }
    for (i, b) in b"heretic1.wad\0".iter().enumerate() { mem.write8(0x20003100 + i as u32, *b); }
    for (i, b) in b"DOOM1.WAD\0".iter().enumerate() { mem.write8(0x20003200 + i as u32, *b); }
    for (i, b) in b"doom2.wad\0".iter().enumerate() { mem.write8(0x20003300 + i as u32, *b); }
    mem.write16(0x20001000, 0xE7FE);
    for ((a, b), want_ne) in [((0x20003000, 0x20003100), true), ((0x20003000, 0x20003200), false), ((0x20003000, 0x20003300), true)] {
        cpu.regs.r[0] = a;
        cpu.regs.r[1] = b;
        cpu.regs.r[14] = 0x20001001;
        cpu.regs.r[15] = doom_sym("strcasecmp") | 1;
        for _ in 0..100000 {
            cpu.run(sys, &mut mem, 1);
            if (cpu.regs.r[15] & !1) == 0x20001000 { break; }
            if cpu.fault.is_some() { break; }
        }
        let r = cpu.regs.r[0] as i32;
        assert_eq!(r != 0, want_ne, "strcasecmp pair");
    }
}


#[test]
fn can_inject_native() {
    let _g = lock_boot();
    let bin = include_bytes!("../../../firmware/can_host_rx/can_host_rx.bin");
    let sp = u32::from_le_bytes([bin[0], bin[1], bin[2], bin[3]]);
    let pc = u32::from_le_bytes([bin[4], bin[5], bin[6], bin[7]]);
    let sys = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys);
    let mut cpu = Cpu::new(sp, pc | 1);
    let mut mem = FlatMemory::new(0x100000, 0x20000);
    mem.load(bin, 0x08000000);
    crate::system::get_uart_output().lock().unwrap().clear();
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    for _ in 0..30 { cpu.run(sys, &mut mem, 100_000); }
    crate::peripherals::can::can_inject(sys, 0x123, 8, b"HELLO!!!", false, false);
    for _ in 0..30 { cpu.run(sys, &mut mem, 100_000); crate::tick_n(100_000); }
    eprintln!("rf0r={:08x} rf1r={:08x}", mem.read32(0x40006400 + 0x1B4 - 0x40), mem.read32(0x40006400 + 0x1B4 - 0x40 + 4));
    for f in 0..2 {
        for sl in 0..3 {
            let b = 0x40006400 + 0x1B0 + (f * 3 + sl) as u32 * 0x10;
            eprintln!("fifo{f} slot{sl}: tir={:08x} tdtr={:08x} tdlr={:08x} tdhr={:08x}",
                mem.read32(b), mem.read32(b + 8), mem.read32(b + 12), mem.read32(b + 16));
        }
    }
    let rir = mem.read32(0x40006400 + 0x1B0);
    let rdlr = mem.read32(0x40006400 + 0x1B8);
    let rdhr = mem.read32(0x40006400 + 0x1BC);
    eprintln!("rir={:08x} id={:03x} rdlr={:08x} rdhr={:08x}", rir, (rir >> 21) & 0x7FF, rdlr, rdhr);
    let u = crate::system::get_uart_output().lock().unwrap().clone();
    eprintln!("uart tail: {:?}", &u[u.len().saturating_sub(80)..]);
}

#[test]
fn lsr_reg_zero_noop() {
    // LSRS-reg with Rs==0 is a no-op (result + carry preserved); the
    // immediate-#0-means-32 rule must NOT apply. DOOM's `(v >> (i*8))`
    // nibble/byte extracts with i==0 returned 0 (patch id 0x120).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    // lsrs r2, r3, r1 (FA T2 LSR-reg: check exact encoding via GAS? use
    // 16-bit T1 LSRS-reg: 000100_xxxx? T1 LSR-reg = 010000_0010_Rm_Rd
    mem.write16(0x20002000, 0x408B); // lsrs r3, r1? (0100000010100011: Rm=1,Rd=3)
    cpu.regs.r[3] = 0x12345678;
    cpu.regs.r[1] = 0;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.r[3], 0x12345678);
}

#[test]
fn fpu_mvfr_and_cpacr_reset() {
    // M4F ID values (M4F TRM) + CPACR/FPSCR/S-file reset state. Grounds the
    // FPU bring-up: guests probe MVFR0-2 at 0xE000EF40-48 and enable CP10/11
    // via CPACR before the first VFP insn.
    let _g = lock_boot();
    let (cpu, mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    assert_eq!(mem.read32(0xE000EF40), 0x1011_0021, "MVFR0");
    assert_eq!(mem.read32(0xE000EF44), 0x1100_0011, "MVFR1");
    assert_eq!(mem.read32(0xE000EF48), 0x0000_0040, "MVFR2");
    assert_eq!(mem.read32(0xE000ED88), 0, "CPACR reset disables FPU");
    assert_eq!(mem.read32(0xE000EF34) & 0xC000_0000, 0xC000_0000, "FPCCR ASPEN|LSPEN");
    assert_eq!(cpu.regs.fpscr, 0, "FPSCR reset");
    assert!(cpu.regs.s.iter().all(|&w| w == 0), "S-file reset");
}

#[test]
fn fpu_nocp_faults_and_latches_ufsr() {
    // vmov.f32 s0, #1.0 (EEB7 0A00) with CPACR==0: loud fault (no delivery
    // in tests) + UFSR NOCP latched (CFSR bit 19). Non-FPU coproc (0xC)
    // faults regardless of CPACR. One locked boot: the latch lives in the
    // process-global model, so no fresh boot may intervene before the read.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write32(0xE000ED88, 0); // do not rely on reset: parallel tests share SYS
    mem.write16(0x20002000, 0xEEB7);
    mem.write16(0x20002002, 0x0A00);
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_some(), "FPU insn without CPACR must fault");
    assert_ne!(mem.read32(0xE000ED28) & 0x0008_0000, 0, "UFSR NOCP latched");
    // coproc 0xC (not FPU) faults even with CPACR fully enabled.
    mem.write32(0xE000ED88, 0x00F0_0000);
    cpu.fault = None;
    mem.write16(0x20002000, 0xEEC7);
    mem.write16(0x20002002, 0x0C00);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_some(), "non-FPU coproc must fault");
}

/// FPU snippet runner: fresh boot, CPACR full access (explicit: SYS is
/// process-global), S-file/FPSCR seeding, run, return owned state. Model
/// state must not be read after return (another test may re-boot); cpu and
/// RAM results are stable.
fn run_fpu_snippet(code: &[u16], regs: &[(usize, u32)], sregs: &[(usize, u32)], fpscr: u32, n: u32) -> (Cpu, FlatMemory) {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write32(0xE000ED88, 0x00F0_0000); // CP10+CP11 full access
    for (i, w) in code.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    for &(r, v) in regs {
        cpu.regs.r[r] = v;
    }
    for &(r, v) in sregs {
        cpu.regs.s[r] = v;
    }
    cpu.regs.fpscr = fpscr;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, n);
    assert!(cpu.fault.is_none(), "fpu fault: pc={:08x} op1={:04x} op2={:04x}",
        cpu.fault.map(|f| f.pc).unwrap_or(0), cpu.fault.map(|f| f.op1).unwrap_or(0),
        cpu.fault.map(|f| f.op2).unwrap_or(0));
    (cpu, mem)
}

#[test]
fn fpu_vmov_imm() {
    // GAS: vmov.f32 s0,#1.0=EEB7 0A00; vmov.f32 s5,#-0.5=EEFE 2A00;
    // vmov.f32 s0,#6.75=EEB1 0A0B (VFPExpandImm pins).
    let (cpu, _) = run_fpu_snippet(&[0xEEB7, 0x0A00], &[], &[], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x3F80_0000);
    let (cpu, _) = run_fpu_snippet(&[0xEEFE, 0x2A00], &[], &[], 0, 1);
    assert_eq!(cpu.regs.s[5], 0xBF00_0000);
    let (cpu, _) = run_fpu_snippet(&[0xEEB1, 0x0A0B], &[], &[], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x40D8_0000);
    assert_ne!(cpu.regs.control & 4, 0, "FPCA set by FPU use");
}

#[test]
fn fpu_vmov_reg_and_core() {
    // vmov.f32 s0,s1=EEB0 0A60; vmov s4,r5=EE02 5A10; vmov r4,s5=EE12 4A90.
    let (cpu, _) = run_fpu_snippet(&[0xEEB0, 0x0A60], &[], &[(1, 0x4049_0FDB)], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x4049_0FDB);
    let (cpu, _) = run_fpu_snippet(&[0xEE02, 0x5A10], &[(5, 0xDEAD_BEEF)], &[], 0, 1);
    assert_eq!(cpu.regs.s[4], 0xDEAD_BEEF);
    let (cpu, _) = run_fpu_snippet(&[0xEE12, 0x4A90], &[], &[(5, 0x1234_5678)], 0, 1);
    assert_eq!(cpu.regs.r[4], 0x1234_5678);
    // High regs: vmov s20,r4=EE0A 4A10; vmov r4,s20=EE1A 4A10.
    let (cpu, _) = run_fpu_snippet(&[0xEE0A, 0x4A10], &[(4, 0xA5A5_A5A5)], &[], 0, 1);
    assert_eq!(cpu.regs.s[20], 0xA5A5_A5A5);
    let (cpu, _) = run_fpu_snippet(&[0xEE1A, 0x4A10], &[], &[(20, 0x5A5A_5A5A)], 0, 1);
    assert_eq!(cpu.regs.r[4], 0x5A5A_5A5A);
}

#[test]
fn fpu_vmov_double_pair() {
    // vmov r4,r5,d6=EC55 4B16 (r4=S12, r5=S13); reverse EC45 4B16.
    let (cpu, _) = run_fpu_snippet(&[0xEC55, 0x4B16], &[], &[(12, 0x1111_1111), (13, 0x2222_2222)], 0, 1);
    assert_eq!(cpu.regs.r[4], 0x1111_1111);
    assert_eq!(cpu.regs.r[5], 0x2222_2222);
    let (cpu, _) = run_fpu_snippet(&[0xEC45, 0x4B16], &[(4, 0x3333_3333), (5, 0x4444_4444)], &[], 0, 1);
    assert_eq!(cpu.regs.s[12], 0x3333_3333);
    assert_eq!(cpu.regs.s[13], 0x4444_4444);
}

#[test]
fn fpu_vmrs_vmsr() {
    // vmrs APSR_nzcv,fpscr=EEF1 FA10 imports NZCV only; vmrs r0,fpscr=EEF1
    // 0A10 moves the whole word; vmsr fpscr,r0=EEE1 0A10 is masked.
    let (cpu, _) = run_fpu_snippet(&[0xEEF1, 0xFA10], &[], &[], 0xE000_0000, 1);
    assert_eq!(cpu.regs.xpsr & 0xF000_0000, 0xE000_0000);
    let (cpu, _) = run_fpu_snippet(&[0xEEF1, 0x0A10], &[], &[], 0x1234_5678, 1);
    assert_eq!(cpu.regs.r[0], 0x1234_5678);
    let (cpu, _) = run_fpu_snippet(&[0xEEE1, 0x0A10], &[(0, 0xFFFF_FFFF)], &[], 0, 1);
    assert_eq!(cpu.regs.fpscr, 0xFFC0_01FF, "VMSR writes NZCVQC+AHP/DN/FZ/RMode+enables/flags only");
}

#[test]
fn fpu_vldr_vstr() {
    // GAS: vstr s4,[r5,#8]=ED85 2A02; vldr s4,[r5,#8]=ED95 2A02;
    // vldr s5,[r0]=EDD0 2A00. Store+reload in ONE boot (RAM is zeroed fresh).
    let (cpu, mem) = run_fpu_snippet(
        &[0xED85, 0x2A02, 0xED95, 0x2A02, 0xEDD0, 0x2A00],
        &[(5, 0x2000_3000), (0, 0x2000_3008)], &[(4, 0x4049_0FDB)], 0, 3);
    assert_eq!(mem.read32(0x2000_3008), 0x4049_0FDB, "vstr wrote RAM");
    assert_eq!(cpu.regs.s[4], 0x4049_0FDB, "reload via vldr s4");
    assert_eq!(cpu.regs.s[5], 0x4049_0FDB, "high-reg vldr s5");
    // Double: vldr d1,[r0]=ED90 1B00 / vstr d1,[r0]=ED80 1B00 round-trip.
    let (cpu, mem) = run_fpu_snippet(&[0xED80, 0x1B00, 0xED90, 0x1B00], &[(0, 0x2000_3100)], &[(2, 0xAAAAAAAA), (3, 0xBBBB_BBBB)], 0, 2);
    assert_eq!(mem.read32(0x2000_3100), 0xAAAAAAAA);
    assert_eq!(mem.read32(0x2000_3104), 0xBBBB_BBBB);
    assert_eq!((cpu.regs.s[2], cpu.regs.s[3]), (0xAAAAAAAA, 0xBBBB_BBBB));
}

#[test]
fn fpu_vldm_vstm_push_pop() {
    // vstmia r4,{s4-s7}=EC84 2A04 / vldmia r4,{s4-s7}=EC94 2A04;
    // vpush {s0-s3}=ED2D 0A04 / vpop {s0-s3}=ECBD 0A04; D-list EC84
    // 2B04/EC94 2B04; writeback vstmia r4!,{s16-s19}=ECA4 8A04.
    let seeds = [(4, 0x1111_1111), (5, 0x2222_2222), (6, 0x3333_3333), (7, 0x4444_4444)];
    let (cpu, mem) = run_fpu_snippet(&[0xEC84, 0x2A04], &[(4, 0x2000_3200)], &seeds, 0, 1);
    assert_eq!((mem.read32(0x2000_3200), mem.read32(0x2000_320C)), (0x1111_1111, 0x4444_4444));
    assert_eq!(cpu.regs.r[4], 0x2000_3200, "no writeback without !");
    let (cpu, _) = run_fpu_snippet(
        &[0xEC84, 0x2A04, 0xEC94, 0x2A04], &[(4, 0x2000_3300)], &seeds, 0, 2);
    assert_eq!((cpu.regs.s[4], cpu.regs.s[5], cpu.regs.s[6], cpu.regs.s[7]),
        (0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444), "store+reload round-trip");
    // push/pop round-trip on the real stack.
    let (cpu, _) = run_fpu_snippet(
        &[0xED2D, 0x0A04, 0xECBD, 0x0A04], &[(13, 0x2000_4000)],
        &[(0, 0xAAAAAAAA), (1, 0xBBBB_BBBB), (2, 0xCCCC_CCCC), (3, 0xDDDD_DDDD)], 0, 2);
    assert_eq!((cpu.regs.s[0], cpu.regs.s[1], cpu.regs.s[2], cpu.regs.s[3]),
        (0xAAAAAAAA, 0xBBBB_BBBB, 0xCCCC_CCCC, 0xDDDD_DDDD));
    assert_eq!(cpu.regs.r[13], 0x2000_4000, "push+pop restores SP");
    // D-list + writeback.
    let (cpu, _) = run_fpu_snippet(
        &[0xEC84, 0x2B04, 0xEC94, 0x2B04], &[(4, 0x2000_3400)],
        &[(4, 0xAAAAAAAA), (5, 0xBBBB_BBBB)], 0, 2);
    assert_eq!((cpu.regs.s[4], cpu.regs.s[5]), (0xAAAAAAAA, 0xBBBB_BBBB), "d2-d3 round-trip");
    let (cpu, _) = run_fpu_snippet(&[0xECA4, 0x8A04], &[(4, 0x2000_3500)], &[(16, 1)], 0, 1);
    assert_eq!(cpu.regs.r[4], 0x2000_3510, "vstmia! writes back +16");
}

#[test]
fn fpu_rejects() {
    // sz=1 data-processing (no f64 on FPv4-SP), DB without writeback, bad
    // P/U combo, VLDM Rn=PC, D-list overflow, VMOV Rt=PC.
    for code in [
        [0xEE30u16, 0x0B81u16], // vadd sz=1
        [0xEE80, 0x0AD1u16],    // opc1 8 + op 1: no such op
        [0xEE30, 0x0A91u16],    // vadd shape with op2[4]=1 (reserved)
        [0xEEB6, 0x0A20u16],    // B-group opc2=6, opb3=000: unallocated selector.
                                // (opc2=6,opb3=010 = VRINTR.F32 EEB6 0A60 is a
                                // legit DDI0553 FPv5 scalar encoding — it executes;
                                // see fpu_scalar_vrint_plain. opb3=110 is VRINTZ.)
        [0xEC90, 0x0A00],       // VLDMIA imm8=0: no registers (single form
                                // P=1,U=0,W=0 IS valid VSTR — iNav executes it)
        [0xEC50, 0x0A04],       // P=1,U=1: no such mode (also VMOV-2reg shape? op2 0A04: (0x04&0xD0)=0x00 != 0x10, falls to VLDM -> bad P/U)
        [0xEC9F, 0x0A04],       // vldmia pc,{s0-s3}
        [0xEC94, 0xEB08],       // vldmia r4,{d14-d17}: d17 > 15
        [0xEE10, 0xFA10],       // vmov pc,s0
    ] {
        let _g = lock_boot();
        let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
        mem.write32(0xE000ED88, 0x00F0_0000);
        for (i, w) in code.iter().enumerate() {
            mem.write16(0x20002000 + (i as u32) * 2, *w);
        }
        cpu.regs.r[15] = 0x20002001;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 1);
        assert!(cpu.fault.is_some(), "must fault: {:04x} {:04x}", code[0], code[1]);
    }
}


#[test]
fn fpu_arith_basic() {
    // GAS: vadd s4,s5,s6=EE32 2A83; vsub=EE32 2AC3; vmul s4,s5,s6=EE22
    // 2A83; vdiv=EE82 2A83; vmla s0,s1,s2=EE00 0A81; vmls=EE00 0AC1;
    // vnmla=EE10 0AC1.
    let f = |x: f32| x.to_bits();
    let (cpu, _) = run_fpu_snippet(&[0xEE32, 0x2A83], &[], &[(5, f(2.5)), (6, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[4], f(4.0));
    assert_eq!(cpu.regs.fpscr & 0x1F, 0, "exact add sets no flags");
    let (cpu, _) = run_fpu_snippet(&[0xEE32, 0x2AC3], &[], &[(5, f(2.5)), (6, f(5.0))], 0, 1);
    assert_eq!(cpu.regs.s[4], f(-2.5));
    let (cpu, _) = run_fpu_snippet(&[0xEE22, 0x2A83], &[], &[(5, f(2.0)), (6, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[4], f(3.0));
    let (cpu, _) = run_fpu_snippet(&[0xEE82, 0x2A83], &[], &[(5, f(7.0)), (6, f(2.0))], 0, 1);
    assert_eq!(cpu.regs.s[4], f(3.5));
    let (cpu, _) = run_fpu_snippet(&[0xEE00, 0x0A81], &[], &[(0, f(1.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(7.0), "vmla unfused");
    let (cpu, _) = run_fpu_snippet(&[0xEE00, 0x0AC1], &[], &[(0, f(10.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(4.0), "vmls");
    let (cpu, _) = run_fpu_snippet(&[0xEE10, 0x0AC1], &[], &[(0, f(1.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(-7.0), "vnmla");
}

#[test]
fn fpu_vsub_vn7_not_vrintx() {
    // Regression (fpu_g4 guest find): EE77 7A67 = vsub.f32 s15,s14,s15
    // was claimed by the plain-VRINT arm (gate lacked the bit23=1
    // term: EE77 has Vn=7 matching opc2=7 with bit23=0) and executed
    // as VRINTX (dest = Vm copy). 2.25-1.5 must be 0.75.
    let f = |x: f32| x.to_bits();
    let (cpu, _) = run_fpu_snippet(&[0xEE77, 0x7A67], &[], &[(14, f(2.25)), (15, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[15], f(0.75), "vsub s15=s14-s15 (EE77 7A67)");
    let (cpu, _) = run_fpu_snippet(&[0xEE77, 0x7A67], &[], &[(14, f(5.0)), (15, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[15], f(3.5), "vsub s15=s14-s15 (5.0-1.5)");
    let (cpu, _) = run_fpu_snippet(&[0xEE77, 0x7A67], &[], &[(14, f(1.5)), (15, f(2.25))], 0, 1);
    assert_eq!(cpu.regs.s[15], f(-0.75), "vsub s15=s14-s15 (1.5-2.25)");
    // Neighbour shapes stay DP: EE77 7A63 = vsub s15,s14,s7.
    let (cpu, _) = run_fpu_snippet(&[0xEE77, 0x7A63], &[], &[(14, f(2.25)), (7, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[15], f(0.75), "vsub s15=s14-s7 (EE77 7A63)");
    // Genuine VRINTX still claims its EEF7 form: vrintx s15,s15
    // rounds s15 per FPSCR (RN ties-even): 2.5 -> 2.0.
    let (cpu, _) = run_fpu_snippet(&[0xEEF7, 0x7A67], &[], &[(15, f(2.5))], 0, 1);
    assert_eq!(cpu.regs.s[15], f(2.0), "vrintx s15 (EEF7 7A67) still applies");
}

#[test]
fn fpu_arith_specials() {
    let f = |x: f32| x.to_bits();
    // Overflow: max+max -> +inf + OFC|IXC.
    let (cpu, _) = run_fpu_snippet(&[0xEE30, 0x0A81], &[], &[(1, f(f32::MAX)), (2, f(f32::MAX))], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x7F80_0000);
    assert_eq!(cpu.regs.fpscr & 0x1F, 0x04 | 0x10, "OFC|IXC");
    // Divide by zero: 1/0 -> +inf + DZC; 0/0 -> NaN + IOC; inf-inf -> NaN + IOC.
    let (cpu, _) = run_fpu_snippet(&[0xEE80, 0x0A81], &[], &[(1, f(1.0)), (2, 0)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7F80_0000, 0x02));
    let (cpu, _) = run_fpu_snippet(&[0xEE80, 0x0A81], &[], &[(1, 0), (2, 0)], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0x1F, 0x01, "0/0 IOC");
    assert_eq!(cpu.regs.s[0], 0x7FC0_0000);
    let (cpu, _) = run_fpu_snippet(&[0xEE30, 0x0A81], &[], &[(1, 0x7F80_0000), (2, 0xFF80_0000)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_0000, 0x01), "inf-inf IOC");
    // 0*inf -> NaN + IOC.
    let (cpu, _) = run_fpu_snippet(&[0xEE20, 0x0A81], &[], &[(1, 0), (2, 0x7F80_0000)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_0000, 0x01));
    // QNaN propagates quietly (same bits, no flag); SNaN -> IOC + quieted.
    let (cpu, _) = run_fpu_snippet(&[0xEE30, 0x0A81], &[], &[(1, 0x7FC0_1234), (2, f(1.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_1234, 0));
    let (cpu, _) = run_fpu_snippet(&[0xEE30, 0x0A81], &[], &[(1, 0x7F80_0001), (2, f(1.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_0001, 0x01), "SNaN quieted + IOC");
    // DN=1: any NaN result is the default NaN.
    let (cpu, _) = run_fpu_snippet(&[0xEE30, 0x0A81], &[], &[(1, 0x7FC0_1234), (2, f(1.0))], 1 << 25, 1);
    assert_eq!(cpu.regs.s[0], 0x7FC0_0000);
    // FZ=1 flushes subnormal inputs: 2^-127 * 2 -> +0, no flags.
    let (cpu, _) = run_fpu_snippet(&[0xEE20, 0x0A81], &[], &[(1, 0x0040_0000), (2, f(2.0))], 1 << 24, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0, 0));
    // Same without FZ: 2^-126 * 0.5 -> 2^-127 subnormal -> UFC (+IXC).
    let (cpu, _) = run_fpu_snippet(&[0xEE20, 0x0A81], &[], &[(1, 0x0080_0000), (2, f(0.5))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x0040_0000, 0x08 | 0x10));
    // Exact min-normal needs no flags: 2^-127 * 2 -> 2^-126, exact + normal.
    let (cpu, _) = run_fpu_snippet(&[0xEE20, 0x0A81], &[], &[(1, 0x0040_0000), (2, f(2.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x0080_0000, 0));
}

#[test]
fn fpu_sqrt_abs_neg() {
    let f = |x: f32| x.to_bits();
    // GAS: vsqrt s0,s1=EEB1 0AE0; vabs=EEB0 0AE0; vneg s0,s1=EEB1 0A60.
    let (cpu, _) = run_fpu_snippet(&[0xEEB1, 0x0AE0], &[], &[(1, f(4.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(2.0));
    let (cpu, _) = run_fpu_snippet(&[0xEEB1, 0x0AE0], &[], &[(1, f(2.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x3FB5_04F3, "sqrt(2)");
    let (cpu, _) = run_fpu_snippet(&[0xEEB1, 0x0AE0], &[], &[(1, f(-1.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_0000, 0x01), "sqrt(-1) IOC");
    let (cpu, _) = run_fpu_snippet(&[0xEEB0, 0x0AE0], &[], &[(1, f(-3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(3.0));
    let (cpu, _) = run_fpu_snippet(&[0xEEB1, 0x0A60], &[], &[(1, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(-1.0));
    // ABS/NEG never raise, even on SNaN (bit ops).
    let (cpu, _) = run_fpu_snippet(&[0xEEB0, 0x0AE0], &[], &[(1, 0xFF80_0001)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7F80_0001, 0));
}

#[test]
fn fpu_vcmp() {
    let f = |x: f32| x.to_bits();
    // GAS: vcmp s0,s1=EEB4 0A60; vcmp s0,#0=EEB5 0A40; vmrs=EEF1 FA10.
    // LT -> 0x8, EQ -> 0x6, GT -> 0x2, unordered -> 0x3 in FPSCR+APSR.
    for (a, b, want) in [(1.0f32, 2.0, 0x8u32), (1.0, 1.0, 0x6), (2.0, 1.0, 0x2)] {
        let (cpu, _) = run_fpu_snippet(
            &[0xEEB4, 0x0A60, 0xEEF1, 0xFA10], &[], &[(0, f(a)), (1, f(b))], 0, 2);
        assert_eq!(cpu.regs.fpscr & 0xF000_0000, want << 28, "fpscr {a} vs {b}");
        assert_eq!(cpu.regs.xpsr & 0xF000_0000, want << 28, "apsr {a} vs {b}");
    }
    // -0 == +0.
    let (cpu, _) = run_fpu_snippet(&[0xEEB5, 0x0A40], &[], &[(0, f(-0.0))], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0xF000_0000, 0x6000_0000);
    // QNaN: unordered, no flag. SNaN: unordered + IOC.
    let (cpu, _) = run_fpu_snippet(&[0xEEB4, 0x0A60], &[], &[(0, 0x7FC0_0000), (1, f(1.0))], 0, 1);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x3000_0000, 0));
    let (cpu, _) = run_fpu_snippet(&[0xEEB4, 0x0A60], &[], &[(0, 0x7F80_0001), (1, f(1.0))], 0, 1);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x3000_0000, 0x01));
}

#[test]
fn fpu_vcvt_int() {
    let f = |x: f32| x.to_bits();
    // GAS: vcvt.s32.f32=EEBD 0AC0; vcvt.u32.f32=EEBC 0AC0;
    // vcvt.f32.s32=EEB8 0AC0; vcvt.f32.u32=EEB8 0A40.
    // RNE ties-to-even: 1.5->2, 2.5->2 (not 3!), -1.5->-2, 0.5->0.
    for (x, want) in [(1.5f32, 2u32), (2.5, 2), (-1.5, 0xFFFF_FFFEu32), (0.5, 0), (2.6, 3)] {
        let (cpu, _) = run_fpu_snippet(&[0xEEBD, 0x0AC0], &[], &[(0, f(x))], 0, 1);
        assert_eq!(cpu.regs.s[0], want, "s32({x})");
    }
    let (cpu, _) = run_fpu_snippet(&[0xEEBC, 0x0AC0], &[], &[(0, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[0], 2);
    // Invalid: NaN->0, +overflow saturates, -overflow saturates, all + IOC.
    let (cpu, _) = run_fpu_snippet(&[0xEEBD, 0x0AC0], &[], &[(0, 0x7FC0_0000)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0, 0x01));
    let (cpu, _) = run_fpu_snippet(&[0xEEBD, 0x0AC0], &[], &[(0, f(1e20))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FFF_FFFF, 0x01));
    let (cpu, _) = run_fpu_snippet(&[0xEEBD, 0x0AC0], &[], &[(0, f(-1e20))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x8000_0000, 0x01));
    let (cpu, _) = run_fpu_snippet(&[0xEEBC, 0x0AC0], &[], &[(0, f(4294967295.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0xFFFF_FFFF, 0x01), "u32 range");
    // Exact: i32::MIN is valid and exact (no IXC); 1.5 is inexact (IXC).
    let (cpu, _) = run_fpu_snippet(&[0xEEBD, 0x0AC0], &[], &[(0, f(-2147483648.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x8000_0000, 0));
    let (cpu, _) = run_fpu_snippet(&[0xEEBD, 0x0AC0], &[], &[(0, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0x1F, 0x10, "inexact IXC");
    // int->float: exact (no IXC) vs inexact (IXC).
    let (cpu, _) = run_fpu_snippet(&[0xEEB8, 0x0AC0], &[], &[(0, 42)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (f(42.0), 0));
    let (cpu, _) = run_fpu_snippet(&[0xEEB8, 0x0AC0], &[], &[(0, 0x1234_5678)], 0, 1);
    assert_eq!(cpu.regs.s[0], (0x1234_5678i32 as f32).to_bits());
    assert_eq!(cpu.regs.fpscr & 0x1F, 0x10);
    // RMode via VMSR: toward-zero turns 1.9 into 1 (RNE would give 2).
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEEBD, 0x0AC0], &[(0, 3 << 22)], &[(0, f(1.9))], 0, 2);
    assert_eq!(cpu.regs.s[0], 1);
}

#[test]
fn fpu_vcvt_rounding_modes() {
    // FE-space rounding conversions (GAS vcvtprobe.s in .pw-scratch):
    // vcvtp/m/n.s32.f32 s15,s14 = FEFE/FEFF/FEFD 7AC7; vcvtp.u32.f32 =
    // FEFE 7A47. The rounding mode is FORCED by the encoding — FPSCR
    // RMode (seeded RZ) must not leak in. Pre-fix every FE form faulted
    // (OpenMV4 hit vcvtp.s32.f32 in stm_pwm_start and died).
    let f = |x: f32| x.to_bits();
    let rz = 3 << 22;
    for (code, x, want) in [
        (0xFEFEu16, -1.5f32, 0xFFFF_FFFFu32), // P: ceil(-1.5) = -1
        (0xFEFF, -1.5, 0xFFFF_FFFEu32),       // M: floor(-1.5) = -2
        (0xFEFD, 2.5, 3u32),                  // N: ties away (RNE gives 2)
        (0xFEFD, -2.5, 0xFFFF_FFFDu32),       // N: ties away -> -3
        (0xFEFE, 0.5, 1u32),                  // P
        (0xFEFF, 0.5, 0u32),                  // M
    ] {
        let (cpu, _) = run_fpu_snippet(&[code, 0x7AC7], &[], &[(14, f(x))], rz, 1);
        assert_eq!(cpu.regs.s[15], want, "code={code:04x} x={x}");
        assert_ne!(cpu.regs.control & 4, 0, "FPCA set by FPU use");
    }
    // Unsigned: vcvtp.u32.f32 FEFE 7A47: 0.5 -> 1; -1.5 -> saturate 0 + IOC.
    let (cpu, _) = run_fpu_snippet(&[0xFEFE, 0x7A47], &[], &[(14, f(0.5))], 0, 1);
    assert_eq!(cpu.regs.s[15], 1);
    let (cpu, _) = run_fpu_snippet(&[0xFEFE, 0x7A47], &[], &[(14, f(-1.5))], 0, 1);
    assert_eq!((cpu.regs.s[15], cpu.regs.fpscr & 0x1F), (0, 0x01), "u32 neg invalid");
    // DP forms (GAS vcvtprobe3.s): vcvtp.s32.f64 s0,d0 = FEBE 0BC0;
    // vcvtn.s32.f64 s0,d0 = FEBD 0BC0.
    let (cpu, _) = run_fpdp_snippet(
        &[0xFEBE, 0x0BC0], &[], &[], &[(0, (-1.5f64).to_bits())], 0, 1, true);
    assert_eq!(cpu.regs.s[0], 0xFFFF_FFFF, "DP vcvtp ceil(-1.5)");
    let (cpu, _) = run_fpdp_snippet(
        &[0xFEBD, 0x0BC0], &[], &[], &[(0, (2.5f64).to_bits())], 0, 1, true);
    assert_eq!(cpu.regs.s[0], 3, "DP vcvtn ties away");
}

#[test]
fn fpu_vcvtr_ties_away() {
    // EE-space VCVTR (GAS .pw-scratch/ae3imlib/gas): vcvtr.s32.f32
    // s15,s15 = EEFD 7A67, vcvtr.u32.f32 = EEFC 7A67 (opc2 C/D, opb3=2).
    // Rounding is FORCED nearest-ties-away — FPSCR RMode (seeded RZ)
    // must not leak in, and RNE must not be used (2.5 -> 3, not 2).
    // AE3 imlib_get_histogram faulted UNDEFINSTR here (the (C,6)/(D,6)
    // plain-VCVT arms gated opb3==6 only). DP forms: vcvtr.s32.f64
    // s0,d0 = EEBD 0B40, u32 = EEBC 0B40.
    let f = |x: f32| x.to_bits();
    let rz = 3 << 22;
    for (code, x, want) in [
        (0xEEFDu16, 2.5f32, 3u32),
        (0xEEFD, -2.5, 0xFFFF_FFFDu32),
        (0xEEFD, 1.4, 1u32),
        (0xEEFD, -1.4, 0xFFFF_FFFFu32),
    ] {
        let (cpu, _) = run_fpu_snippet(&[code, 0x7A67], &[], &[(15, f(x))], rz, 1);
        assert_eq!(cpu.regs.s[15], want, "vcvtr.s32 x={x}");
    }
    let (cpu, _) = run_fpu_snippet(&[0xEEFD, 0x7A67], &[], &[(15, f(3.0e9))], rz, 1);
    assert_eq!((cpu.regs.s[15], cpu.regs.fpscr & 0x1F), (0x7FFF_FFFF, 0x01), "vcvtr.s32 overflow");
    let (cpu, _) = run_fpu_snippet(&[0xEEFC, 0x7A67], &[], &[(15, f(2.5))], rz, 1);
    assert_eq!(cpu.regs.s[15], 3, "vcvtr.u32 ties away");
    let (cpu, _) = run_fpu_snippet(&[0xEEFC, 0x7A67], &[], &[(15, f(-1.5))], rz, 1);
    assert_eq!((cpu.regs.s[15], cpu.regs.fpscr & 0x1F), (0, 0x01), "vcvtr.u32 neg invalid");
    let (cpu, _) = run_fpdp_snippet(
        &[0xEEBD, 0x0B40], &[], &[], &[(0, 2.5f64.to_bits())], rz, 1, true);
    assert_eq!(cpu.regs.s[0], 3, "DP vcvtr.s32 ties away");
    let (cpu, _) = run_fpdp_snippet(
        &[0xEEBC, 0x0B40], &[], &[], &[(0, (-1.5f64).to_bits())], rz, 1, true);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0, 0x01), "DP vcvtr.u32 neg invalid");
}

#[test]
fn fpu_py_image_median_range_seq_preserves_gp() {
    // AE3 py_image_median percentile-range sequence (8017083c-48):
    // vmov.f32 s15,#1.0 (EEF7 7A00); vcmpe.f32 s0,s15 (EEB4 0AE7);
    // vmrs APSR_nzcv,fpscr (EEF1 FA10); vmov.f32 s16,s0 (EEB0 8A40).
    // One of them wrote GP r7 (0x201a324 -> 0xDF000000) on AE3,
    // corrupting the src image pointer held across the range check.
    // Isolate each with an r7 sentinel.
    let sent = 0x201A_324u32;
    let (cpu, _) = run_fpu_snippet(&[0xEEF7, 0x7A00], &[(7, sent)], &[(0, 0x3F00_0000)], 0, 1);
    assert_eq!(cpu.regs.r[7], sent, "vmov-imm preserves r7");
    assert_eq!(cpu.regs.s[15], 0x3F80_0000, "vmov-imm s15=1.0");
    let (cpu, _) = run_fpu_snippet(
        &[0xEEB4, 0x0AE7], &[(7, sent)], &[(0, 0x3F00_0000), (15, 0x3F80_0000)], 0, 1);
    assert_eq!(cpu.regs.r[7], sent, "vcmpe preserves r7");
    let (cpu, _) = run_fpu_snippet(&[0xEEF1, 0xFA10], &[(7, sent)], &[], 0, 1);
    assert_eq!(cpu.regs.r[7], sent, "vmrs-apstr preserves r7");
    let (cpu, _) = run_fpu_snippet(&[0xEEB0, 0x8A40], &[(7, sent)], &[(0, 0x3F00_0000)], 0, 1);
    assert_eq!(cpu.regs.r[7], sent, "vmov-reg preserves r7");
    assert_eq!(cpu.regs.s[16], 0x3F00_0000, "vmov-reg s16=s0");
}

#[test]
fn fpu_py_image_median_range_seq_v8m() {
    // Same AE3 range-check sequence on the v8m+MVE boot (mve_boot):
    // the F4-context pin passes, but on AE3 (v8m on) r7 was corrupted
    // inside this sequence. Replicate with v8m active + fp_dp on.
    let _g = lock_boot();
    let sent = 0x201A_324u32;
    // Per-insn isolation under v8m (each followed by b.n .):
    for (name, hw) in [
        ("vmov-imm", [0xEEF7u16, 0x7A00, 0xE7FE]),
        ("vcmpe", [0xEEB4, 0x0AE7, 0xE7FE]),
        ("vmrs", [0xEEF1, 0xFA10, 0xE7FE]),
        ("vmov-reg", [0xEEB0, 0x8A40, 0xE7FE]),
    ] {
        let (mut c1, mut m1) = mve_boot(&hw);
        c1.fp_dp = true;
        c1.regs.r[7] = sent;
        c1.regs.s[0] = 0x3F00_0000;
        c1.regs.s[15] = 0x3F80_0000;
        let s1 = crate::sys();
        c1.run(s1, &mut m1, 6);
        no_fault(&c1, &m1);
        assert_eq!(c1.regs.r[7], sent, "v8m {name} preserves r7");
    }
    let main: [u16; 9] = [0xEEF7, 0x7A00, 0xEEB4, 0x0AE7, 0xEEF1, 0xFA10, 0xEEB0, 0x8A40, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.fp_dp = true;
    cpu.regs.r[7] = sent;
    cpu.regs.s[0] = 0x3F00_0000; // 0.5f percentile
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[7], sent, "v8m range seq preserves r7");
    assert_eq!(cpu.regs.s[15], 0x3F80_0000, "s15=1.0");
    assert_eq!(cpu.regs.s[16], 0x3F00_0000, "s16=percentile");
}

#[test]
fn mve_viwdup_family() {
    // GAS (.pw-scratch/ae3imlib/gas/pwd.s, cortex-m55): viwdup.u8
    // q1,r2,r3,#1 = EE03 2F62 (AE3 vdebayer verbatim — faulted
    // UNDEFINSTR pre-fix), u16 = EE13 2F62, vdwdup.u8 = EE03 3F62
    // (bit12), vddup.u8 q0,r0,#2 = EE01 1F6F. Semantics per QEMU
    // do_viwdup: store offset, advance +/-imm with wrap at Rm,
    // Rn written back.
    let _g = lock_boot();
    // VIWDUP.U8: r2=0 start, r3=4 wrap, imm=1 -> 0,1,2,3 repeating.
    let (mut cpu, mut mem) = mve_boot(&[0xEE03, 0x2F62, 0xE7FE]);
    cpu.regs.r[2] = 0;
    cpu.regs.r[3] = 4;
    cpu.regs.q_write(1, [0xFFFF_FFFF; 4]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 1), [0x0302_0100; 4], "viwdup.u8 lanes");
    assert_eq!(cpu.regs.r[2], 0, "viwdup.u8 Rn writeback");
    // VIWDUP.U16: same ramp at halfword lanes.
    let (mut cpu, mut mem) = mve_boot(&[0xEE13, 0x2F62, 0xE7FE]);
    cpu.regs.r[2] = 0;
    cpu.regs.r[3] = 4;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 1), [0x0001_0000, 0x0003_0002, 0x0001_0000, 0x0003_0002], "viwdup.u16 lanes");
    assert_eq!(cpu.regs.r[2], 0, "viwdup.u16 Rn writeback");
    // VDWDUP.U8: 0 -> wrap to 3,2,1,0 repeating.
    let (mut cpu, mut mem) = mve_boot(&[0xEE03, 0x3F62, 0xE7FE]);
    cpu.regs.r[2] = 0;
    cpu.regs.r[3] = 4;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 1), [0x0102_0300; 4], "vdwdup.u8 lanes");
    assert_eq!(cpu.regs.r[2], 0, "vdwdup.u8 Rn writeback");
    // VDDUP.U8 (bit12=1, no wrap): 10,8,6,4,...
    let (mut cpu, mut mem) = mve_boot(&[0xEE01, 0x1F6F, 0xE7FE]);
    cpu.regs.r[0] = 10;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0)[0], 0x0406_080A, "vddup.u8 first word");
    assert_eq!(cpu.regs.r[0], 10, "vddup leaves Rt unchanged");
}

#[test]
fn mve_vmov_lane_to_gp() {
    // GAS grid (.pw-scratch/ae3imlib/gas/pmv.s): vmov.u8 r0,q0[1] =
    // EED0 0B30 (AE3 vdebayer_load_rows_inner verbatim — faulted
    // UNDEFINSTR pre-fix; only GP->lane was claimed), [15] = EEF1
    // 0B70, vmov.u16 r0,q0[3] = EEB0 0B70, vmov.32 r0,q0[1] =
    // EE30 0B10. Dest GP zero-extends.
    let _g = lock_boot();
    let q0 = [0x3322_1100u32, 0xDEAD_BEEF, 0x0000_0000, 0xAB00_0000];
    for (name, hw, want) in [
        ("u8[1]", [0xEED0u16, 0x0B30, 0xE7FE], 0x11u32),
        ("u8[15]", [0xEEF1, 0x0B70, 0xE7FE], 0xAB),
        ("u16[3]", [0xEEB0, 0x0B70, 0xE7FE], 0xDEAD),
        ("u32[1]", [0xEE30, 0x0B10, 0xE7FE], 0xDEAD_BEEF),
    ] {
        let (mut cpu, mut mem) = mve_boot(&hw);
        cpu.regs.q_write(0, q0);
        cpu.regs.r[0] = 0xFFFF_FFFF;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 6);
        no_fault(&cpu, &mem);
        assert_eq!(cpu.regs.r[0], want, "vmov {name} lane->GP");
    }
    // GP->lane direction (grid pmv2.s): vmov.8 q0[15],r0 = EE61 0B70
    // (AE3 vdebayer verbatim — the phase-2 arm's Qd=3-only gate
    // missed it), vmov.8 q0[0],r0 = EE40 0B10, vmov.16 q0[3],r0 =
    // EE20 0B70, vmov.32 q0[1],r0 = EE20 0B10.
    for (name, hw, qd, esize, idx) in [
        ("u8[15]", [0xEE61u16, 0x0B70, 0xE7FE], 0usize, 1usize, 15usize),
        ("u8[0]", [0xEE40, 0x0B10, 0xE7FE], 0, 1, 0),
        ("u16[3]", [0xEE20, 0x0B70, 0xE7FE], 0, 2, 3),
        ("u32[1]", [0xEE20, 0x0B10, 0xE7FE], 0, 4, 1),
    ] {
        let (mut cpu, mut mem) = mve_boot(&hw);
        cpu.regs.r[0] = 0xABCD_EF12;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 6);
        no_fault(&cpu, &mem);
        let want: u32 = match esize {
            1 => 0x12,
            2 => 0xEF12,
            _ => 0xABCD_EF12,
        };
        assert_eq!(crate::cpu::regs::q_elem(&mve_q(&cpu, qd), esize, idx), want, "vmov {name} GP->lane");
    }
}

#[test]
fn fpu_scalar_maxnm_minnm() {
    // Scalar VMAXNM/VMINNM.F32 (GAS-verified): vminnm s13,s13,s14 =
    // FEC6 6AC7; vmaxnm = FEC6 6A87 (o2 bit6 = min). Betaflight F722
    // unified hit vminnm in its config clamp and loud-halted: the
    // FE-space arm only claimed rounding-VCVT (opc2>=0xD), so every
    // scalar MAXNM faulted (and Vn>=13 forms were silently misdecoded
    // as VCVT). NaN law per rsemu FPMaxNum: quiet NaN yields the
    // other operand unchanged, SNaN propagates quieted + IOC; equal
    // zeros take the min/max sign (av|bv / av&bv).
    let f = |x: f32| x.to_bits();
    let (cpu, _) = run_fpu_snippet(&[0xFEC6, 0x6AC7], &[], &[(13, f(2.5)), (14, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.s[13], f(1.0), "vminnm clamp");
    let (cpu, _) = run_fpu_snippet(&[0xFEC6, 0x6A87], &[], &[(13, f(2.5)), (14, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.s[13], f(2.5), "vmaxnm");
    // QNaN operand yields the other UNCHANGED (rsemu FPMaxNum law);
    // SNaN propagates quieted + IOC even against a number.
    let (cpu, _) = run_fpu_snippet(&[0xFEC6, 0x6AC7], &[], &[(13, 0x7FC0_0000), (14, f(2.0))], 0, 1);
    assert_eq!(cpu.regs.s[13], f(2.0), "minnm QNaN yields other");
    let (cpu, _) = run_fpu_snippet(&[0xFEC6, 0x6AC7], &[], &[(13, 0x7F80_0001), (14, f(2.0))], 0, 1);
    assert_eq!((cpu.regs.s[13], cpu.regs.fpscr & 0x1F), (0x7FC0_0001, 0x01), "minnm SNaN propagates + IOC");
    // Equal zeros: min -> -0 (OR), max -> +0 (AND).
    let (cpu, _) = run_fpu_snippet(&[0xFEC6, 0x6AC7], &[], &[(13, 0x0000_0000), (14, 0x8000_0000)], 0, 1);
    assert_eq!(cpu.regs.s[13], 0x8000_0000, "minnm +0,-0 -> -0");
    let (cpu, _) = run_fpu_snippet(&[0xFEC6, 0x6A87], &[], &[(13, 0x0000_0000), (14, 0x8000_0000)], 0, 1);
    assert_eq!(cpu.regs.s[13], 0x0000_0000, "vmaxnm +0,-0 -> +0");
    // Vn>=13 shape (vminnm s0,s27,s2 = FE8D 0AC1) must not be stolen
    // by the rounding-VCVT arm (opc2=0xD there).
    let (cpu, _) = run_fpu_snippet(&[0xFE8D, 0x0AC1], &[], &[(27, f(3.0)), (2, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.5), "vminnm Vn=13 not VCVT");
}

#[test]
fn fpu_scalar_vsel() {
    // Scalar VSEL<cc>.F32 (rsemu fpisa decode_v5): FE window, bit23=0,
    // o2 bits6:4=00-style gate, cc=o1 bits5:4 (00 EQ, 01 VS, 10 GE,
    // 11 GT) against the INTEGER APSR NZCV (not FPSCR). BF F722 hit
    // vseleq s13,s13,s14 = FE46 6A87 right after the vminnm clamp.
    // CMP-reg prefixes seed APSR (GAS: cmp r0,r0=4280, cmp r0,r1=4288):
    // equal operands (Z=1); (0x80000000,1) overflow (V=1); (2,1) GT;
    // (1,2) GE false (N=1,V=0).
    let f = |x: f32| x.to_bits();
    let seed = &[(13usize, f(1.5)), (14usize, f(2.5))];
    // EQ true keeps Sn; EQ false (V set, Z clear) takes Sm.
    let (cpu, _) = run_fpu_snippet(&[0x4280, 0xFE46, 0x6A87], &[(0, 7), (1, 7)], seed, 0, 3);
    assert_eq!(cpu.regs.s[13], f(1.5), "vseleq Z=1 keeps Sn");
    let (cpu, _) = run_fpu_snippet(&[0x4288, 0xFE46, 0x6A87], &[(0, 0x8000_0000), (1, 1)], seed, 0, 3);
    assert_eq!(cpu.regs.s[13], f(2.5), "vseleq Z=0 takes Sm");
    // VS true under the same overflow flags (FE56 = cc01).
    let (cpu, _) = run_fpu_snippet(&[0x4288, 0xFE56, 0x6A87], &[(0, 0x8000_0000), (1, 1)], seed, 0, 3);
    assert_eq!(cpu.regs.s[13], f(1.5), "vselvs V=1 keeps Sn");
    // GT true (2>1, no overflow: N=0,Z=0,V=0); GE false (1<2: N=1,V=0).
    let (cpu, _) = run_fpu_snippet(&[0x4288, 0xFE76, 0x6A87], &[(0, 2), (1, 1)], seed, 0, 3);
    assert_eq!(cpu.regs.s[13], f(1.5), "vselgt keeps Sn");
    let (cpu, _) = run_fpu_snippet(&[0x4288, 0xFE66, 0x6A87], &[(0, 1), (1, 2)], seed, 0, 3);
    assert_eq!(cpu.regs.s[13], f(2.5), "vselge N!=V takes Sm");
}

#[test]
fn fpu_scalar_vrint_modes() {
    // VRINTA/N/P/M.F32 (rsemu fpisa decode_v5): FE window, cc=11,
    // bits19:18=10, o2 bits7:6=01, mode=o1 bits1:0 (00 Away, 01 Nearest
    // ties-even, 10 Plus, 11 Minus). vrinta s14,s0 = FEB8 7A40 (BF F722
    // hit it in its trig path). Inexact results raise IXC.
    let f = |x: f32| x.to_bits();
    let one = |code: u16, x: f32| run_fpu_snippet(&[code, 0x7A40], &[], &[(0, f(x))], 0, 1).0;
    assert_eq!(one(0xFEB8, 2.5).regs.s[14], f(3.0), "vrinta ties away +");
    assert_eq!(one(0xFEB8, -2.5).regs.s[14], f(-3.0), "vrinta ties away -");
    assert_eq!((one(0xFEB8, 2.4).regs.s[14], one(0xFEB8, 2.4).regs.fpscr & 0x10), (f(2.0), 0), "vrinta 2.4 no IXC (signal=false)");
    assert_eq!(one(0xFEB9, 2.5).regs.s[14], f(2.0), "vrintn ties even 2.5");
    assert_eq!(one(0xFEB9, 3.5).regs.s[14], f(4.0), "vrintn ties even 3.5");
    assert_eq!(one(0xFEBA, -2.5).regs.s[14], f(-2.0), "vrintp ceil");
    assert_eq!(one(0xFEBB, -2.5).regs.s[14], f(-3.0), "vrintm floor");
    assert_eq!(one(0xFEBB, 2.5).regs.s[14], f(2.0), "vrintm floor +");
}

#[test]
fn fpu_scalar_vrint_plain() {
    // Plain VRINTR/Z/X.F32 (rsemu fpisa data-other: opc1 1x11,
    // opc2=o1&0xF, opc3_high=o2 bit7): opc2=6,bit7=1 -> RintZ (BF F722:
    // vrintz s15,s15 = EEF6 7AE7); opc2=6,bit7=0 -> RintR (FPSCR mode,
    // no IXC); opc2=7,bit7=0 -> RintX (FPSCR mode, IXC raised).
    let f = |x: f32| x.to_bits();
    let (cpu, _) = run_fpu_snippet(&[0xEEF6, 0x7AE7], &[], &[(15, f(2.9))], 0, 1);
    assert_eq!((cpu.regs.s[15], cpu.regs.fpscr & 0x10), (f(2.0), 0), "vrintz trunc no IXC");
    let (cpu, _) = run_fpu_snippet(&[0xEEF6, 0x7AE7], &[], &[(15, f(-2.9))], 0, 1);
    assert_eq!(cpu.regs.s[15], f(-2.0), "vrintz neg trunc");
    // RintR follows FPSCR.RMode: RNE 2.6->3, RZ 2.6->2; never IXC.
    let (cpu, _) = run_fpu_snippet(&[0xEEF6, 0x7A67], &[], &[(15, f(2.6))], 0, 1);
    assert_eq!((cpu.regs.s[15], cpu.regs.fpscr & 0x10), (f(3.0), 0), "vrintr RNE no IXC");
    let (cpu, _) = run_fpu_snippet(&[0xEEF6, 0x7A67], &[], &[(15, f(2.6))], 3 << 22, 1);
    assert_eq!(cpu.regs.s[15], f(2.0), "vrintr RZ mode");
    // RintX same rounding, IXC raised on inexact.
    let (cpu, _) = run_fpu_snippet(&[0xEEF7, 0x7A67], &[], &[(15, f(2.6))], 0, 1);
    assert_eq!((cpu.regs.s[15], cpu.regs.fpscr & 0x10), (f(3.0), 0x10), "vrintx RNE + IXC");
    let (cpu, _) = run_fpu_snippet(&[0xEEF7, 0x7A67], &[], &[(15, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0x10, 0, "vrintx exact no IXC");
    // The former fpu_rejects fixture EEB6 0A60 is exactly vrintr.f32 s0,s1
    // (DDI0553 scalar VRINTR: opc2=6, opb3=010; LLVM cortex-m7 grid agrees,
    // opb3=000 at opc2=6 is <unknown>) — executes, never faults.
    let (cpu, _) = run_fpu_snippet(&[0xEEB6, 0x0A60], &[], &[(1, f(2.6))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x10), (f(3.0), 0), "vrintr s0,s1 executes");
}

#[test]
fn fpu_vcvt_fixed() {
    let f = |x: f32| x.to_bits();
    // GAS: vcvt.f32.s32 #16=EEBA 0AC8; vcvt.s32.f32 #16=EEBE 0AC8;
    // vcvt.f32.u32 #16=EEBB 0AC8; vcvt.f32.s32 #1=EEBA 0AEF.
    let (cpu, _) = run_fpu_snippet(&[0xEEBA, 0x0AC8], &[], &[(0, 0x0001_0000)], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.0), "Q16.16 1.0");
    let (cpu, _) = run_fpu_snippet(&[0xEEBE, 0x0AC8], &[], &[(0, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x0001_0000);
    let (cpu, _) = run_fpu_snippet(&[0xEEBA, 0x0AEF], &[], &[(0, 3)], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.5), "#1 frac");
    let (cpu, _) = run_fpu_snippet(&[0xEEBB, 0x0AC8], &[], &[(0, 0x0001_0000)], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.0), "unsigned Q16.16");
    // Negative fixed stays negative; overflow saturates + IOC.
    let (cpu, _) = run_fpu_snippet(&[0xEEBA, 0x0AC8], &[], &[(0, 0xFFFF_0000u32)], 0, 1);
    assert_eq!(cpu.regs.s[0], f(-1.0));
    let (cpu, _) = run_fpu_snippet(&[0xEEBE, 0x0AC8], &[], &[(0, f(100000.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FFF_FFFF, 0x01), "s32 #16 saturate");
}

#[test]
fn fpu_vcvt_f16() {
    let f = |x: f32| x.to_bits();
    // GAS: vcvtb.f32.f16=EEB2 0A60; vcvtt.f32.f16=EEB2 0AE0;
    // vcvtb.f16.f32=EEB3 0A60; vcvtt.f16.f32=EEB3 0AE0.
    let (cpu, _) = run_fpu_snippet(&[0xEEB2, 0x0A60], &[], &[(1, 0x3C00)], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.0), "bottom half");
    let (cpu, _) = run_fpu_snippet(&[0xEEB2, 0x0AE0], &[], &[(1, 0x3C00_0000)], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.0), "top half");
    let (cpu, _) = run_fpu_snippet(&[0xEEB2, 0x0A60], &[], &[(1, 0x0001)], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x3380_0000, "f16 subnormal 2^-24");
    let (cpu, _) = run_fpu_snippet(&[0xEEB2, 0x0A60], &[], &[(1, 0x7C00)], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x7F80_0000, "f16 inf");
    // f32->f16: 1.0->0x3C00 (low half, high preserved), 100000->inf+OFC|IXC.
    let (cpu, _) = run_fpu_snippet(&[0xEEB3, 0x0A60], &[], &[(0, 0xABCD_0000), (1, f(1.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0xABCD_3C00, 0));
    let (cpu, _) = run_fpu_snippet(&[0xEEB3, 0x0AE0], &[], &[(1, f(6.75))], 0, 1);
    assert_eq!(cpu.regs.s[0] >> 16, 0x46C0, "top-half 6.75");
    let (cpu, _) = run_fpu_snippet(&[0xEEB3, 0x0A60], &[], &[(1, f(100000.0))], 0, 1);
    assert_eq!((cpu.regs.s[0] & 0xFFFF, cpu.regs.fpscr & 0x1F), (0x7C00, 0x04 | 0x10));
    // Tiny: 1e-5 -> f16 subnormal 0xA8 + UFC|IXC.
    let (cpu, _) = run_fpu_snippet(&[0xEEB3, 0x0A60], &[], &[(1, f(1e-5))], 0, 1);
    assert_eq!((cpu.regs.s[0] & 0xFFFF, cpu.regs.fpscr & 0x1F), (0x00A8, 0x08 | 0x10));
    // f16 SNaN -> IOC (both directions); f32 SNaN narrows quieted.
    let (cpu, _) = run_fpu_snippet(&[0xEEB2, 0x0A60], &[], &[(1, 0x7C01)], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0x1F, 0x01);
    assert_eq!(cpu.regs.s[0] & 0x7FFF_FFFF, 0x7FC0_2000, "SNaN widened+quieted");
    let (cpu, _) = run_fpu_snippet(&[0xEEB3, 0x0A60], &[], &[(1, 0x7F80_0001)], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0x1F, 0x01);
    assert_eq!((cpu.regs.s[0] >> 10) & 0x1F, 0x1F, "narrowed NaN exp all-ones");
    assert_ne!(cpu.regs.s[0] & 0x3FF, 0, "narrowed NaN keeps payload");
}


#[test]
fn fpu_fma_fused() {
    let f = |x: f32| x.to_bits();
    // GAS (fpu11.s): vfma s0,s1,s2=EEA0 0A81; vfms=EEA0 0AC1;
    // vfnma s0,s1,s2=EE90 0AC1; vfnms=EE90 0A81.
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0A81], &[], &[(0, f(1.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(7.0));
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0AC1], &[], &[(0, f(10.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(4.0), "vfms");
    let (cpu, _) = run_fpu_snippet(&[0xEE90, 0x0AC1], &[], &[(0, f(1.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(-7.0), "vfnma");
    let (cpu, _) = run_fpu_snippet(&[0xEE90, 0x0A81], &[], &[(0, f(10.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(-4.0), "vfnms");
    // THE fused-vs-unfused discriminator: a=b=1+2^-23, acc=-(1+2^-22).
    // Unfused rounds a*b to 1+2^-22 first, then acc+p = 0. Fused keeps the
    // exact 2^-46 square term: result 2^-46 (exp 81-127, 0x28800000).
    let e = 2f32.powi(-23);
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0A81], &[], &[(0, f(-(1.0 + 2.0 * e))), (1, f(1.0 + e)), (2, f(1.0 + e))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x2880_0000, 0), "fused keeps eps^2");
    // Same inputs through UNfused vmla give exactly 0 (control case).
    let (cpu, _) = run_fpu_snippet(&[0xEE00, 0x0A81], &[], &[(0, f(-(1.0 + 2.0 * e))), (1, f(1.0 + e)), (2, f(1.0 + e))], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x0000_0000, "unfused rounds first");
    // Specials mirror unfused: 0*inf -> IOC; inf-inf -> IOC; QNaN quiet.
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0A81], &[], &[(0, f(1.0)), (1, 0), (2, 0x7F80_0000)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_0000, 0x01));
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0A81], &[], &[(0, 0xFF80_0000), (1, 0x7F80_0000), (2, f(1.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_0000, 0x01), "inf-inf IOC");
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0A81], &[], &[(0, 0x7FC0_1234), (1, f(1.0)), (2, f(2.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FC0_1234, 0));
    // Overflow: max*2 + max -> +inf + OFC|IXC.
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0A81], &[], &[(0, f(f32::MAX)), (1, f(f32::MAX)), (2, f(2.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7F80_0000, 0x04 | 0x10));
    // Exact cancellation: acc == a*b -> +0, no flags.
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0AC1], &[], &[(0, f(6.0)), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0, 0), "vfms exact zero");
    // Zero addend: single-rounding product (vfms negates it).
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0A81], &[], &[(0, 0), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(6.0));
    let (cpu, _) = run_fpu_snippet(&[0xEEA0, 0x0AC1], &[], &[(0, 0), (1, f(2.0)), (2, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(-6.0), "vfms zero-acc negates");
}

#[test]
fn fpu_vcmpe() {
    let f = |x: f32| x.to_bits();
    // GAS (fpu12.s): vcmpe s0,s1=EEB4 0AE0; vcmpe s4,s5=EEB4 2AE2;
    // vcmpe s0,#0=EEB5 0AC0. E-form raises IOC on ANY NaN (quiet too).
    let (cpu, _) = run_fpu_snippet(&[0xEEB4, 0x0AE0], &[], &[(0, f(1.0)), (1, f(2.0))], 0, 1);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x8000_0000, 0), "ordered LT, no flag");
    let (cpu, _) = run_fpu_snippet(&[0xEEB4, 0x0AE0], &[], &[(0, 0x7FC0_0000), (1, f(1.0))], 0, 1);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x3000_0000, 0x01), "QNaN unordered + IOC");
    let (cpu, _) = run_fpu_snippet(&[0xEEB4, 0x2AE2], &[], &[(4, f(2.0)), (5, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0xF000_0000, 0x2000_0000, "high-reg GT");
    let (cpu, _) = run_fpu_snippet(&[0xEEB5, 0x0AC0], &[], &[(0, f(0.0))], 0, 1);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x6000_0000, 0), "E-#0 equal");
}

#[test]
fn fpu_high_regs_and_even_sm() {
    // The D=1 (odd-high dest) and M=0 (even source) space the first FPU
    // cut missed: opc used to include D, and the B-group op-nibble baked
    // in M=1. GAS vectors: fpu13.s + fpu14.s.
    let f = |x: f32| x.to_bits();
    // vadd s17,s18,s19=EE79 8A29 (the firmware's EE76-class bug).
    let (cpu, _) = run_fpu_snippet(&[0xEE79, 0x8A29], &[], &[(18, f(1.5)), (19, f(2.5))], 0, 1);
    assert_eq!(cpu.regs.s[17], f(4.0));
    // vsub s31,s30,s29=EE7F FA6E (D,N,M all set).
    let (cpu, _) = run_fpu_snippet(&[0xEE7F, 0xFA6E], &[], &[(30, f(5.0)), (29, f(1.5))], 0, 1);
    assert_eq!(cpu.regs.s[31], f(3.5));
    // vfma s21,s22,s23=EEEB AA2B.
    let (cpu, _) = run_fpu_snippet(&[0xEEEB, 0xAA2B], &[], &[(21, f(1.0)), (22, f(2.0)), (23, f(3.0))], 0, 1);
    assert_eq!(cpu.regs.s[21], f(7.0));
    // vsqrt s17,s18=EEF1 8AC9 (op1 collides with VMRS shape; op2lo decides).
    let (cpu, _) = run_fpu_snippet(&[0xEEF1, 0x8AC9], &[], &[(18, f(9.0))], 0, 1);
    assert_eq!(cpu.regs.s[17], f(3.0));
    // vcmp s17,s18=EEF4 8A49; vmov s17,s18=EEF0 8A49.
    let (cpu, _) = run_fpu_snippet(&[0xEEF4, 0x8A49], &[], &[(17, f(1.0)), (18, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0xF000_0000, 0x6000_0000);
    let (cpu, _) = run_fpu_snippet(&[0xEEF0, 0x8A49], &[], &[(18, 0xDEAD_BEEF)], 0, 1);
    assert_eq!(cpu.regs.s[17], 0xDEAD_BEEF);
    // vcvt.s32.f32 s17,s18=EEFD 8AC9 (old gate faulted M=1 here).
    let (cpu, _) = run_fpu_snippet(&[0xEEFD, 0x8AC9], &[], &[(18, f(2.5))], 0, 1);
    assert_eq!(cpu.regs.s[17], 2);
    // M=0 forms the old nibble match missed.
    let (cpu, _) = run_fpu_snippet(&[0xEEB0, 0x0A40], &[], &[(0, 0x1234_5678)], 0, 1);
    assert_eq!(cpu.regs.s[0], 0x1234_5678, "vmov M=0");
    let (cpu, _) = run_fpu_snippet(&[0xEEB1, 0x0A40], &[], &[(0, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(-1.0), "vneg M=0");
    let (cpu, _) = run_fpu_snippet(&[0xEEB0, 0x0AC0], &[], &[(0, f(-1.0))], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.0), "vabs M=0");
    let (cpu, _) = run_fpu_snippet(&[0xEEB4, 0x0A40], &[], &[(0, f(1.0))], 0, 1);
    assert_eq!(cpu.regs.fpscr & 0xF000_0000, 0x6000_0000, "vcmp M=0");
    let (cpu, _) = run_fpu_snippet(&[0xEEB2, 0x0A40], &[], &[(0, 0x3C00)], 0, 1);
    assert_eq!(cpu.regs.s[0], f(1.0), "vcvtb M=0");
    // Unsigned int->float (sign is op2[7], not op2[6]) + M=1 source.
    let (cpu, _) = run_fpu_snippet(&[0xEEB8, 0x2A62], &[], &[(5, 0xFFFF_FFFF)], 0, 1);
    assert_eq!((cpu.regs.s[4], cpu.regs.fpscr & 0x1F), (0x4F80_0000, 0x10), "u32 max -> 2^32");
    let (cpu, _) = run_fpu_snippet(&[0xEEB8, 0x2AE2], &[], &[(5, 42)], 0, 1);
    assert_eq!((cpu.regs.s[4], cpu.regs.fpscr & 0x1F), (f(42.0), 0), "s32 M=1 exact");
}

/// DP snippet runner (fpv5 sz=1 encodings, docs/encodings/fpdp.s):
/// like run_fpu_snippet but seeds D registers and sets `fp_dp`.
/// With dp=true the run must not fault; dp=false returns the faulted
/// state for the gate pins.
fn run_fpdp_snippet(code: &[u16], regs: &[(usize, u32)], sregs: &[(usize, u32)], dregs: &[(usize, u64)], fpscr: u32, n: u32, dp: bool) -> (Cpu, FlatMemory) {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write32(0xE000ED88, 0x00F0_0000);
    for (i, w) in code.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    for &(r, v) in regs {
        cpu.regs.r[r] = v;
    }
    for &(r, v) in sregs {
        cpu.regs.s[r] = v;
    }
    for &(r, v) in dregs {
        cpu.regs.d_write(r, v);
    }
    cpu.regs.fpscr = fpscr;
    cpu.fp_dp = dp;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, n);
    if dp {
        assert!(cpu.fault.is_none(), "fpdp fault: pc={:08x} op1={:04x} op2={:04x}",
            cpu.fault.map(|f| f.pc).unwrap_or(0), cpu.fault.map(|f| f.op1).unwrap_or(0),
            cpu.fault.map(|f| f.op2).unwrap_or(0));
    }
    (cpu, mem)
}

#[test]
fn fpdp_arith_basic() {
    let d = |x: f64| x.to_bits();
    // GAS (fpdp.s/vec): vadd.f64 d0,d1,d2=EE31 0B02; vsub=EE31 0B42;
    // vmul=EE21 0B02; vnmul=EE21 0B42; vdiv=EE81 0B02; vsqrt d0,d1=EEB1 0BC1.
    let (cpu, _) = run_fpdp_snippet(&[0xEE31, 0x0B02], &[], &[], &[(1, d(1.5)), (2, d(2.5))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(4.0), "vadd.f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEE31, 0x0B42], &[], &[], &[(1, d(2.5)), (2, d(5.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(-2.5), "vsub.f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEE21, 0x0B02], &[], &[], &[(1, d(2.0)), (2, d(1.5))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(3.0), "vmul.f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEE21, 0x0B42], &[], &[], &[(1, d(2.0)), (2, d(1.5))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(-3.0), "vnmul.f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEE81, 0x0B02], &[], &[], &[(1, d(7.0)), (2, d(2.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(3.5), "vdiv.f64 exact");
    let (cpu, _) = run_fpdp_snippet(&[0xEE81, 0x0B02], &[], &[], &[(1, d(1.0)), (2, d(3.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), 0x3FD5_5555_5555_5555, "vdiv 1/3 RNE");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB1, 0x0BC1], &[], &[], &[(1, d(2.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), 0x3FF6_A09E_667F_3BCD, "vsqrt(2) RNE");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB1, 0x0BC1], &[], &[], &[(1, d(4.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(2.0), "vsqrt(4)");
    // RNE ties at bit 52: 1.0 + 2^-53 (tie, even -> down);
    // (1+2^-52) + 2^-53 (tie, odd -> up to even).
    let (cpu, _) = run_fpdp_snippet(&[0xEE31, 0x0B02], &[], &[], &[(1, 0x3FF0_0000_0000_0000), (2, 0x3CA0_0000_0000_0000)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x3FF0_0000_0000_0000, 0x10), "add tie -> even down");
    let (cpu, _) = run_fpdp_snippet(&[0xEE31, 0x0B02], &[], &[], &[(1, 0x3FF0_0000_0000_0001), (2, 0x3CA0_0000_0000_0000)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x3FF0_0000_0000_0002, 0x10), "add tie -> even up");
    // Subnormal boundary: min-normal * 0.5 is exact subnormal (no flags);
    // 2^-1074 * 0.5 = 2^-1075 ties to zero (UFC|IXC).
    let (cpu, _) = run_fpdp_snippet(&[0xEE21, 0x0B02], &[], &[], &[(1, 0x0010_0000_0000_0000), (2, d(0.5))], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x0008_0000_0000_0000, 0), "2^-1023 exact subnormal");
    let (cpu, _) = run_fpdp_snippet(&[0xEE21, 0x0B02], &[], &[], &[(1, 1), (2, d(0.5))], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0, 0x08 | 0x10), "2^-1075 ties to zero");
    // Overflow: RNE/RP -> +inf (OFC|IXC); RM clamps to finite max.
    let (cpu, _) = run_fpdp_snippet(&[0xEE21, 0x0B02], &[], &[], &[(1, 0x7FEF_FFFF_FFFF_FFFF), (2, d(2.0))], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FF0_0000_0000_0000, 0x04 | 0x10), "mul overflow RNE");
    let (cpu, _) = run_fpdp_snippet(&[0xEE21, 0x0B02], &[], &[], &[(1, 0x7FEF_FFFF_FFFF_FFFF), (2, d(2.0))], 1 << 22, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FF0_0000_0000_0000, 0x04 | 0x10), "mul overflow RP");
    let (cpu, _) = run_fpdp_snippet(&[0xEE21, 0x0B02], &[], &[], &[(1, 0x7FEF_FFFF_FFFF_FFFF), (2, d(2.0))], 2 << 22, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FEF_FFFF_FFFF_FFFF, 0x04 | 0x10), "mul overflow RM finite max");
    // Specials: 1/0 -> +inf + DZC; 0/0 -> canonical QNaN + IOC.
    let (cpu, _) = run_fpdp_snippet(&[0xEE81, 0x0B02], &[], &[], &[(1, d(1.0)), (2, 0)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FF0_0000_0000_0000, 0x02), "div by zero");
    let (cpu, _) = run_fpdp_snippet(&[0xEE81, 0x0B02], &[], &[], &[(1, 0), (2, 0)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FF8_0000_0000_0000, 0x01), "0/0 IOC");
    // SNaN quieted + IOC (add path); sqrt(-1) IOC.
    let (cpu, _) = run_fpdp_snippet(&[0xEE31, 0x0B02], &[], &[], &[(1, 0x7FF0_0000_0000_0001), (2, d(1.0))], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FF8_0000_0000_0001, 0x01), "SNaN quieted");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB1, 0x0BC1], &[], &[], &[(1, d(-1.0))], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FF8_0000_0000_0000, 0x01), "sqrt(-1) IOC");
}

#[test]
fn fpdp_fma_money() {
    // GAS (vec): vfma.f64 d0,d1,d2=EEA1 0B02; vfms=EEA1 0B42;
    // vmla.f64 d0,d1,d2=EE01 0B02.
    // a=b=1+2^-52, acc=-(1+2^-51): exact product 1+2^-51+2^-104,
    // fused result exactly 2^-104 (exp 919). Unfused rounds the
    // product to 1+2^-51 first, then cancels to +0.
    let up1 = 0x3FF0_0000_0000_0001u64;
    let acc = 0xBFF0_0000_0000_0002u64;
    let (cpu, _) = run_fpdp_snippet(&[0xEEA1, 0x0B02], &[], &[], &[(0, acc), (1, up1), (2, up1)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x3970_0000_0000_0000, 0), "fused keeps 2^-104");
    let (cpu, _) = run_fpdp_snippet(&[0xEE01, 0x0B02], &[], &[], &[(0, acc), (1, up1), (2, up1)], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), 0, "unfused rounds first");
    let d = |x: f64| x.to_bits();
    let (cpu, _) = run_fpdp_snippet(&[0xEEA1, 0x0B02], &[], &[], &[(0, d(1.0)), (1, d(2.0)), (2, d(3.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(7.0), "vfma.f64 basic");
    let (cpu, _) = run_fpdp_snippet(&[0xEEA1, 0x0B42], &[], &[], &[(0, d(10.0)), (1, d(2.0)), (2, d(3.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(4.0), "vfms.f64");
    // 0*inf fused is invalid even with a finite addend.
    let (cpu, _) = run_fpdp_snippet(&[0xEEA1, 0x0B02], &[], &[], &[(0, d(1.0)), (1, 0), (2, 0x7FF0_0000_0000_0000)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0x7FF8_0000_0000_0000, 0x01), "fused 0*inf IOC");
}

#[test]
fn fpdp_vcvt() {
    let d = |x: f64| x.to_bits();
    // vcvt.s32.f64 s0,d1=EEBD 0BC1 (RNE ties-to-even: 2.5->2, 3.5->4).
    let (cpu, _) = run_fpdp_snippet(&[0xEEBD, 0x0BC1], &[], &[], &[(1, d(2.5))], 0, 1, true);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (2, 0x10), "2.5 -> 2 ties-even");
    let (cpu, _) = run_fpdp_snippet(&[0xEEBD, 0x0BC1], &[], &[], &[(1, d(3.5))], 0, 1, true);
    assert_eq!(cpu.regs.s[0], 4, "3.5 -> 4 ties-even");
    let (cpu, _) = run_fpdp_snippet(&[0xEEBD, 0x0BC1], &[], &[], &[(1, d(-2.5))], 0, 1, true);
    assert_eq!(cpu.regs.s[0], 0xFFFF_FFFE, "-2.5 -> -2");
    // Saturate + IOC past i32 range.
    let (cpu, _) = run_fpdp_snippet(&[0xEEBD, 0x0BC1], &[], &[], &[(1, d(1e20))], 0, 1, true);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7FFF_FFFF, 0x01), "s32 saturate");
    // vcvt.f64.s32 d0,s1=EEB8 0BE0; vcvt.f64.u32=EEB8 0B60.
    let (cpu, _) = run_fpdp_snippet(&[0xEEB8, 0x0BE0], &[], &[(1, 42)], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(42.0), "s32 -> f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB8, 0x0BE0], &[], &[(1, 0xFFFF_FFFF)], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(-1.0), "s32 -1 -> f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB8, 0x0B60], &[], &[(1, 0xFFFF_FFFF)], &[], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (4294967295f64.to_bits(), 0), "u32 max exact in f64");
    // vcvt.f64.f32 d0,s1=EEB7 0AE0: f32 subnormal 2^-127 widens exactly.
    let (cpu, _) = run_fpdp_snippet(&[0xEEB7, 0x0AE0], &[], &[(1, 0x0040_0000)], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), 0x3800_0000_0000_0000, "f32 2^-127 -> f64 exact");
    // vcvt.f32.f64 s0,d1=EEB7 0BC1: exact single rounding at f32 ties.
    let (cpu, _) = run_fpdp_snippet(&[0xEEB7, 0x0BC1], &[], &[], &[(1, 0x3FF0_0000_1000_0000)], 0, 1, true);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x3F80_0000, 0x10), "1+2^-24 ties to even 1.0f");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB7, 0x0BC1], &[], &[], &[(1, 0x3FF0_0000_3000_0000)], 0, 1, true);
    assert_eq!(cpu.regs.s[0], 0x3F80_0002, "1+3*2^-24 ties to 1+2^-22f");
    // Fixed: vcvt.f64.s32 d0,d0,#16=EEBA 0BC8 (low32 Q16.16 1.0);
    // vcvt.s32.f64 d0,d0,#16=EEBE 0BC8.
    let (cpu, _) = run_fpdp_snippet(&[0xEEBA, 0x0BC8], &[], &[], &[(0, 0x0001_0000)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (d(1.0), 0), "fixed Q16.16 -> f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEEBE, 0x0BC8], &[], &[], &[(0, d(1.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), 0x0001_0000, "f64 -> fixed Q16.16");
}

#[test]
fn fpdp_vcmp_vmov() {
    let d = |x: f64| x.to_bits();
    // vmov.f64 imm: d16,#1.0=EEF7 0B00; d31,#-0.5=EEFE FB00; d9,#6.75=EEB1 9B0B.
    let (cpu, _) = run_fpdp_snippet(&[0xEEF7, 0x0B00], &[], &[], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(16), 0x3FF0_0000_0000_0000, "vmov.f64 d16 #1.0");
    let (cpu, _) = run_fpdp_snippet(&[0xEEFE, 0xFB00], &[], &[], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(31), 0xBFE0_0000_0000_0000, "vmov.f64 d31 #-0.5");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB1, 0x9B0B], &[], &[], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(9), 0x401B_0000_0000_0000, "vmov.f64 d9 #6.75");
    // vmov/vabs/vneg reg forms: EEB0 0B41 / EEB0 0BC1 / EEB1 0B41.
    let (cpu, _) = run_fpdp_snippet(&[0xEEB0, 0x0B41], &[], &[], &[(1, 0xDEAD_BEEF_CAFE_BABE)], 0, 1, true);
    assert_eq!((cpu.regs.d_read(0), cpu.regs.fpscr & 0x1F), (0xDEAD_BEEF_CAFE_BABE, 0), "vmov.f64 reg copy");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB0, 0x0BC1], &[], &[], &[(1, d(-3.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(3.0), "vabs.f64");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB1, 0x0B41], &[], &[], &[(1, d(1.0))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(0), d(-1.0), "vneg.f64");
    // vcmp.f64 d0,d1=EEB4 0B41; vcmpe=EEB4 0BC1; vcmp #0=EEB5 0B40.
    let (cpu, _) = run_fpdp_snippet(&[0xEEB4, 0x0B41], &[], &[], &[(0, d(1.0)), (1, d(2.0))], 0, 1, true);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x8000_0000, 0), "vcmp LT");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB4, 0x0B41], &[], &[], &[(0, 0x7FF8_0000_0000_0000), (1, d(1.0))], 0, 1, true);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x3000_0000, 0), "QNaN unordered, quiet form no IOC");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB4, 0x0BC1], &[], &[], &[(0, 0x7FF8_0000_0000_0000), (1, d(1.0))], 0, 1, true);
    assert_eq!((cpu.regs.fpscr & 0xF000_0000, cpu.regs.fpscr & 0x1F), (0x3000_0000, 0x01), "QNaN E-form IOC");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB4, 0x0B41], &[], &[], &[(0, 0x7FF0_0000_0000_0001), (1, d(1.0))], 0, 1, true);
    assert_eq!((cpu.regs.fpscr & 0x1F), 0x01, "SNaN IOC even quiet form");
    let (cpu, _) = run_fpdp_snippet(&[0xEEB5, 0x0B40], &[], &[], &[(0, d(-0.0))], 0, 1, true);
    assert_eq!(cpu.regs.fpscr & 0xF000_0000, 0x6000_0000, "vcmp #0: -0 == 0");
    // High/low D file aliasing: D2 is S4/S5.
    let (cpu, _) = run_fpdp_snippet(&[0xEEB0, 0x0B41], &[], &[], &[(1, 0xAAAA_BBBB_CCCC_DDDD)], 0, 1, true);
    assert_eq!((cpu.regs.s[0], cpu.regs.s[1]), (0xCCCC_DDDD, 0xAAAA_BBBB), "D0 aliases S0/S1");
}

#[test]
fn fpdp_memory_and_gate() {
    // vstmia r0,{d16-d31}=ECC0 0B20 store; vldmia=ECD0 0B20 load.
    let pat = |i: usize| -> u64 { 0x1000_0000_0000_0000 | ((0x2000 + i) as u64) << 32 | (0x3000 + i) as u64 };
    let dregs: Vec<(usize, u64)> = (16..32).map(|i| (i, pat(i))).collect();
    let (cpu, mem) = run_fpdp_snippet(&[0xECC0, 0x0B20], &[(0, 0x2000_3000)], &[], &dregs, 0, 1, true);
    assert!(cpu.fault.is_none());
    for i in 16..32usize {
        assert_eq!(mem.read32(0x20003000 + 8 * (i - 16) as u32), pat(i) as u32, "vstm d{i} lo");
        assert_eq!(mem.read32(0x20003000 + 8 * (i - 16) as u32 + 4), (pat(i) >> 32) as u32, "vstm d{i} hi");
    }
    // Load back into a fresh zeroed file (manual boot so memory seeds).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write32(0xE000ED88, 0x00F0_0000);
    for i in 16..32usize {
        mem.write32(0x20003000 + 8 * (i - 16) as u32, pat(i) as u32);
        mem.write32(0x20003000 + 8 * (i - 16) as u32 + 4, (pat(i) >> 32) as u32);
    }
    mem.write16(0x20002000, 0xECD0);
    mem.write16(0x20002002, 0x0B20);
    cpu.regs.r[0] = 0x20003000;
    cpu.fp_dp = true;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_none(), "vldm d16-d31 faulted");
    for i in 16..32usize {
        assert_eq!(cpu.regs.d_read(i), pat(i), "vldm roundtrip d{i}");
    }
    drop(_g); // run_fpdp_snippet locks BOOT_LOCK itself (non-reentrant)
    // Flag off: DP encodings fault loudly (3-reg and D-list forms).
    let (cpu, _) = run_fpdp_snippet(&[0xEE31, 0x0B02], &[], &[], &[(1, 0x3FF0_0000_0000_0000), (2, 0x3FF0_0000_0000_0000)], 0, 1, false);
    assert!(cpu.fault.is_some(), "vadd.f64 with fp_dp off must fault");
    let (cpu, _) = run_fpdp_snippet(&[0xECD0, 0x0B20], &[(0, 0x20003000)], &[], &[], 0, 1, false);
    assert!(cpu.fault.is_some(), "vldm d16-d31 with fp_dp off must fault");
    // SP still works with the flag off (existing helper path, control).
    let (cpu, _) = run_fpu_snippet(&[0xEE32, 0x2A83], &[], &[(5, 0x4020_0000), (6, 0x3FC0_0000)], 0, 1);
    assert_eq!(cpu.regs.s[4], 0x4080_0000, "SP vadd unaffected (2.5+1.5=4.0)");
}

#[test]
fn fpdp_high_regs_and_core() {
    // GAS (fpdp.s): vadd.f64 d16,d17,d31=EE71 0BAF.
    let d = |x: f64| x.to_bits();
    let (cpu, _) = run_fpdp_snippet(&[0xEE71, 0x0BAF], &[], &[], &[(17, d(1.5)), (31, d(2.5))], 0, 1, true);
    assert_eq!(cpu.regs.d_read(16), d(4.0), "vadd.f64 d16,d17,d31");
    assert_eq!(cpu.regs.d_read(17), d(1.5), "source untouched");
    // vmov r0,r1,d16=EC51 0B30 (low->Rt, high->Rt2).
    let (cpu, _) = run_fpdp_snippet(&[0xEC51, 0x0B30], &[], &[], &[(16, 0x1122_3344_5566_7788)], 0, 1, true);
    assert_eq!((cpu.regs.r[0], cpu.regs.r[1]), (0x5566_7788, 0x1122_3344), "vmov core<-d16");
    // vmov d17,r2,r3=EC43 2B31.
    let (cpu, _) = run_fpdp_snippet(&[0xEC43, 0x2B31], &[(2, 0xA5A5_A5A5), (3, 0x5A5A_5A5A)], &[], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(17), 0x5A5A_5A5A_A5A5_A5A5, "vmov d17<-core");
    // vldr.f64 d16,[r0]=EDD0 0B00 round-trips through memory.
    let (cpu, mem) = run_fpdp_snippet(&[0xEDD0, 0x0B00], &[(0, 0x2000_3100)], &[], &[], 0, 1, true);
    assert_eq!(cpu.regs.d_read(16), 0, "vldr.f64 zero slot");
    assert_eq!(cpu.regs.fpscr & 0x1F, 0);
    let _ = mem;
}

#[test]
fn fpu_lazy_reserve_and_return() {
    // CONTROL.FPCA=1 + FPCCR.ASPEN (reset) => PendSV reserves the 26-word
    // extended frame: FPSCR stacked at +96, S0-S15 untouched (lazy),
    // LSPACT=1, FPCAR=sp+32, LR=0xFFFFFFE9. Return restores FPSCR + SP.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    cpu.regs.s[0] = 0xAAAAAAAA;
    cpu.regs.s[15] = 0xBBBB_BBBB;
    cpu.regs.fpscr = 0x1234_5678;
    cpu.regs.control |= 4; // FPCA: thread uses the FPU
    let sp0 = cpu.regs.r[13];
    cpu.take_exception(sys, &mut mem, -2); // PendSV
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFE9, "LR carries FType=0");
    let sp = cpu.regs.r[13];
    assert_eq!(sp, sp0.wrapping_sub(104), "26-word frame");
    assert_eq!(mem.read32(sp.wrapping_add(96)), 0x1234_5678, "FPSCR stacked");
    assert_eq!(mem.read32(sp.wrapping_add(32)), 0, "S0 lazy (untouched)");
    assert_ne!(sys.p.read(sys, 0xE000EF34, 4) & 1, 0, "LSPACT set");
    assert_eq!(sys.p.read(sys, 0xE000EF38, 4), sp.wrapping_add(32), "FPCAR at S0 slot");
    // Handler clobbers FPSCR; return must restore it (lazy: no S traffic).
    cpu.regs.fpscr = 0;
    cpu.regs.s[0] = 0;
    assert!(cpu.exception_return(sys, &mut mem, 0xFFFF_FFE9, 0x2000_2000));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.fpscr, 0x1234_5678, "FPSCR restored");
    assert_eq!(cpu.regs.s[0], 0, "S0 not restored (was never stacked)");
    assert_eq!(cpu.regs.r[13], sp0, "SP restored");
    assert_eq!(sys.p.read(sys, 0xE000EF34, 4) & 1, 0, "LSPACT clear after pop");
}

#[test]
fn fpu_lazy_first_use_stacks() {
    // First handler FPU use stacks the LIVE S regs into FPCAR, clears
    // LSPACT; return then restores the thread's values (over handler mods).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    cpu.regs.s[0] = 0xAAAAAAAA;
    cpu.regs.s[15] = 0xBBBB_BBBB;
    cpu.regs.control |= 4;
    cpu.take_exception(sys, &mut mem, -2);
    let fpcar = sys.p.read(sys, 0xE000EF38, 4);
    // Run a real FPU insn in handler mode: vmov.f32 s0,#1.0.
    mem.write16(0x20002000, 0xEEB7);
    mem.write16(0x20002002, 0x0A00);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.s[0], 0x3F80_0000, "insn executed");
    assert_eq!(mem.read32(fpcar), 0xAAAAAAAA, "live S0 stacked first");
    assert_eq!(mem.read32(fpcar.wrapping_add(60)), 0xBBBB_BBBB, "live S15 stacked");
    assert_eq!(sys.p.read(sys, 0xE000EF34, 4) & 1, 0, "LSPACT cleared by use");
    // Return with LSPACT=0: full unstack overwrites the handler's s0=1.0
    // with the thread's seeded value.
    assert!(cpu.exception_return(sys, &mut mem, 0xFFFF_FFE9, 0x2000_2000));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.s[0], 0xAAAAAAAA, "thread S0 restored");
    assert_eq!(cpu.regs.s[15], 0xBBBB_BBBB, "thread S15 restored");
}

#[test]
fn fpu_eager_stacks_at_entry() {
    // LSPEN=0: S0-S15 + FPSCR land in the frame at entry; LSPACT stays 0.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    mem.write32(0xE000EF34, 0x8000_0000); // ASPEN only (no LSPEN)
    cpu.regs.s[3] = 0xCCCC_CCCC;
    cpu.regs.fpscr = 0x1122_3344;
    cpu.regs.control |= 4;
    cpu.take_exception(sys, &mut mem, -2);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFE9, "FType=0 even eager");
    let sp = cpu.regs.r[13];
    assert_eq!(mem.read32(sp.wrapping_add(32 + 12)), 0xCCCC_CCCC, "S3 stacked at entry");
    assert_eq!(mem.read32(sp.wrapping_add(96)), 0x1122_3344, "FPSCR stacked at entry");
    assert_eq!(sys.p.read(sys, 0xE000EF34, 4) & 1, 0, "no LSPACT when eager");
    cpu.regs.s[3] = 0;
    assert!(cpu.exception_return(sys, &mut mem, 0xFFFF_FFE9, 0x2000_2000));
    assert_eq!(cpu.regs.s[3], 0xCCCC_CCCC, "eager frame restores");
}

#[test]
fn fpu_no_fpca_unchanged() {
    // No FPU use: classic 8-word frame, classic LR, model FP regs untouched.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    let sp0 = cpu.regs.r[13];
    cpu.take_exception(sys, &mut mem, -2);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFF9, "classic EXC_RETURN");
    assert_eq!(cpu.regs.r[13], sp0.wrapping_sub(32), "8-word frame");
    assert_eq!(sys.p.read(sys, 0xE000EF34, 4) & 1, 0, "no LSPACT");
    assert_eq!(sys.p.read(sys, 0xE000EF38, 4), 0, "no FPCAR");
    assert!(cpu.exception_return(sys, &mut mem, 0xFFFF_FFF9, 0x2000_2000));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[13], sp0);
}

#[test]
fn fpu_nested_frames() {
    // Outer PendSV reserve, inner SysTick reserve, inner use+return, outer
    // use+return — every S modification goes through a real FPU snippet
    // (the only way guest code CAN touch S-regs, so the hook always fires).
    // Thread 0x11111111 -> outer use stacks it, sets 1.0 -> inner use
    // stacks 1.0, sets -0.5 -> returns unwind exactly.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    // Thread uses the FPU: vmov s0,r0 (EE00 0A10) with r0=0x11111111.
    cpu.regs.r[0] = 0x1111_1111;
    mem.write16(0x20002000, 0xEE00);
    mem.write16(0x20002002, 0x0A10);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.s[0], 0x1111_1111);
    assert_ne!(cpu.regs.control & 4, 0, "FPCA set by use");
    cpu.take_exception(sys, &mut mem, -2); // outer PendSV
    let outer_fpcar = sys.p.read(sys, 0xE000EF38, 4);
    let outer_lr = cpu.regs.r[14];
    assert_eq!(outer_lr, 0xFFFF_FFE9);
    // Outer handler: vmov.f32 s0,#1.0 stacks 0x11111111, sets 1.0.
    mem.write16(0x20002000, 0xEEB7);
    mem.write16(0x20002002, 0x0A00);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.s[0], 0x3F80_0000);
    assert_eq!(mem.read32(outer_fpcar), 0x1111_1111, "thread value stacked");
    cpu.take_exception(sys, &mut mem, -1); // inner SysTick
    let inner_fpcar = sys.p.read(sys, 0xE000EF38, 4);
    assert_ne!(inner_fpcar, outer_fpcar, "inner frame is distinct");
    let inner_lr = cpu.regs.r[14];
    // Inner handler: vmov.f32 s0,#-0.5 (EEBE 0A00, GAS fpu15.s)
    // stacks live 1.0, sets -0.5.
    mem.write16(0x20002000, 0xEEBE);
    mem.write16(0x20002002, 0x0A00);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.s[0], 0xBF00_0000);
    assert_eq!(mem.read32(inner_fpcar), 0x3F80_0000, "outer-live stacked");
    assert!(cpu.exception_return(sys, &mut mem, inner_lr, 0x2000_2000));
    assert_eq!(cpu.regs.s[0], 0x3F80_0000, "outer-live restored");
    assert_eq!(sys.p.read(sys, 0xE000EF38, 4), outer_fpcar, "outer FPCAR restored");
    assert_eq!(sys.p.read(sys, 0xE000EF34, 4) & 1, 0, "outer LSPACT consumed");
    assert!(cpu.exception_return(sys, &mut mem, outer_lr, 0x2000_2000));
    assert_eq!(cpu.regs.s[0], 0x1111_1111, "thread value restored");
    assert_eq!(sys.p.read(sys, 0xE000EF34, 4) & 1, 0, "LSPACT clear at end");
}

#[test]
fn fpu_rmode_arith() {
    // Directed rounding via VMSR RMode (vmsr=EEE1 0A10): 1.0 + 2^-24 is
    // exact-tie-ish — RNE gives 1.0 (even), +inf gives nextUp, -inf/zero
    // give 1.0, all with IXC (except the exact RNE case... 1.0 is inexact
    // too: the true sum is not representable, so IXC fires everywhere).
    let f = |x: f32| x.to_bits();
    let tiny = 0x3380_0000u32; // 2^-24
    // RNE baseline.
    let (cpu, _) = run_fpu_snippet(&[0xEE30, 0x0A81], &[], &[(1, f(1.0)), (2, tiny)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (f(1.0), 0x10));
    // Toward +inf: nextUp(1.0) = 1+2^-23.
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEE30, 0x0A81], &[(0, 1 << 22)], &[(1, f(1.0)), (2, tiny)], 0, 2);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x3F80_0001, 0x10));
    // Toward -inf and toward zero: 1.0.
    for rmode in [2u32, 3u32] {
        let (cpu, _) = run_fpu_snippet(
            &[0xEEE1, 0x0A10, 0xEE30, 0x0A81], &[(0, rmode << 22)], &[(1, f(1.0)), (2, tiny)], 0, 2);
        assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (f(1.0), 0x10), "rmode {rmode}");
    }
    // Mul directed: (1+2^-22)^2... use (1+2^-23)*(1+2^-23): RNE rounds the
    // 2^-46 square term away -> 1+2^-22; -inf keeps it too (above); the
    // discriminating mode is toward-zero/+inf only when below... instead
    // pin exactness: 1.5*1.5 = 2.25 exact in all modes, no IXC.
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEE20, 0x0A81], &[(0, 1 << 22)], &[(1, f(1.5)), (2, f(1.5))], 0, 2);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (f(2.25), 0));
    // Div/sqrt directed, expectations computed from host f64 (correctly
    // rounded) + next_up/down — execution-grounded, not hand-derived.
    let t = 1f64 / 3f64;
    let rne = t as f32;
    let up = if (rne as f64) < t { rne.next_up() } else { rne };
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEE80, 0x0A81], &[(0, 1 << 22)], &[(1, f(1.0)), (2, f(3.0))], 0, 2);
    assert_eq!(cpu.regs.s[0], up.to_bits(), "div toward +inf");
    assert_ne!(cpu.regs.fpscr & 0x10, 0, "div inexact IXC");
    let t = 2f64.sqrt();
    let rne = t as f32;
    let up = if (rne as f64) < t { rne.next_up() } else { rne };
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEEB1, 0x0AE0], &[(0, 1 << 22)], &[(1, f(2.0))], 0, 2);
    assert_eq!(cpu.regs.s[0], up.to_bits(), "sqrt toward +inf");
}

#[test]
fn fpu_irq_firmware() {
    // Full firmware run: fpu_irq_test.bin with real SysTick delivery.
    // The loop pumps model ticks (what the JS driver's post-step tick does);
    // without it INSTRUCTION_COUNT never advances for the model and no IRQ
    // fires (a run that finishes with count 0 is vacuous — asserted below).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/fpu_irq_test/fpu_irq_test.bin"));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    let mut uart = String::new();
    for _ in 0..600 {
        cpu.run(sys, &mut mem, 100_000);
        sys.tick();
        uart.push_str(&crate::system::get_uart_output().lock().unwrap().clone());
        crate::system::get_uart_output().lock().unwrap().clear();
        if uart.contains("FPU IRQ done") {
            break;
        }
        if cpu.fault.is_some() {
            break;
        }
    }
    assert!(uart.contains("FPU IRQ done"), "firmware did not finish");
    for m in ["CPACR ok", "S0 11111111 ok", "S3 44444444 ok", "FPSCR 00000000 ok", "FPU IRQ all PASS"] {
        assert!(uart.contains(m), "missing marker {m}");
    }
    assert!(!uart.contains("FAIL"), "firmware reported FAIL");
    no_fault(&cpu, &mem);
    let n: u32 = uart.split("IRQ count ").nth(1).unwrap_or("0").split(|c: char| !c.is_numeric()).next().unwrap_or("0").parse().unwrap_or(0);
    eprintln!("IRQ count: {n}");
    assert!(n >= 10, "SysTick never fired - vacuous run");
}

#[test]
fn fpu_directed_div_sqrt_exact() {
    // Directed div/sqrt go through exact integer cores (long division +
    // digit-recurrence sqrt) — no f64 anywhere. Hand-derived vectors where
    // the directed answer provably differs from RNE.
    let f = |x: f32| x.to_bits();
    // 1/3: RNE = 0x3EAAAAAB (above truth); toward -inf steps down one ulp.
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEE80, 0x0A81], &[(0, 2 << 22)], &[(1, f(1.0)), (2, f(3.0))], 0, 2);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x3EAA_AAAA, 0x10));
    // 2/3: RNE = 0x3F2AAAAB (above truth); -inf and toward-zero agree here.
    for (rm, want) in [(1u32, 0x3F2A_AAAB), (2, 0x3F2A_AAAA), (3, 0x3F2A_AAAA)] {
        let (cpu, _) = run_fpu_snippet(
            &[0xEEE1, 0x0A10, 0xEE80, 0x0A81], &[(0, rm << 22)], &[(1, f(2.0)), (2, f(3.0))], 0, 2);
        assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (want, 0x10), "2/3 rmode {rm}");
    }
    // Overflow quotient: max/0.5 overflows; -inf clamps to max finite.
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEE80, 0x0A81], &[(0, 1 << 22)], &[(1, f(f32::MAX)), (2, f(0.5))], 0, 2);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7F80_0000, 0x04 | 0x10));
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEE80, 0x0A81], &[(0, 2 << 22)], &[(1, f(f32::MAX)), (2, f(0.5))], 0, 2);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x7F7F_FFFF, 0x04 | 0x10));
    // Subnormal quotient ties: (2^-126 + 2^-149)/2 = 2^-127 + half-ulp:
    // RNE-even -> 0x00400000, +inf -> 0x00400001, -inf/zero -> 0x00400000.
    for (rm, want) in [(0u32, 0x0040_0000), (1, 0x0040_0001), (2, 0x0040_0000), (3, 0x0040_0000)] {
        let (cpu, _) = run_fpu_snippet(
            &[0xEEE1, 0x0A10, 0xEE80, 0x0A81], &[(0, rm << 22)], &[(1, 0x0080_0001), (2, f(2.0))], 0, 2);
        assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (want, 0x08 | 0x10), "tiny div rmode {rm}");
    }
    // sqrt(2): RNE = 0x3FB504F3 (below truth); +inf steps up one ulp.
    let (cpu, _) = run_fpu_snippet(
        &[0xEEE1, 0x0A10, 0xEEB1, 0x0AE0], &[(0, 1 << 22)], &[(1, f(2.0))], 0, 2);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x3FB5_04F4, 0x10));
    // Perfect squares are exact in every mode (no IXC).
    for rm in [0u32, 1, 2, 3] {
        let (cpu, _) = run_fpu_snippet(
            &[0xEEE1, 0x0A10, 0xEEB1, 0x0AE0], &[(0, rm << 22)], &[(1, f(6.25))], 0, 2);
        assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (f(2.5), 0), "sqrt exact rmode {rm}");
    }
    // sqrt(+-0) = +-0, exact, no flags (must not reach the integer core).
    let (cpu, _) = run_fpu_snippet(&[0xEEB1, 0x0AE0], &[], &[(1, 0x8000_0000)], 0, 1);
    assert_eq!((cpu.regs.s[0], cpu.regs.fpscr & 0x1F), (0x8000_0000, 0));
}

#[test]
fn fpu_vmrs_id_regs() {
    // GAS (fpu16.s): vmrs r0,mvfr0=EEF7 0A10; vmrs r4,mvfr1=EEF6 4A10.
    // Same M4F constants as the MMIO block (peripherals/fpu.rs).
    let (cpu, _) = run_fpu_snippet(&[0xEEF7, 0x0A10], &[], &[], 0, 1);
    assert_eq!(cpu.regs.r[0], 0x1011_0021, "MVFR0");
    let (cpu, _) = run_fpu_snippet(&[0xEEF6, 0x4A10], &[], &[], 0, 1);
    assert_eq!(cpu.regs.r[4], 0x1100_0011, "MVFR1");
    // MVFR with Rt=13/15 faults (no APSR form for ID regs).
    for code in [[0xEEF7, 0xFA10u16], [0xEEF6, 0xDA10u16]] {
        let _g = lock_boot();
        let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
        mem.write32(0xE000ED88, 0x00F0_0000);
        for (i, w) in code.iter().enumerate() {
            mem.write16(0x20002000 + (i as u32) * 2, *w);
        }
        cpu.regs.r[15] = 0x20002001;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 1);
        assert!(cpu.fault.is_some(), "must fault: {:04x} {:04x}", code[0], code[1]);
    }
}

#[test]
fn fpu_mvfr2_and_fpexc() {
    // MVFR2 (EEF5, probed via neon-fp-armv8 — GAS rejects the mnemonic on
    // fpv4-sp, but the encoding is architectural).
    let (cpu, _) = run_fpu_snippet(&[0xEEF5, 0x5A10], &[], &[], 0, 1);
    assert_eq!(cpu.regs.r[5], 0x0000_0040, "MVFR2");
    // FPEXC read: EX=0 (no lazy frame), EN=1 (CPACR full, reset-set shadow).
    let (cpu, _) = run_fpu_snippet(&[0xEEF8, 0x0A10], &[], &[], 0, 1);
    assert_eq!(cpu.regs.r[0], 0x4000_0000, "EX=0 EN=1");
    // With CPACR cleared the gate still faults first (FPEXC read needs the
    // FPU enabled, like every cp10/11 insn). Single lock for the whole
    // manual section (shadowed `let _g` does NOT drop the guard early —
    // re-locking deadlocks).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write16(0x20002000, 0xEEF8);
    mem.write16(0x20002002, 0x0A10);
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_some(), "FPEXC without CPACR must fault");
    // Clearing EN via VMSR bricks FPU access (silicon behavior): the next
    // VFP insn faults, including a re-enabling VMSR. (Same lock scope —
    // the boot() below installs a fresh system, no re-lock needed.)
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    // vmsr fpexc, r0 (EEE8 0A10) with r0 bit30 clear.
    mem.write16(0x20002000, 0xEEE8);
    mem.write16(0x20002002, 0x0A10);
    cpu.regs.r[0] = 0;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_none(), "VMSR FPEXC itself runs (EN was set)");
    // Now every VFP insn faults, and the EX/EN read shows EN=0.
    mem.write16(0x20002000, 0xEEB7);
    mem.write16(0x20002002, 0x0A00);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    assert!(cpu.fault.is_some(), "FPU use with EN=0 must fault");
}

#[test]
fn fpu_fpexc_ex_tracks_lazy() {
    // EX (bit 31) is live LSPACT: set while a lazy frame is outstanding,
    // clear otherwise. NOTE the subtlety this pins: reading FPEXC via
    // VMRS is itself an FPU use, so it completes the pending stacking
    // FIRST (like silicon) and then observes EX=0. To see EX=1, read the
    // model FPCCR directly (no FPU insn involved).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    cpu.regs.s[0] = 0xAAAAAAAA;
    cpu.regs.control |= 4;
    cpu.take_exception(sys, &mut mem, -2);
    assert_ne!(mem.read32(0xE000EF34) & 1, 0, "EX outstanding (MMIO view)");
    // VMRS FPEXC in handler mode: stacks first, so EX reads clear — but
    // the seeded S0 must have landed in the frame, and EN reads set.
    mem.write16(0x20002000, 0xEEF8);
    mem.write16(0x20002002, 0x0A10);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0x4000_0000, "EX consumed by the read, EN set");
    let fpcar = mem.read32(0xE000EF38);
    assert_eq!(mem.read32(fpcar), 0xAAAAAAAA, "read stacked thread S0 first");
    assert_eq!(mem.read32(0xE000EF34) & 1, 0, "LSPACT consumed");
}

#[test]
fn dsp_nonzero_regs() {
    // Every FB/FA family with nonzero Rd/Ra (GAS regmatrix.s): the old
    // o2-mask gates faulted all of these (only Rd=0 probes existed).
    // smmla r4,r1,r2,r3=FB51 3402: (2^30)^2>>32 + 1.
    let (cpu, _) = run_snippet(&[0xFB51, 0x3402], &[(1, 0x4000_0000), (2, 0x4000_0000), (3, 1)]);
    assert_eq!(cpu.regs.r[4], 0x1000_0001);
    // smmls r5,r1,r2,r3=FB61 3502: 1 - 2^28 (wrapping).
    let (cpu, _) = run_snippet(&[0xFB61, 0x3502], &[(1, 0x4000_0000), (2, 0x4000_0000), (3, 1)]);
    assert_eq!(cpu.regs.r[5], 0xF000_0001);
    // smmul r6,r1,r2=FB51 F602 (no accumulate).
    let (cpu, _) = run_snippet(&[0xFB51, 0xF602], &[(1, 0x4000_0000), (2, 0x4000_0000)]);
    assert_eq!(cpu.regs.r[6], 0x1000_0000);
    // usada8 r7,r1,r2,r3=FB71 3702: 4x|1-2| + 16 = 20.
    let (cpu, _) = run_snippet(&[0xFB71, 0x3702], &[(1, 0x0101_0101), (2, 0x0202_0202), (3, 16)]);
    assert_eq!(cpu.regs.r[7], 20);
    // usad8 r8,r1,r2=FB71 F802 (no accumulate).
    let (cpu, _) = run_snippet(&[0xFB71, 0xF802], &[(1, 0x0101_0101), (2, 0x0202_0202)]);
    assert_eq!(cpu.regs.r[8], 4);
    // smlad r9,r1,r2,r3=FB21 3902: 1*3 + 2*4 + 16 = 27.
    let (cpu, _) = run_snippet(&[0xFB21, 0x3902], &[(1, 0x0001_0002), (2, 0x0003_0004), (3, 16)]);
    assert_eq!(cpu.regs.r[9], 27);
    // smulwb/smulwt r10,r1,r2 (B/T half select via o2[4]).
    let (cpu, _) = run_snippet(&[0xFB31, 0xFA02], &[(1, 0x0004_0000), (2, 0x0003_FFFF)]);
    assert_eq!(cpu.regs.r[10], 0xFFFF_FFFC, "262144 x -1 >> 16");
    let (cpu, _) = run_snippet(&[0xFB31, 0xFA12], &[(1, 0x0004_0000), (2, 0x0003_0000)]);
    assert_eq!(cpu.regs.r[10], 12, "262144 x 3 >> 16");
    // smlawb/smlawt r11,r1,r2,r3 (accumulate).
    let (cpu, _) = run_snippet(&[0xFB31, 0x3B02], &[(1, 0x0004_0000), (2, 0x0003_FFFF), (3, 0x100)]);
    assert_eq!(cpu.regs.r[11], 0xFC);
    let (cpu, _) = run_snippet(&[0xFB31, 0x3B12], &[(1, 0x0004_0000), (2, 0x0003_0000), (3, 0x100)]);
    assert_eq!(cpu.regs.r[11], 0x10C);
    // smlal r8,r9,r1,r2=FBC1 8902 (lo/hi accumulators, high regs).
    let (cpu, _) = run_snippet(&[0xFBC1, 0x8902], &[(8, 1), (9, 2), (1, 3), (2, 5)]);
    assert_eq!((cpu.regs.r[8], cpu.regs.r[9]), (0x10, 2));
    // FA parallel with nonzero Rd: qadd8 + shadd16.
    let (cpu, _) = run_snippet(&[0xFA85, 0xF416], &[(5, 0x7F7F_7F7F), (6, 0x0101_0101)]);
    assert_eq!(cpu.regs.r[4], 0x7F7F_7F7F, "saturate, not wrap");
    assert_ne!(cpu.regs.xpsr & 0x08000000, 0, "Q set");
    let (cpu, _) = run_snippet(&[0xFA98, 0xF729], &[(8, 0x0004_0004), (9, 0x0002_0002)]);
    assert_eq!(cpu.regs.r[7], 0x0003_0003, "halving add");
}

/// Synthetic interrupt-test image: vector table + main spin + two handlers.
/// IRQ0 -> A @0x110 (cntA++), IRQ1 -> B @0x120 (order=cntA snapshot, cntB++).
/// NMI/SVC/SysTick -> A, HardFault -> B; everything else -> A. Counters at
/// 0x20001000 (A) / 0x20001004 (B), order slot at 0x20001008. With
/// `spinning`, both handlers are branch-to-self loops (for nesting tests,
/// where a returning handler would close the preemption window).
fn irq_test_image(spinning: bool) -> Vec<u8> {
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // SP
    w32(&mut img, 0x04, 0x08000101); // reset -> main
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, if v == 3 { 0x08000121 } else { 0x08000111 });
    }
    w32(&mut img, 0x40, 0x08000111); // IRQ0 -> A
    w32(&mut img, 0x44, 0x08000121); // IRQ1 -> B
    w16(&mut img, 0x100, 0xE7FE); // main: b .
    if spinning {
        w16(&mut img, 0x110, 0xE7FE);
        w16(&mut img, 0x120, 0xE7FE);
    } else {
        // A: ldr r0,[pc,#8](0x11C); ldr r1,[r0]; adds r1,#1; str r1,[r0]; bx lr
        for (o, v) in [(0x110, 0x4802u16), (0x112, 0x6801), (0x114, 0x3101), (0x116, 0x6001), (0x118, 0x4770), (0x11A, 0xBF00)] {
            w16(&mut img, o, v);
        }
        w32(&mut img, 0x11C, 0x20001000);
        // B: order=cntA; cntB++
        for (o, v) in [(0x120, 0x4804u16), (0x122, 0x6801), (0x124, 0x4A04), (0x126, 0x6011), (0x128, 0x4804), (0x12A, 0x6801), (0x12C, 0x3101), (0x12E, 0x6001), (0x130, 0x4770), (0x132, 0xBF00)] {
            w16(&mut img, o, v);
        }
        w32(&mut img, 0x134, 0x20001000);
        w32(&mut img, 0x138, 0x20001008);
        w32(&mut img, 0x13C, 0x20001004);
    }
    img
}

#[test]
fn irq_priority_order() {
    // B (prio 0x40) must run before A (prio 0xC0) when both pend: the old
    // vector-order selection ran A first (order slot would read 1).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x3); // ISER0: IRQ0+IRQ1
    mem.write32(0xE000E400, 0x000040C0); // IPR0: A=0xC0 (low), B=0x40 (high)
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    cpu.run(sys, &mut mem, 300);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001008), 0, "B must run before A (order slot)");
    assert_eq!(mem.read32(0x20001000), 1, "A ran");
    assert_eq!(mem.read32(0x20001004), 1, "B ran");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
}

#[test]
fn pending_ready_matches_delivery_gates() {
    // The TB driver's delivery predicate must mirror the run loop exactly.
    // Raw NVIC pending is not enough: a pending-but-disabled or masked IRQ
    // would make a naive driver fall back to one interpreted instruction
    // per translated submission (livelock by a thousand cuts).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    assert!(!cpu.pending_ready(sys), "nothing pending");
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    assert!(!cpu.pending_ready(sys), "pending but not enabled");
    mem.write32(0xE000E100, 0x1); // ISER0: IRQ0
    assert!(cpu.pending_ready(sys), "enabled + unmasked");
    cpu.regs.primask = 1;
    assert!(!cpu.pending_ready(sys), "PRIMASK masks delivery");
    cpu.regs.primask = 0;
    assert!(cpu.pending_ready(sys), "unmasked again");
    // Consuming by taking it clears the predicate (tail of the gate).
    let n = cpu.run(sys, &mut mem, 64);
    assert!(n > 0);
    no_fault(&cpu, &mem);
    assert!(!cpu.pending_ready(sys), "taken means no longer ready");
}

#[test]
fn basepri_masks_and_unmasks() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x2); // ISER0: IRQ1 only
    mem.write32(0xE000E400, 0x00004000); // IPR0: B=0x40
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    cpu.regs.basepri = 0x40; // masks prio >= 0x40, i.e. B
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "masked IRQ must not activate");
    assert_eq!(mem.read32(0x20001004), 0, "B handler must not run");
    assert!(sys.p.nvic.borrow().irq_pending(1), "masked IRQ stays pending");
    cpu.regs.basepri = 0; // unmask
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001004), 1, "B runs after unmask");
    assert!(!sys.p.nvic.borrow().irq_pending(1), "pending cleared by take");
}

#[test]
fn faultmask_blocks_all_but_nmi() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x2);
    mem.write32(0xE000E400, 0x00004000);
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    sys.p.nvic.borrow_mut().set_intr_pending(-14); // NMI
    cpu.regs.faultmask = true;
    cpu.run(sys, &mut mem, 200);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001000), 1, "NMI (vector->A) runs through FAULTMASK");
    assert_eq!(mem.read32(0x20001004), 0, "B stays masked");
    assert!(sys.p.nvic.borrow().irq_pending(1), "B still pending");
    cpu.regs.faultmask = false;
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001004), 1, "B runs after clear");
}

#[test]
fn nesting_preempts_upward() {
    // Spinning A (prio 0xC0) is preempted by B (prio 0x00): ipsr moves 16->17.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x3);
    mem.write32(0xE000E400, 0x000000C0); // A=0xC0, B=0x00
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 16, "in A handler");
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 17, "B preempted A");
}

#[test]
fn nesting_blocks_downward() {
    // Spinning B (prio 0x00) is NOT preempted by A (prio 0xC0).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x3);
    mem.write32(0xE000E400, 0x000000C0);
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 17, "in B handler");
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 17, "A must not preempt B");
    assert!(sys.p.nvic.borrow().irq_pending(0), "A stays pending");
}

#[test]
fn tail_chain_reuses_frame() {
    // Direct-drive: take A, pend B, return -> must chain into B (ipsr 17,
    // handler PC, one live entry) instead of unstacking to thread.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x3);
    mem.write32(0xE000E400, 0x000040C0);
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(cpu.ipsr, 16);
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    let lr_a = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr_a, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 17, "chained into B, not returned to thread");
    assert_eq!(cpu.regs.r[15] & !1, 0x08000120, "at B handler");
    assert_eq!(cpu.exc_stack.len(), 1, "one live entry (pop+push)");
    // B's LR returns to the thread the reused frame came from (F9: the
    // stack held only A, so the frame owner is thread-on-MSP).
    assert_eq!(cpu.regs.r[14], super::EXC_RETURN_MSP, "chained LR targets thread MSP frame");
    let lr_b = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr_b, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert!(cpu.exc_stack.is_empty(), "stack drained");
}

#[test]
fn sleeponexit_naps_on_thread_return() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x1);
    mem.write32(0xE000ED10, 0x2); // SCR.SLEEPONEXIT
    cpu.take_exception(sys, &mut mem, 0);
    let lr = cpu.regs.r[14];
    assert!(!cpu.sleeping, "not asleep mid-handler");
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0);
    assert!(cpu.sleeping, "SLEEPONEXIT naps the core on return to thread");
}

#[test]
fn dwt_cyccnt_counts_instructions() {
    // 100 spinning instructions must read back as exactly 100 counts; with
    // TRCENA clear the counter stays frozen.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write16(0x20002000, 0xE7FE); // b . spin in SRAM
    cpu.regs.r[15] = 0x20002001;
    mem.write32(0xE000EDFC, 1 << 24); // DEMCR.TRCENA
    mem.write32(0xE0001000, 1); // DWT_CTRL.CYCCNTENA
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0xE0001004), 100, "CYCCNT tracks instructions 1:1");
    mem.write32(0xE000EDFC, 0); // TRCENA clear freezes
    cpu.run(sys, &mut mem, 50);
    assert_eq!(mem.read32(0xE0001004), 100, "frozen without TRCENA");
}

#[test]
fn msr_basepri_max_semantics() {
    // MSR BASEPRI,R0 (F380 8811) sets the mask; BASEPRI_MAX (F380 8812)
    // only ever raises it; MRS (F3EF 8111) reads it back. Encodings per
    // GAS (arm-none-eabi-as): mrs r0,basepri=F3EF 8011 ✓ sysm 0x11;
    // msr basepri_max,r1=F381 8812 ✓ sysm 0x12. (This pin previously
    // encoded the swapped 0x12/0x13 mapping the decoder carried.)
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write16(0x20002000, 0xF380);
    mem.write16(0x20002002, 0x8811); // msr basepri, r0
    mem.write16(0x20002004, 0xF380);
    mem.write16(0x20002006, 0x8812); // msr basepri_max, r0
    mem.write16(0x20002008, 0xF3EF);
    mem.write16(0x2000200A, 0x8111); // mrs r1, basepri
    mem.write16(0x2000200C, 0xE7FE);
    cpu.regs.r[0] = 0x40;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.basepri, 0x40, "MSR BASEPRI writes through");
    cpu.regs.r[0] = 0x20;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.basepri, 0x40, "BASEPRI_MAX never lowers");
    cpu.regs.r[0] = 0x80;
    cpu.regs.r[15] = 0x20002004; // re-run the MAX insn
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.basepri, 0x80, "BASEPRI_MAX raises");
    cpu.regs.r[15] = 0x20002008; // MRS insn
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[1], 0x80, "MRS BASEPRI reads back");
}

#[test]
fn msr_basepri_faultmask_isolation() {
    // SYSm 17=BASEPRI, 18=BASEPRI_MAX, 19=FAULTMASK (GAS-verified:
    // F3EF 8011/8012/8013, F38x 8811/8812/8813). The three registers
    // are independent: an MSR to one must not disturb the others, and
    // BASEPRI_MAX is raise-only against the live BASEPRI value.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    // Snippet at 0x20002000 (each step re-points PC, like the pin above):
    //   0x00 msr basepri, r0        F380 8811
    //   0x04 mrs r1, basepri        F3EF 8111
    //   0x08 mrs r2, faultmask      F3EF 8213
    //   0x0C msr faultmask, r0      F380 8813
    //   0x10 mrs r2, faultmask      F3EF 8213
    //   0x14 msr basepri_max, r0    F380 8812
    //   0x18 mrs r1, basepri        F3EF 8111
    //   0x1C b .                    E7FE
    for (off, hw) in [
        (0x00u32, 0xF380u16), (0x02, 0x8811),
        (0x04, 0xF3EF), (0x06, 0x8111),
        (0x08, 0xF3EF), (0x0A, 0x8213),
        (0x0C, 0xF380), (0x0E, 0x8813),
        (0x10, 0xF3EF), (0x12, 0x8213),
        (0x14, 0xF380), (0x16, 0x8812),
        (0x18, 0xF3EF), (0x1A, 0x8111),
        (0x1C, 0xE7FE),
    ] {
        mem.write16(0x20002000 + off, hw);
    }
    let base = 0x20002000;
    let step = |cpu: &mut Cpu, mem: &mut FlatMemory, off: u32| {
        cpu.regs.r[15] = (base + off) | 1;
        cpu.run(sys, mem, 1);
        no_fault(cpu, mem);
    };
    // BASEPRI store does not touch FAULTMASK.
    cpu.regs.r[0] = 0x50;
    step(&mut cpu, &mut mem, 0x00); // msr basepri, r0
    assert_eq!(cpu.regs.basepri, 0x50, "MSR sysm17 writes BASEPRI");
    assert!(!cpu.regs.faultmask, "BASEPRI write leaves FAULTMASK clear");
    step(&mut cpu, &mut mem, 0x04); // mrs r1, basepri
    assert_eq!(cpu.regs.r[1], 0x50, "MRS sysm17 reads BASEPRI back");
    step(&mut cpu, &mut mem, 0x08); // mrs r2, faultmask
    assert_eq!(cpu.regs.r[2], 0, "MRS sysm19 reads FAULTMASK=0");
    // FAULTMASK store does not touch BASEPRI.
    cpu.regs.r[0] = 1;
    step(&mut cpu, &mut mem, 0x0C); // msr faultmask, r0
    assert!(cpu.regs.faultmask, "MSR sysm19 writes FAULTMASK");
    assert_eq!(cpu.regs.basepri, 0x50, "FAULTMASK write leaves BASEPRI");
    step(&mut cpu, &mut mem, 0x10); // mrs r2, faultmask
    assert_eq!(cpu.regs.r[2], 1, "MRS sysm19 reads FAULTMASK back");
    // BASEPRI_MAX raise-only against the live value.
    cpu.regs.faultmask = false; // keep the rest of the pin unmasked
    cpu.regs.r[0] = 0x30;
    step(&mut cpu, &mut mem, 0x14); // msr basepri_max, r0 (lower: no-op)
    step(&mut cpu, &mut mem, 0x18); // mrs r1, basepri
    assert_eq!(cpu.regs.r[1], 0x50, "BASEPRI_MAX never lowers BASEPRI");
    cpu.regs.r[0] = 0x70;
    step(&mut cpu, &mut mem, 0x14); // msr basepri_max, r0 (raise)
    step(&mut cpu, &mut mem, 0x18); // mrs r1, basepri
    assert_eq!(cpu.regs.r[1], 0x70, "BASEPRI_MAX raises BASEPRI");
    // FAULTMASK clear is independent too.
    cpu.regs.r[0] = 1;
    step(&mut cpu, &mut mem, 0x0C); // msr faultmask, r0 (=1)
    cpu.regs.r[0] = 0xFE;
    step(&mut cpu, &mut mem, 0x0C); // msr faultmask, r0 (v&1=0)
    assert!(!cpu.regs.faultmask, "MSR sysm19 clears FAULTMASK");
    assert_eq!(cpu.regs.basepri, 0x70, "FAULTMASK clear leaves BASEPRI");
}

#[test]
fn periph_offset_lane_reads() {
    // Peripheral reads at addr%4 != 0: the model aligns + shifts the word
    // up by the byte lane; mem.rs must unshift (regression: WB-USB COUNT
    // regs at +2 read back 0). CPUID @0xE000ED00 = 0x410FC241.
    let _g = lock_boot();
    let (_cpu, mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    assert_eq!(mem.read32(0xE000_ED00), 0x410F_C241, "aligned control");
    assert_eq!(mem.read16(0xE000_ED00), 0xC241, "aligned halfword control");
    assert_eq!(mem.read16(0xE000_ED02), 0x410F, "halfword at +2 lane");
    assert_eq!(mem.read8(0xE000_ED01), 0xC2, "byte at +1 lane");
    assert_eq!(mem.read8(0xE000_ED03), 0x41, "byte at +3 lane");
}

#[test]
fn svc_taken_and_escalated() {
    // Unmasked SVC takes the SVC vector; FAULTMASK-locked SVC halts
    // (lockup: even HardFault is blocked), it does not ghost-take.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write16(0x20002000, 0xDF00); // svc #0
    mem.write16(0x20002002, 0xE7FE); // b .
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "SVC handler returned");
    assert_eq!(mem.read32(0x20001000), 1, "SVC vector (A) ran");

    let (mut cpu2, mut mem2) = boot(&irq_test_image(false));
    let sys2 = crate::sys();
    cpu2.deliver_irqs = true;
    cpu2.regs.faultmask = true;
    mem2.write16(0x20002000, 0xDF00);
    mem2.write16(0x20002002, 0xE7FE);
    cpu2.regs.r[15] = 0x20002001;
    cpu2.run(sys2, &mut mem2, 20);
    assert!(cpu2.fault.is_some(), "FAULTMASK-locked SVC must lock up loudly");
}

fn it_svc_image() -> Vec<u8> {
    // GAS-assembled (.pw-scratch/arduhunt2/it_svc.s, cortex-m4) at 0x08000100:
    // thread_code+0x00 (cmp; itet ls; subls; movhi; movls; b.),
    // irq_handler+0x10 (mrs msp; ldr tramp; str [r0,#24]; bx lr — the
    // ChibiOS epilogue rewrite), trampoline+0x1a (svc 0; b .),
    // svc_handler+0x1e (counter++; add sp,#32; bx lr). Pools: +0x2c
    // trampoline addr, +0x30 svc counter RAM addr.
    let code: &[u16] = &[
        0x2005, 0x2202, 0x2803, 0xBF96, 0x1A80, 0x2111, 0x2122, 0xE7FE, // thread
        0xF3EF, 0x8008, 0x4905, 0x6181, 0x4770, // irq_handler
        0xDF00, 0xE7FE, // trampoline (+0x1a)
        0x4804, 0x6801, 0x3101, 0x6001, 0xB008, 0x4770, // svc_handler (+0x1e)
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x0800011D); // others -> trampoline b .
    }
    w32(&mut img, 11 * 4, 0x0800011F); // SVC -> svc_handler+0x1e
    w32(&mut img, 16 * 4, 0x08000111); // IRQ0 -> irq_handler+0x10
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x12C, 0x0800011A); // trampoline (even, like ChibiOS literal)
    w32(&mut img, 0x130, 0x20001000); // svc counter
    img
}

fn it_svc_scenario(prigroup: u32, basepri_at_svc: u32, svc_prio_byte: u32) -> (Cpu, FlatMemory) {
    let (mut cpu, mut mem) = boot(&it_svc_image());
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 1); // ISER0: enable IRQ0
    cpu.run(sys, &mut mem, 4); // movs, movs, cmp, itet
    assert_eq!(cpu.regs.r[15] & !1, 0x08000108, "at subls slot1");
    mem.write32(0xE000E200, 1); // ISPR0: pend IRQ0 (taken after subls)
    cpu.run(sys, &mut mem, 1); // subls (slot1, skipped); delivery takes IRQ0
    cpu.run(sys, &mut mem, 3); // handler: mrs, ldr, str
    if prigroup != 0 || svc_prio_byte != 0 {
        mem.write32(0xE000ED0C, 0x05FA0000 | (prigroup << 8)); // AIRCR PRIGROUP
        mem.write32(0xE000ED1C, svc_prio_byte << 24); // SHPR2 PRI_11 (SVC)
    }
    cpu.regs.basepri = basepri_at_svc as u8; // epilogue lock still held at the svc
    cpu.run(sys, &mut mem, 1); // bx lr -> return to trampoline
    cpu.run(sys, &mut mem, 200);
    (cpu, mem)
}

fn it_svc_asserts(cpu: &Cpu, mem: &FlatMemory) {
    no_fault(cpu, mem);
    assert_eq!(mem.read32(0x20001000), 1, "SVC handler ran (exit-from-isr svc taken)");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert_eq!(cpu.regs.r[0], 5, "subls was predicated off (LS false)");
    assert_eq!(cpu.regs.r[1], 0x11, "movhi slot2 executed after return; movls slot3 predicated off");
}

#[test]
fn svc_exit_from_isr_mid_it_block() {
    // ArduPilot/ChibiOS wedge repro (2026-12-14 hunt): an IRQ taken
    // mid-IT-block (after slot 1 of `itet ls; subls; movhi; movls`)
    // whose epilogue rewrites the stacked PC to the svc trampoline.
    // Silicon resumes the IT block on return: the svc occupies slot 2
    // (HI, true with the cmp flags C=1,Z=0), the SVC handler discards
    // its frame and returns, and the thread executes slots 2-3. A core
    // that predicates the svc OFF (wrong restored slot/cond) NOPs it
    // into the trampoline's `b .` forever with BASEPRI left locked —
    // the observed 91M-inst starvation (all threads SLEEPING, SysTick
    // masked by the never-unlocked BASEPRI=0x30).
    let _g = lock_boot();
    let (cpu, mem) = it_svc_scenario(0, 0, 0);
    it_svc_asserts(&cpu, &mem);
}

fn it_svc2_image() -> Vec<u8> {
    // GAS-assembled (.pw-scratch/arduhunt2/it_svc2.s) at 0x08000100: PSP
    // thread (CONTROL=6), irq_handler+0x1c (mrs psp epilogue rewrite),
    // trampoline+0x26, svc_handler+0x2a (counter++; psp+=104; bx lr).
    // Pools: +0x40 psp_top, +0x44 trampoline, +0x48 counter.
    let code: &[u16] = &[
        0x480F, 0xF380, 0x8809, 0x2006, 0xF380, 0x8814, 0x2005, 0x2202, 0x2803, 0xBF96, // thread setup+itet
        0x1A80, 0x2111, 0x2122, 0xE7FE, // subls, movhi, movls, b.
        0xF3EF, 0x8009, 0x4908, 0x6181, 0x4770, // irq_handler +0x1c
        0xDF00, 0xE7FE, // trampoline +0x26
        0x4807, 0x6801, 0x3101, 0x6001, 0xF3EF, 0x8009, 0x3068, 0xF380, 0x8809, 0x4770, // svc_handler +0x2a
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000129); // others -> trampoline b .
    }
    w32(&mut img, 11 * 4, 0x0800012B); // SVC -> svc_handler+0x2a
    w32(&mut img, 16 * 4, 0x0800011D); // IRQ0 -> irq_handler+0x1c
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x140, 0x20003000); // psp_top
    w32(&mut img, 0x144, 0x08000126); // trampoline
    w32(&mut img, 0x148, 0x20001000); // svc counter
    img
}

#[test]
fn svc_exit_from_isr_mid_it_block_fp_psp() {
    // Full guest shape: PSP thread with FPCA (extended lazy frames),
    // ChibiOS svc discard (PSP += 104).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&it_svc2_image());
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000); // CPACR CP10+CP11
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 1); // ISER0
    cpu.run(sys, &mut mem, 8); // ldr,msr psp,movs,msr ctl,movs,movs,cmp,itet
    assert_eq!(cpu.regs.r[15] & !1, 0x08000114, "at subls slot1");
    mem.write32(0xE000E200, 1); // pend IRQ0
    cpu.run(sys, &mut mem, 1); // subls; delivery takes IRQ0 (extended frame)
    cpu.run(sys, &mut mem, 4); // handler: mrs,ldr,str,bx lr -> trampoline
    cpu.run(sys, &mut mem, 200);
    it_svc_asserts(&cpu, &mem);
}

fn it_svc3_image() -> Vec<u8> {
    // GAS-assembled (.pw-scratch/arduhunt2/it_svc3.s) at 0x08000100: PSP
    // thread (CONTROL=6); irq_handler+0x1c crafts an epilogue frame
    // (PSP-=104, xPSR=0x01000000 at +28, PC=trampoline at +24, bx lr);
    // trampoline+0x30; svc_handler+0x34 (counter++; psp+=104; bx lr).
    // Pools: +0x48 psp_top, +0x4c crafted xPSR, +0x50 trampoline,
    // +0x54 counter.
    let code: &[u16] = &[
        0x4811, 0xF380, 0x8809, 0x2006, 0xF380, 0x8814, 0x2005, 0x2202, 0x2803, 0xBF96,
        0x1A80, 0x2111, 0x2122, 0xE7FE,
        0xF3EF, 0x8009, 0x3868, 0xF380, 0x8809, 0x4909, 0x61C1, 0x4909, 0x6181, 0x4770,
        0xDF00, 0xE7FE,
        0x4807, 0x6801, 0x3101, 0x6001, 0xF3EF, 0x8009, 0x3068, 0xF380, 0x8809, 0x4770,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000133);
    }
    w32(&mut img, 11 * 4, 0x08000135); // SVC -> svc_handler+0x34
    w32(&mut img, 16 * 4, 0x0800011D); // IRQ0 -> irq_handler+0x1c
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x148, 0x20003000);
    w32(&mut img, 0x14C, 0x01000000);
    w32(&mut img, 0x150, 0x08000130);
    w32(&mut img, 0x154, 0x20001000);
    img
}

#[test]
fn svc_exit_from_isr_crafted_epilogue_frame() {
    // The actual ArduPilot wedge: the epilogue returns through a
    // CRAFTED frame whose xPSR=0x01000000 (ITSTATE=0, flags=0 by
    // design). Silicon restores ITSTATE=0 there, so the trampoline
    // svc executes unpredicated; the SVC handler discards it and
    // returns through the real frame (ITSTATE=remaining slots).
    // Restoring the interrupted thread's IT from a side stack instead
    // predicated the svc off against the crafted zero flags.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&it_svc3_image());
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000);
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 1);
    cpu.run(sys, &mut mem, 8);
    assert_eq!(cpu.regs.r[15] & !1, 0x08000114, "at subls slot1");
    mem.write32(0xE000E200, 1);
    cpu.run(sys, &mut mem, 1); // subls; delivery takes IRQ0
    cpu.run(sys, &mut mem, 10); // crafted-frame epilogue + bx lr
    cpu.run(sys, &mut mem, 200);
    it_svc_asserts(&cpu, &mem);
}

// MSP-leak lane repro (scratch .pw-scratch/mspleak/repro1.s, clang-assembled
// 0x08000100): loopable ChibiOS epilogue shape. Thread (PSP) pends IRQ0;
// handler = push{r4,lr}; craft PSP-0x68 frame (xPSR/PC=trampoline);
// msr psp; pop{r4,pc} (EXC_RETURN); trampoline: svc 0; b thread_loop.
// SVC handler: counter++; PSP+=0x68; bx lr. Iterating must keep BOTH
// banks exact: MSP init top, PSP thread top (SPSEL=1).
fn mspleak_image(ctrl: u32) -> Vec<u8> {
    let code: &[u16] = &[
        0x4816, 0xF380, 0x8809, 0x4816, 0xF380, 0x8814, 0xEE00, 0x0A10, 0xE7FF, 0x4814, 0x2101,
        0x6001, 0xE7FB, 0xB510, 0xF3EF, 0x8409, 0x3C68, 0x4B11, 0x61E3, 0x4B11, 0x61A3, 0xF384,
        0x8809, 0xBD10, 0xDF00, 0xE7EE, 0x480E, 0x6801, 0x1C49, 0x6001, 0xF3EF, 0x8309, 0x3368,
        0xF383, 0x8809, 0x4770, 0x3000, 0x2000, 0x0002, 0x0000, 0x0000, 0x0100, 0xE200, 0xE000,
        0x1000, 0x2000, 0x0048, 0x0000, 0x004C, 0x0000, 0x0054, 0x0000, 0x0050, 0x0000, 0x0030,
        0x0000, 0x0058, 0x0000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // MSP init top
    w32(&mut img, 0x04, 0x08000101); // reset -> _start
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000119); // others -> thread_loop branch
    }
    w32(&mut img, 11 * 4, 0x08000135); // SVC -> svc_handler+0x34
    w32(&mut img, 16 * 4, 0x0800011B); // IRQ0 -> irq_handler+0x1a
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x100 + 0x4C, ctrl); // ctrl_val word
    // The scratch .o was unlinked: literal pools hold section offsets of
    // their labels. Rewrite pools with the VALUES the code consumes
    // (psp_top/ctrl/ISPR0/xpsr are loaded as values; trampoline as an
    // address; svc_counter as the counter's RAM address).
    w32(&mut img, 0x100 + 0x5C, 0x2000_3000); // psp_top value
    w32(&mut img, 0x100 + 0x60, ctrl); // ctrl_val value
    w32(&mut img, 0x100 + 0x64, 0xE000_E200); // ISPR0 value
    w32(&mut img, 0x100 + 0x68, 0x0100_0000); // crafted_xpsr value
    w32(&mut img, 0x100 + 0x6C, 0x0800_0131); // trampoline addr|1
    w32(&mut img, 0x100 + 0x70, 0x2000_1000); // svc_counter addr
    img
}

fn mspleak_run(ctrl: u32, fpccr: u32, tag: &str) {
    let (mut cpu, mut mem) = boot(&mspleak_image(ctrl));
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000); // CPACR CP10+CP11
    mem.write32(0xE000EF34, fpccr); // FPCCR ASPEN/LSPEN per variant
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 1); // ISER0: IRQ0 enable
    let mut seen = 0u32;
    for _step in 0..200_000 {
        cpu.run(sys, &mut mem, 1);
        let cnt = mem.read32(0x20001000);
        if cnt > seen && (cpu.regs.r[15] & !1) == 0x08000112 {
            seen = cnt;
            assert_eq!(cpu.ipsr, 0, "{tag}: thread mode at loop iter {seen}");
            assert_eq!(
                cpu.read_msp(),
                0x20002000,
                "{tag}: MSP bank drifted by iter {seen} (delta {:#x})",
                cpu.read_msp().wrapping_sub(0x20002000)
            );
            assert_eq!(
                cpu.read_psp(),
                0x20003000,
                "{tag}: PSP bank drifted/zeroed by iter {seen} (psp {:#010x})",
                cpu.read_psp()
            );
            assert_eq!(cpu.regs.control & 2, 2, "{tag}: SPSEL still 1 at iter {seen}");
            if seen >= 50 {
                break;
            }
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen, 50, "{tag}: completed 50 epilogue->svc cycles (seen {seen})");
}

#[test]
fn mspleak_epilogue_svc_iterated_msp_psp_balance() {
    // §252 ArduPilot census: MSP loses exactly 8 B per epilogue SysTick
    // after onset. Variants: basic frame; extended lazy (ASPEN|LSPEN);
    // extended eager (ASPEN only). PSP=0-under-SPSEL (PX4 §254 flag) is
    // asserted alongside MSP every iteration (read_psp + SPSEL above).
    let _g = lock_boot();
    // _start executes vmov s0,r0 (FPCA sticky set like HW); variants
    // differ only in FPCCR ASPEN/LSPEN (entry frame size selector).
    mspleak_run(2, 0, "basic");
    mspleak_run(2, 0xC000_0000, "ext-lazy");
    mspleak_run(2, 0x8000_0000, "ext-eager");
}

fn mspleak2_image(ctrl: u32) -> Vec<u8> {
    // Switch-leg repro (scratch .pw-scratch/mspleak/repro2.s): two PSP
    // threads alternate through a __port_switch clone on every epilogue
    // SysTick (trampoline = bl do_preempt; svc 0). Thread structs carry
    // saved SP at +0xc (0x20002000 A / 0x20002010 B); B's initial saved
    // context mimics a thread switched out at its own epilogue.
    let code: &[u16] = &[
        0x4826, 0xF380, 0x8809, 0x4826, 0xF380, 0x8814, 0xE7FF, 0x4825, 0x2101, 0x6001, 0xE7FB,
        0xB510, 0xF3EF, 0x8409, 0x3C68, 0x4B22, 0x61E3, 0x4B22, 0x61A3, 0xF384, 0x8809, 0xBD10,
        0xF000, 0xF802, 0xDF00, 0xE7EC, 0xB538, 0x4B1E, 0x681C, 0x2C00, 0xD104, 0x481D, 0x491D,
        0x2401, 0x601C, 0xE003, 0x481B, 0x491A, 0x2400, 0x601C, 0xE8BD, 0x4038, 0xE7FF, 0xE92D,
        0x4FF0, 0xF8C1, 0xD00C, 0xF8D0, 0xD00C, 0xE8BD, 0x8FF0, 0x4815, 0x6801, 0x1C49, 0x6001,
        0xF3EF, 0x8309, 0x3368, 0xF383, 0x8809, 0x4770, 0x3000, 0x2000, 0x0002, 0x0000, 0x0000,
        0x0100, 0xE200, 0xE000, 0x1000, 0x2000, 0x1004, 0x2000, 0x2000, 0x2000, 0x2010, 0x2000,
        0x0000, 0x007A, 0x0000, 0x007E, 0x0000, 0x0086, 0x0000, 0x0082, 0x0000, 0x002C, 0x0000,
        0x008E, 0x0000, 0x0096, 0x0000, 0x0092, 0x0000, 0x008A, 0x0000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000115);
    }
    w32(&mut img, 11 * 4, 0x08000167); // SVC -> svc_handler+0x66
    w32(&mut img, 16 * 4, 0x08000117); // IRQ0 -> irq_handler+0x16
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x100 + 0x9C, 0x2000_3000); // pspA_top
    w32(&mut img, 0x100 + 0xA0, ctrl); // ctrl_val
    w32(&mut img, 0x100 + 0xA4, 0xE000_E200); // ISPR0
    w32(&mut img, 0x100 + 0xA8, 0x0100_0000); // crafted_xpsr
    w32(&mut img, 0x100 + 0xAC, 0x0800_012D); // switch_tramp|1
    w32(&mut img, 0x100 + 0xB0, 0x2000_1004); // cur_flag
    w32(&mut img, 0x100 + 0xB4, 0x2000_2010); // structB
    w32(&mut img, 0x100 + 0xB8, 0x2000_2000); // structA
    w32(&mut img, 0x100 + 0xBC, 0x2000_1000); // svc_counter
    img
}

#[test]
fn mspleak2_switch_leg_msp_psp_balance() {
    // Switch leg of the §252 cycle: epilogue -> bl do_preempt ->
    // __port_switch (push.w/pop.w + SP swap) -> svc discard. Assert MSP
    // init top and alternating exact PSP tops (never 0) every cycle.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&mspleak2_image(2));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 1);
    // Thread B initial stack (Btop 0x20003800): entry frame at Btop-32
    // (PC=thread_loop, xPSR=0x01000000); saved switch context at
    // Btop-104-36 with pc=svc_insn|1; structB+0xc = that save SP.
    let btop = 0x2000_3800u32;
    mem.write32(btop - 32 + 24, 0x0800_010F);
    mem.write32(btop - 32 + 28, 0x0100_0000);
    let bsave = btop - 104 - 36;
    mem.write32(bsave + 32, 0x0800_0131); // pop.w pc slot = svc_insn|1
    mem.write32(0x2000_2010 + 0xC, bsave);
    let mut seen = 0u32;
    let mut last_psp = 0u32;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        let cnt = mem.read32(0x20001000);
        if cnt > seen && (cpu.regs.r[15] & !1) == 0x0800010E {
            seen = cnt;
            assert_eq!(cpu.ipsr, 0, "switch: thread at iter {seen}");
            assert_eq!(cpu.read_msp(), 0x20002000, "switch: MSP drift iter {seen}");
            let psp = cpu.read_psp();
            assert!(
                psp == 0x20003000 || psp == btop,
                "switch: PSP {:#010x} not a thread top at iter {seen}",
                psp
            );
            assert_ne!(psp, last_psp, "switch: PSP did not alternate at iter {seen}");
            assert_ne!(psp, 0, "switch: PSP=0 under SPSEL at iter {seen}");
            assert_eq!(cpu.regs.control & 2, 2, "switch: SPSEL at iter {seen}");
            last_psp = psp;
            if seen >= 40 {
                break;
            }
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen, 40, "switch: completed 40 cycles (seen {seen})");
}

fn mspleak2f_image() -> Vec<u8> {
    // FPU switch-leg repro (scratch .pw-scratch/mspleak/repro2f.s):
    // repro2 + vpush/vpop {s16-s31} in __port_switch, CONTROL=6,
    // extended lazy frames (switch pushes 100 bytes).
    let code: &[u16] = &[
        0x4829, 0xF380, 0x8809, 0x4829, 0xF380, 0x8814, 0xEE00, 0x0A10, 0xE7FF, 0x4827, 0x2101,
        0x6001, 0xE7FB, 0xB510, 0xF3EF, 0x8409, 0x3C68, 0x4B24, 0x61E3, 0x4B24, 0x61A3, 0xF384,
        0x8809, 0xBD10, 0xF000, 0xF802, 0xDF00, 0xE7EC, 0xB538, 0x4B20, 0x681C, 0x2C00, 0xD104,
        0x481F, 0x491F, 0x2401, 0x601C, 0xE003, 0x481D, 0x491C, 0x2400, 0x601C, 0xE8BD, 0x4038,
        0xE7FF, 0xE92D, 0x4FF0, 0xED2D, 0x8A10, 0xF8C1, 0xD00C, 0xF8D0, 0xD00C, 0xECBD, 0x8A10,
        0xE8BD, 0x8FF0, 0x4815, 0x6801, 0x1C49, 0x6001, 0xF3EF, 0x8309, 0x3368, 0xF383, 0x8809,
        0x4770, 0x3000, 0x2000, 0x0002, 0x0000, 0x0000, 0x0100, 0xE200, 0xE000, 0x1000, 0x2000,
        0x1004, 0x2000, 0x2000, 0x2000, 0x2010, 0x2000, 0x0000, 0x0086, 0x0000, 0x008A, 0x0000,
        0x0092, 0x0000, 0x008E, 0x0000, 0x0030, 0x0000, 0x009A, 0x0000, 0x00A2, 0x0000, 0x009E,
        0x0000, 0x0096, 0x0000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000119);
    }
    w32(&mut img, 11 * 4, 0x08000173); // SVC -> svc_handler+0x72
    w32(&mut img, 16 * 4, 0x0800011B); // IRQ0 -> irq_handler+0x1a
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x100 + 0xA8, 0x2000_3000);
    w32(&mut img, 0x100 + 0xAC, 2); // ctrl = SPSEL (FPCA via vmov sticky)
    w32(&mut img, 0x100 + 0xB0, 0xE000_E200);
    w32(&mut img, 0x100 + 0xB4, 0x0100_0000);
    w32(&mut img, 0x100 + 0xB8, 0x0800_0131);
    w32(&mut img, 0x100 + 0xBC, 0x2000_1004);
    w32(&mut img, 0x100 + 0xC0, 0x2000_2010);
    w32(&mut img, 0x100 + 0xC4, 0x2000_2000);
    w32(&mut img, 0x100 + 0xC8, 0x2000_1000);
    img
}

#[test]
fn mspleak2f_switch_fpu_leg_msp_psp_balance() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&mspleak2f_image());
    let sys = crate::sys();
    mem.write32(0xE000ED88, 0x00F0_0000); // CPACR
    mem.write32(0xE000EF34, 0xC000_0000); // FPCCR ASPEN|LSPEN (lazy)
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 1);
    let btop = 0x2000_3800u32;
    // B extended entry frame at Btop-104; saved switch ctx (100B) below
    // the crafted-pop landing (Btop-104): pc slot at savesp+96.
    mem.write32(btop - 104 + 24, 0x0800_0113);
    mem.write32(btop - 104 + 28, 0x0100_0000);
    let bsave = btop - 104 - 100;
    mem.write32(bsave + 96, 0x0800_0135);
    mem.write32(0x2000_2010 + 0xC, bsave);
    let mut seen = 0u32;
    let mut last_psp = 0u32;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        let cnt = mem.read32(0x20001000);
        if cnt > seen && (cpu.regs.r[15] & !1) == 0x08000112 {
            seen = cnt;
            assert_eq!(cpu.ipsr, 0, "fpu-switch: thread at iter {seen}");
            assert_eq!(cpu.read_msp(), 0x20002000, "fpu-switch: MSP drift iter {seen}");
            let psp = cpu.read_psp();
            assert!(
                psp == 0x20003000 || psp == btop,
                "fpu-switch: PSP {:#010x} not a thread top at iter {seen}",
                psp
            );
            assert_ne!(psp, last_psp, "fpu-switch: PSP did not alternate at iter {seen}");
            assert_ne!(psp, 0, "fpu-switch: PSP=0 under SPSEL at iter {seen}");
            last_psp = psp;
            if seen >= 40 {
                break;
            }
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen, 40, "fpu-switch: completed 40 cycles (seen {seen})");
}

fn mspleak3_image() -> Vec<u8> {
    // Tail-chain repro (scratch .pw-scratch/mspleak/repro3a.s): repro1
    // epilogue pends IRQ1 (equal prio, plain push/pop handler) right
    // before pop{r4,pc}, so the crafted EXC_RETURN tail-chains.
    let code: &[u16] = &[
        0x481D, 0xF380, 0x8809, 0x481D, 0xF380, 0x8814, 0xEE00, 0x0A10, 0xE7FF, 0x481B, 0x2101,
        0x6001, 0xE7FB, 0xB510, 0xF3EF, 0x8409, 0x3C68, 0x4B18, 0x61E3, 0x4B18, 0x61A3, 0xF384,
        0x8809, 0x4B17, 0x2202, 0x601A, 0xBD10, 0xDF00, 0xE7EB, 0xB508, 0x4814, 0x6801, 0x1C49,
        0x6001, 0xBD08, 0x4813, 0x6801, 0x1C49, 0x6001, 0xF3EF, 0x8309, 0x3368, 0xF383, 0x8809,
        0x4770, 0x3000, 0x2000, 0x0002, 0x0000, 0x0000, 0x0100, 0xE200, 0xE000, 0x1000, 0x2000,
        0xE204, 0xE000, 0x1008, 0x2000, 0x0000, 0x005A, 0x0000, 0x005E, 0x0000, 0x0066, 0x0000,
        0x0062, 0x0000, 0x0036, 0x0000, 0x006E, 0x0000, 0x0072, 0x0000, 0x006A, 0x0000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000119);
    }
    w32(&mut img, 11 * 4, 0x08000147); // SVC -> svc_handler+0x46
    w32(&mut img, 16 * 4, 0x0800011B); // IRQ0 -> irq_handler+0x1a
    w32(&mut img, 17 * 4, 0x0800013B); // IRQ1 -> irq1_handler+0x3a
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x100 + 0x78, 0x2000_3000);
    w32(&mut img, 0x100 + 0x7C, 2);
    w32(&mut img, 0x100 + 0x80, 0xE000_E200);
    w32(&mut img, 0x100 + 0x84, 0x0100_0000);
    w32(&mut img, 0x100 + 0x88, 0x0800_0137); // trampoline+0x36|1
    w32(&mut img, 0x100 + 0x8C, 0xE000_E200); // ISPR0 (write 2 = pend IRQ1)
    w32(&mut img, 0x100 + 0x90, 0x2000_1008); // irq1_counter
    w32(&mut img, 0x100 + 0x94, 0x2000_1000); // svc_counter
    img
}

fn mspleak4_image() -> Vec<u8> {
    // Nested repro (scratch .pw-scratch/mspleak/repro4.s): thread pends
    // IRQ0 (plain handler); IRQ0 handler pends IRQ1 at higher priority
    // (preempts nested on MSP); IRQ1 handler counts + returns via F1.
    let code: &[u16] = &[
        0x4817, 0xF380, 0x8809, 0x4817, 0xF380, 0x8814, 0xEE00, 0x0A10, 0xE7FF, 0x4815, 0x2101,
        0x6001, 0xE7FB, 0xB510, 0x4B13, 0x2202, 0x601A, 0xBD10, 0xDF00, 0xE7F4, 0x4811, 0x6801,
        0x1C49, 0x6001, 0x4770, 0x480F, 0x6801, 0x1C49, 0x6001, 0xF3EF, 0x8309, 0x3368, 0xF383,
        0x8809, 0x4770, 0x3000, 0x2000, 0x0002, 0x0000, 0x0000, 0x0100, 0xE200, 0xE000, 0x1000,
        0x2000, 0xE204, 0xE000, 0x0000, 0x0046, 0x0000, 0x004A, 0x0000, 0x0052, 0x0000, 0x005A,
        0x0000, 0x0056, 0x0000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000119);
    }
    w32(&mut img, 11 * 4, 0x08000133); // SVC -> svc_handler+0x32 (unused)
    w32(&mut img, 16 * 4, 0x0800011B); // IRQ0 -> irq_handler+0x1a
    w32(&mut img, 17 * 4, 0x08000129); // IRQ1 -> irq1_handler+0x28
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    w32(&mut img, 0x100 + 0x60, 0x2000_3000);
    w32(&mut img, 0x100 + 0x64, 2);
    w32(&mut img, 0x100 + 0x68, 0xE000_E200);
    w32(&mut img, 0x100 + 0x6C, 0xE000_E200); // ISPR0 (write 2 = pend IRQ1)
    w32(&mut img, 0x100 + 0x70, 0x2000_1000);
    img
}

#[test]
fn mspleak3_tailchain_and_mspleak4_nested_balance() {
    let _g = lock_boot();
    // Tail-chain at crafted return (basic + extended lazy).
    for (fpccr, tag) in [(0u32, "tail-basic"), (0xC000_0000u32, "tail-extlazy")] {
        let (mut cpu, mut mem) = boot(&mspleak3_image());
        let sys = crate::sys();
        mem.write32(0xE000ED88, 0x00F0_0000);
        mem.write32(0xE000EF34, fpccr);
        cpu.deliver_irqs = true;
        mem.write32(0xE000E100, 3); // ISER0: IRQ0+IRQ1
        let mut seen = 0u32;
        for _step in 0..400_000 {
            cpu.run(sys, &mut mem, 1);
            let cnt = mem.read32(0x20001000);
            if cnt > seen && (cpu.regs.r[15] & !1) == 0x08000112 {
                seen = cnt;
                assert_eq!(cpu.ipsr, 0, "{tag}: thread iter {seen}");
                assert_eq!(
                    cpu.read_msp(),
                    0x20002000,
                    "{tag}: MSP drift iter {seen} (delta {:#x})",
                    cpu.read_msp().wrapping_sub(0x20002000)
                );
                assert_eq!(cpu.read_psp(), 0x20003000, "{tag}: PSP drift/zero iter {seen}");
                if seen >= 40 {
                    break;
                }
            }
        }
        no_fault(&cpu, &mem);
        assert_eq!(seen, 40, "{tag}: 40 cycles (seen {seen})");
        assert_eq!(
            mem.read32(0x20001008),
            40,
            "{tag}: IRQ1 tail-chain handler ran every cycle (count {})",
            mem.read32(0x20001008)
        );
    }
    // Nested preemption on MSP (IRQ1 prio 0x40 preempts IRQ0 0x80).
    for (fpccr, tag) in [(0u32, "nested-basic"), (0xC000_0000u32, "nested-extlazy")] {
        let (mut cpu, mut mem) = boot(&mspleak4_image());
        let sys = crate::sys();
        mem.write32(0xE000ED88, 0x00F0_0000);
        mem.write32(0xE000EF34, fpccr);
        cpu.deliver_irqs = true;
        mem.write32(0xE000E100, 3);
        mem.write32(0xE000E400, 0x0000_4080); // IPR0=0x80 (IRQ0), IPR1=0x40 (IRQ1)
        let mut seen = 0u32;
        for _step in 0..400_000 {
            cpu.run(sys, &mut mem, 1);
            let cnt = mem.read32(0x20001000);
            if cnt > seen && (cpu.regs.r[15] & !1) == 0x08000112 {
                seen = cnt;
                assert_eq!(cpu.ipsr, 0, "{tag}: thread iter {seen}");
                assert_eq!(
                    cpu.read_msp(),
                    0x20002000,
                    "{tag}: MSP drift iter {seen} (delta {:#x})",
                    cpu.read_msp().wrapping_sub(0x20002000)
                );
                assert_eq!(cpu.read_psp(), 0x20003000, "{tag}: PSP drift/zero iter {seen}");
                if seen >= 40 {
                    break;
                }
            }
        }
        no_fault(&cpu, &mem);
        assert_eq!(seen, 40, "{tag}: 40 cycles (seen {seen})");
    }
}

#[test]
fn svc_exit_from_isr_mid_it_block_basepri() {
    // Guest conditions at the wedging svc: BASEPRI=0x30 still locked by
    // the epilogue, PRIGROUP=3 (ChibiOS CORTEX_PRIGROUP_INIT = 7-4),
    // SVC priority byte 0x10 (CORTEX_PRIORITY_SVCALL=1 shifted).
    let _g = lock_boot();
    let (cpu, mem) = it_svc_scenario(3, 0x30, 0x10);
    it_svc_asserts(&cpu, &mem);
}

#[test]
fn usagefault_nocp_escalates_past_basepri() {
    // NOCP with USGFAULTENA + low UsageFault priority under BASEPRI must
    // escalate to a TAKEN HardFault (vector B), with the NOCP sticky set.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 18); // SHCSR.USGFAULTENA
    mem.write8(0xE000ED1A, 0x80); // SHPR1 UsageFault byte = 0x80
    cpu.regs.basepri = 0x40; // masks 0x80, not HardFault (-1)
    mem.write16(0x20002000, 0xEEF1); // vsqrt s17,s18 (needs CPACR=FPU)
    mem.write16(0x20002002, 0x8AC9);
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 30);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "HardFault handler returned");
    assert_eq!(mem.read32(0x20001004), 1, "HardFault vector (B) ran");
    assert_ne!(mem.read32(0xE000ED28) & 0x00080000, 0, "NOCP sticky latched");
}

#[test]
fn aircr_vectkey_gate() {
    // AIRCR writes need the VECTKEY in the HIGH halfword; the old gate
    // checked the low half, so PRIGROUP/SYSRESETREQ never applied.
    let _g = lock_boot();
    let (_, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    assert_eq!((mem.read32(0xE000ED0C) >> 8) & 7, 0, "reset PRIGROUP=0");
    mem.write32(0xE000ED0C, 0x05FA0300); // valid key, PRIGROUP=3
    assert_eq!((mem.read32(0xE000ED0C) >> 8) & 7, 3, "PRIGROUP write applies");
    mem.write32(0xE000ED0C, 0x00000300); // bad key: ignored
    assert_eq!((mem.read32(0xE000ED0C) >> 8) & 7, 3, "bad key ignored");
    mem.write32(0xE000ED0C, 0x05FA0000); // back to 0
    assert_eq!((mem.read32(0xE000ED0C) >> 8) & 7, 0);
    let _ = sys;
}

#[test]
fn prigroup_subpriority_ignores_preemption() {
    // PRIGROUP=0: A=0x41 and B=0x40 share group 0x20 — subpriority never
    // preempts, so B must NOT preempt running A (full-value compare would).
    // B=0x3F (group 0x1F) does preempt.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED0C, 0x05FA0000); // PRIGROUP=0 explicitly
    mem.write32(0xE000E100, 0x3);
    mem.write32(0xE000E400, 0x00004041); // A=0x41, B=0x40
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 16, "in A handler");
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 16, "same-group subpriority must not preempt");
    assert!(sys.p.nvic.borrow().irq_pending(1), "B stays pending");
    mem.write8(0xE000E401, 0x3F); // B=0x3F: group 0x1F < 0x20
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 17, "lower group preempts");
}

#[test]
fn basepri_masks_by_group() {
    // BASEPRI compares in group space: with PRIGROUP=0, BASEPRI=0x41
    // (group 0x20) masks B=0x40 (group 0x20) — full-value compare would
    // let it through (0x40 < 0x41). BASEPRI=0x60 (group 0x30) releases it.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED0C, 0x05FA0000);
    mem.write32(0xE000E100, 0x2);
    mem.write32(0xE000E400, 0x00004000);
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    cpu.regs.basepri = 0x41;
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "group-masked IRQ must not activate");
    assert_eq!(mem.read32(0x20001004), 0);
    assert!(sys.p.nvic.borrow().irq_pending(1), "stays pending");
    cpu.regs.basepri = 0x60;
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001004), 1, "released by higher group");
}

#[test]
fn sev_wfe_event_register() {
    // SEV then WFE: event registered -> clear-and-continue, no sleep.
    // Bare WFE: sleeps. Encodings: SEV=BF40, WFE=BF20, b .=E7FE.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write16(0x20002000, 0xBF40);
    mem.write16(0x20002002, 0xBF20);
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3);
    no_fault(&cpu, &mem);
    assert!(!cpu.sleeping, "SEV-armed WFE must not sleep");
    assert_eq!(cpu.regs.r[15] & !1, 0x20002004, "past the WFE");

    let (mut cpu2, mut mem2) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys2 = crate::sys();
    cpu2.deliver_irqs = true;
    mem2.write16(0x20002000, 0xBF20);
    mem2.write16(0x20002002, 0xE7FE);
    cpu2.regs.r[15] = 0x20002001;
    cpu2.run(sys2, &mut mem2, 2);
    no_fault(&cpu2, &mem2);
    assert!(cpu2.sleeping, "bare WFE sleeps with no event");
}

#[test]
fn exception_entry_return_sets_event() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    assert!(!cpu.event_register, "reset clears the event register");
    cpu.take_exception(sys, &mut mem, 0);
    assert!(cpu.event_register, "entry sets the event");
    cpu.event_register = false;
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    assert!(cpu.event_register, "return sets the event");
}

#[test]
fn cps_faultmask_target() {
    // CPSID F (B673) sets FAULTMASK, leaving PRIMASK alone; CPSIE I (B662)
    // still drives PRIMASK. Bit 4 is the value, bit 0 the target.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write16(0x20002000, 0xB673); // cpsid f
    mem.write16(0x20002002, 0xB663); // cpsie f
    mem.write16(0x20002004, 0xB672); // cpsid i
    mem.write16(0x20002006, 0xE7FE);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert!(cpu.regs.faultmask, "CPSID F sets FAULTMASK");
    assert_eq!(cpu.regs.primask, 0, "PRIMASK untouched by F-target");
    cpu.run(sys, &mut mem, 1);
    assert!(!cpu.regs.faultmask, "CPSIE F clears FAULTMASK");
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.primask, 1, "CPSID I still drives PRIMASK");
}

#[test]
fn stkalign_pads_and_roundtrips() {
    // CCR reset carries STKALIGN=1: an entry from a 4-but-not-8-aligned PSP
    // pads one word (xPSR bit 9 set) and the return skips it exactly.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    assert_ne!(mem.read32(0xE000ED14) & (1 << 9), 0, "STKALIGN reset set");
    cpu.deliver_irqs = true;
    cpu.regs.control |= 2;
    cpu.regs.psp = 0x200013E4;
    cpu.regs.r[13] = 0x200013E4;
    cpu.regs.r[0] = 0xDEADBEEF;
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(cpu.regs.r[13] & 7, 0, "post-push SP 8-aligned");
    // Frame R0 sits at the aligned SP; stacked xPSR flags the pad.
    assert_eq!(mem.read32(0x200013C0), 0xDEADBEEF, "R0 at aligned base");
    assert_ne!(mem.read32(0x200013DC) & 0x200, 0, "xPSR ALIGN bit");
    let lr = cpu.regs.r[14];
    assert_eq!(lr, super::EXC_RETURN_PSP, "PSP thread entry");
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[13], 0x200013E4, "SP fully restored past pad");
    assert_eq!(cpu.regs.r[0], 0xDEADBEEF, "regs round-tripped");
    assert_eq!(cpu.ipsr, 0);
}

#[test]
fn stkalign_disabled_no_pad() {
    // With STKALIGN cleared, odd-aligned entry stacks tight, no pad flag.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED14, 0); // clear STKALIGN
    cpu.regs.control |= 2;
    cpu.regs.psp = 0x200013E4;
    cpu.regs.r[13] = 0x200013E4;
    cpu.regs.r[0] = 0x12345678;
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(mem.read32(0x200013C4), 0x12345678, "R0 at unpadded base");
    assert_eq!(mem.read32(0x200013E0) & 0x200, 0, "no ALIGN flag");
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[13], 0x200013E4, "SP restored");
}

#[test]
fn crafted_exc_return_fptype_context_switch() {
    // PX4/NuttX shape (fmuv3 HardFault at the common-handler `bx lr`):
    // the handler software-restores the NEXT task's context and `bx lr`
    // with an EXC_RETURN loaded from that task's saved context — its
    // FType/SPSEL need not match the frame size of the entry that
    // interrupted the current task. Silicon pops the frame size the
    // EXC_RETURN names, from the stack it names. Phase 1: basic entry
    // (LR=F9) returns via a crafted extended frame on a guest-switched
    // MSP (LR=E9). Phase 2: the reverse (extended entry, basic crafted
    // return). Phase 3: crafted PSP extended return.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    // Phase 1: basic entry, crafted E9/MSP extended pop.
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(cpu.regs.r[14], super::EXC_RETURN_MSP, "basic entry LR");
    let frame = 0x20003000;
    for i in 0..4 {
        mem.write32(frame + 4 * i as u32, 0xA0 + i as u32);
    }
    mem.write32(frame + 16, 0xA12);
    mem.write32(frame + 20, 0xA14);
    mem.write32(frame + 24, 0x0800_0100); // stacked PC (even: forced Thumb)
    mem.write32(frame + 28, 0x0100_0000); // stacked xPSR
    for i in 0..16 {
        mem.write32(frame + 32 + 4 * i as u32, 0x5A00_0000 + i as u32);
    }
    mem.write32(frame + 96, 0x1234_5678); // FPSCR slot
    cpu.write_msp(frame);
    cpu.regs.r[14] = super::EXC_RETURN_MSP_FP;
    cpu.regs.r[15] = 0x0800_0201;
    assert!(cpu.exception_return(sys, &mut mem, super::EXC_RETURN_MSP_FP, 0x0800_0200));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "crafted E9 return reaches thread, not a fault handler");
    assert_eq!(cpu.regs.r[15], 0x0800_0101, "resumed at crafted stacked PC");
    assert_eq!(cpu.regs.r[13], frame + 104, "extended pop advances 104");
    assert_eq!(cpu.read_msp(), frame + 104, "MSP bank advances with the pop");
    assert_eq!(cpu.regs.r[0], 0xA0);
    assert_eq!(cpu.regs.r[3], 0xA3);
    assert_eq!(cpu.regs.r[12], 0xA12);
    assert_eq!(cpu.regs.r[14], 0xA14);
    assert_eq!(cpu.regs.s[3], 0x5A00_0003, "S0-S15 restored from crafted frame");
    assert_eq!(cpu.regs.fpscr, 0x1234_5678, "FPSCR restored from crafted frame");
    assert_eq!(mem.read32(0xE000ED28) & (1 << 18), 0, "no INVPC latched");

    // Phase 2: extended entry, crafted F9 basic pop (S file untouched).
    cpu.regs.control |= 4; // FPCA: thread used the FPU
    mem.write32(0xE000EF34, 1 << 31); // FPCCR.ASPEN (eager, LSPEN=0)
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(cpu.regs.r[14], super::EXC_RETURN_MSP_FP, "extended entry LR");
    let frame2 = 0x20003200;
    for i in 0..4 {
        mem.write32(frame2 + 4 * i as u32, 0xB0 + i as u32);
    }
    mem.write32(frame2 + 16, 0xB12);
    mem.write32(frame2 + 20, 0xB14);
    mem.write32(frame2 + 24, 0x0800_0300);
    mem.write32(frame2 + 28, 0x0100_0000);
    cpu.write_msp(frame2);
    cpu.regs.r[14] = super::EXC_RETURN_MSP;
    assert!(cpu.exception_return(sys, &mut mem, super::EXC_RETURN_MSP, 0x0800_0400));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "crafted F9 return reaches thread");
    assert_eq!(cpu.regs.r[15], 0x0800_0301);
    assert_eq!(cpu.regs.r[13], frame2 + 32, "basic pop advances 32");
    assert_eq!(cpu.regs.r[1], 0xB1);
    assert_eq!(cpu.regs.s[3], 0x5A00_0003, "basic pop leaves the S file alone");
    assert_eq!(mem.read32(0xE000ED28) & (1 << 18), 0, "no INVPC latched");

    // Phase 3: basic entry, crafted ED (PSP + extended) return.
    cpu.regs.control &= !4;
    mem.write32(0xE000EF34, 0); // ASPEN off again: basic entries
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(cpu.regs.r[14], super::EXC_RETURN_MSP, "basic entry LR again");
    let frame3 = 0x20003400;
    for i in 0..4 {
        mem.write32(frame3 + 4 * i as u32, 0xC0 + i as u32);
    }
    mem.write32(frame3 + 16, 0xC12);
    mem.write32(frame3 + 20, 0xC14);
    mem.write32(frame3 + 24, 0x0800_0500);
    mem.write32(frame3 + 28, 0x0100_0000);
    for i in 0..16 {
        mem.write32(frame3 + 32 + 4 * i as u32, 0x6B00_0000 + i as u32);
    }
    mem.write32(frame3 + 96, 0x8765_4321);
    cpu.write_psp(frame3);
    cpu.regs.r[14] = super::EXC_RETURN_PSP_FP;
    assert!(cpu.exception_return(sys, &mut mem, super::EXC_RETURN_PSP_FP, 0x0800_0600));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "crafted ED return reaches thread");
    assert_eq!(cpu.regs.r[15], 0x0800_0501);
    assert_eq!(cpu.regs.r[13], frame3 + 104, "PSP pop advances the live SP");
    assert_eq!(cpu.read_psp(), frame3 + 104, "PSP bank advances with the pop");
    assert_ne!(cpu.regs.control & 2, 0, "CONTROL.SPSEL follows the PSP return");
    assert_eq!(cpu.regs.s[5], 0x6B00_0005);
    assert_eq!(cpu.regs.fpscr, 0x8765_4321);
    assert_eq!(mem.read32(0xE000ED28) & (1 << 18), 0, "no INVPC latched");
}

#[test]
fn tail_chain_handler_sp_at_frame_base() {
    // Tail-chain frame reuse: when A (IRQ0) returns to thread with B
    // (IRQ1, EQUAL priority) pending, silicon tail-chains into B
    // reusing A's frame WITHOUT unstacking: B is entered with SP
    // still AT the frame base, so B's pushes write below the frame
    // and the frame words survive B's return untouched. A handler
    // that preempts (unequal) would stack a fresh frame instead.
    // B records (entry SP, frame pc word, cntA seen) at 0x20001010.
    // Handler blobs are GAS-assembled (snippet in the PX4 lane notes):
    // A: push; cntA++; pend B via ISPR0; pop; bx lr
    // B: r0=sp; push; markers[0]=r0; markers[1]=[r0+24]; markers[2]=cntA;
    //    cntB++; pop; bx lr
    let _g = lock_boot();
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // SP
    w32(&mut img, 0x04, 0x08000101); // reset -> main spin
    w32(&mut img, 0x40, 0x08000111); // IRQ0 -> A @0x110
    w32(&mut img, 0x44, 0x08000141); // IRQ1 -> B @0x140
    w16(&mut img, 0x100, 0xE7FE); // main: b .
    const BLOB: [u8; 96] = [
        0x70, 0xb5, 0x13, 0x4a, 0x13, 0x68, 0x01, 0x33, 0x13, 0x60, 0x12, 0x48, 0x02, 0x21, 0x01, 0x60,
        0xbd, 0xe8, 0x70, 0x40, 0x70, 0x47, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x68, 0x46, 0x70, 0xb5, 0x08, 0x49, 0x08, 0x60, 0x82, 0x69, 0x4a, 0x60, 0x04, 0x4a, 0x12, 0x68,
        0x8a, 0x60, 0x06, 0x4a, 0x13, 0x68, 0x01, 0x33, 0x13, 0x60, 0xbd, 0xe8, 0x70, 0x40, 0x70, 0x47,
        0x00, 0x10, 0x00, 0x20, 0x00, 0xe2, 0x00, 0xe0, 0x10, 0x10, 0x00, 0x20, 0x04, 0x10, 0x00, 0x20,
    ];
    img[0x110..0x110 + BLOB.len()].copy_from_slice(&BLOB);
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x3); // ISER0: IRQ0+IRQ1
    mem.write32(0xE000E400, 0x0000C0C0); // IPR0: A=B=0xC0 (equal group)
    // Thread frame will stack at SP-32 = 0x20001FE0.
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 400);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001000), 1, "A ran once");
    assert_eq!(mem.read32(0x20001004), 1, "B ran once (tail-chained)");
    assert_eq!(mem.read32(0x20001010), 0x20001FE0, "B entered with SP AT A's frame base");
    // Stacked PC is EVEN (r15 & !1 at take; concurrent TF-M lane spelling).
    assert_eq!(mem.read32(0x20001014), 0x08000100, "frame pc word intact at B entry");
    assert_eq!(mem.read32(0x20001018), 1, "B saw cntA=1: ran after A, via chain");
    assert_eq!(mem.read32(0x20001FE0 + 24), 0x08000100, "frame pc word survives B's push/pop");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert_eq!(cpu.regs.r[13], 0x20002000, "thread SP restored");
    assert_eq!(cpu.regs.r[15] & !1, 0x08000100, "thread resumed at main spin");
}

#[test]
fn tail_chain_same_irq_psp_thread_preserves_regs() {
    // Crazyflie cf2 shape (§87 open item): a PSP-thread task is interrupted
    // by IRQ67 (USB); the handler re-pends ITSELF (SOF) and its EXC_RETURN
    // tail-chains into a second invocation. Thread sentinel regs r0-r3/r12
    // (stacked basic frame) and r4/r5 must survive BOTH entries/returns —
    // the guest's word-wise strlen returned -6 after exactly this sequence
    // (core-trace proven), which no faithful return path can produce.
    // Blobs GAS-assembled (.pw-scratch/cfeeprom_hunt/asm/repro.s):
    //   thread: msr psp=0x20001000; msr control=SPSEL; sentinels; b .
    //   handler: flag[0x20001400] gate -> pend IRQ67 via ISPR1; count++;
    //            clobber r0-r3/r12; bx lr
    let _g = lock_boot();
    let mut img = vec![0u8; 0x400];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // MSP
    w32(&mut img, 0x04, 0x08000181); // reset -> thread blob @0x180
    w32(&mut img, 0x40 + 67 * 4, 0x08000203); // IRQ67 -> handler blob @0x202 (blob alignment preserved: pool is pc-relative)
    const BLOB: [u8; 108] = [
        0x10, 0x48, 0x80, 0xf3, 0x09, 0x88, 0x02, 0x20, 0x80, 0xf3, 0x14, 0x88, 0x0e, 0x48, 0x0f, 0x49,
        0x0f, 0x4a, 0x10, 0x4b, 0xdf, 0xf8, 0x40, 0xc0, 0x44, 0x24, 0x55, 0x25, 0xfe, 0xe7, 0x0f, 0x48,
        0x01, 0x68, 0x21, 0xb9, 0x01, 0x21, 0x01, 0x60, 0x0d, 0x4a, 0x08, 0x21, 0x11, 0x60, 0x0d, 0x48,
        0x01, 0x68, 0x01, 0x31, 0x01, 0x60, 0xee, 0x20, 0xee, 0x21, 0xee, 0x22, 0xee, 0x23, 0xdf, 0xf8,
        0x28, 0xc0, 0x70, 0x47, 0x00, 0x10, 0x00, 0x20, 0x01, 0xa0, 0xa0, 0xa0, 0x02, 0xb1, 0xb1, 0xb1,
        0x03, 0xc2, 0xc2, 0xc2, 0x04, 0xd3, 0xd3, 0xd3, 0x05, 0xe4, 0xe4, 0xe4, 0x00, 0x14, 0x00, 0x20,
        0x08, 0xe2, 0x00, 0xe0, 0x04, 0x14, 0x00, 0x20, 0xad, 0xde, 0xad, 0xde,
    ];
    // thread blob = [0..0x1E) + first pool words live inside the 108B block;
    // handler offset inside BLOB = 0x1E. Split copies keep each pc-relative
    // pool consistent (offsets are blob-relative in both placements).
    img[0x180..0x180 + 0x1E].copy_from_slice(&BLOB[0..0x1E]);
    // thread sentinels pool (BLOB[0x44..0x5C]) must follow the thread code:
    img[0x180 + 0x44..0x180 + 0x5C].copy_from_slice(&BLOB[0x44..0x5C]);
    img[0x202..0x202 + (108 - 0x1E)].copy_from_slice(&BLOB[0x1E..]);
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E108, 1 << 3); // ISER2: IRQ67 (bank 2, bit 3)
    cpu.run(sys, &mut mem, 60); // thread: PSP switch + sentinels + spin
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[15] & !1, 0x0800019C, "thread at spin (0x180+0x1C)");
    sys.p.nvic.borrow_mut().set_intr_pending(67);
    cpu.run(sys, &mut mem, 600);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001400), 1, "handler re-pended itself once");
    assert_eq!(mem.read32(0x20001404), 2, "handler ran twice (tail-chained)");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert!(cpu.exc_stack.is_empty(), "exc stack drained");
    assert_eq!(cpu.regs.r[0], 0xA0A0A001, "r0 sentinel survives take+chain+return");
    assert_eq!(cpu.regs.r[1], 0xB1B1B102, "r1 sentinel survives");
    assert_eq!(cpu.regs.r[2], 0xC2C2C203, "r2 sentinel survives");
    assert_eq!(cpu.regs.r[3], 0xD3D3D304, "r3 sentinel survives");
    assert_eq!(cpu.regs.r[12], 0xE4E4E405, "r12 sentinel survives");
    assert_eq!(cpu.regs.r[4], 0x44, "r4 survives (handler never saves it)");
    assert_eq!(cpu.regs.r[5], 0x55, "r5 survives");
    assert_eq!(cpu.regs.control & 2, 2, "CONTROL.SPSEL still PSP");
    assert_eq!(cpu.regs.r[13], 0x20001000, "thread PSP restored");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800019C, "thread resumed at spin");
}

#[test]
fn tail_chain_x6_psp_thread_preserves_regs() {
    // Crazyflie trace shape: IRQ67 tail-chains SIX times inside one
    // strlen (core-trace offsets 21/122/387/587/802/827/963) before the
    // thread resumes with a corrupted length. ×1 chain is proven clean
    // (tail_chain_same_irq_psp_thread_preserves_regs); this pins the
    // repeated-chain + push/pop-handler variant. Handler (GAS blob,
    // repro6.s): push {r4-r11,lr}; count++; while count<7 pend self via
    // ISPR2; clobber r0-r6/r12; pop {r4-r11,pc}.
    let _g = lock_boot();
    let mut img = vec![0u8; 0x400];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000181);
    w32(&mut img, 0x40 + 67 * 4, 0x08000203);
    const BLOB: [u8; 112] = [
        0x12, 0x48, 0x80, 0xf3, 0x09, 0x88, 0x02, 0x20, 0x80, 0xf3, 0x14, 0x88, 0x10, 0x48, 0x11, 0x49,
        0x11, 0x4a, 0x12, 0x4b, 0xdf, 0xf8, 0x48, 0xc0, 0x44, 0x24, 0x55, 0x25, 0xfe, 0xe7, 0x2d, 0xe9,
        0xf0, 0x4f, 0x10, 0x48, 0x01, 0x68, 0x01, 0x31, 0x01, 0x60, 0x07, 0x29, 0x02, 0xd2, 0x0e, 0x4a,
        0x08, 0x21, 0x11, 0x60, 0xee, 0x24, 0xee, 0x25, 0xee, 0x26, 0xee, 0x20, 0xee, 0x21, 0xee, 0x22,
        0xee, 0x23, 0xdf, 0xf8, 0x28, 0xc0, 0xbd, 0xe8, 0xf0, 0x8f, 0x00, 0x00, 0x00, 0x10, 0x00, 0x20,
        0x01, 0xa0, 0xa0, 0xa0, 0x02, 0xb1, 0xb1, 0xb1, 0x03, 0xc2, 0xc2, 0xc2, 0x04, 0xd3, 0xd3, 0xd3,
        0x05, 0xe4, 0xe4, 0xe4, 0x04, 0x14, 0x00, 0x20, 0x08, 0xe2, 0x00, 0xe0, 0xad, 0xde, 0xad, 0xde,
    ];
    img[0x180..0x180 + 0x1E].copy_from_slice(&BLOB[0..0x1E]);
    img[0x180 + 0x4C..0x180 + 0x64].copy_from_slice(&BLOB[0x4C..0x64]);
    img[0x202..0x202 + (BLOB.len() - 0x1E)].copy_from_slice(&BLOB[0x1E..]);
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E108, 1 << 3);
    cpu.run(sys, &mut mem, 60);
    no_fault(&cpu, &mem);
    sys.p.nvic.borrow_mut().set_intr_pending(67);
    cpu.run(sys, &mut mem, 2000);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001404), 7, "handler ran 7x (1 take + 6 chains)");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert!(cpu.exc_stack.is_empty(), "exc stack drained");
    assert_eq!(cpu.regs.r[0], 0xA0A0A001, "r0 sentinel survives x6 chain");
    assert_eq!(cpu.regs.r[1], 0xB1B1B102, "r1 sentinel survives");
    assert_eq!(cpu.regs.r[2], 0xC2C2C203, "r2 sentinel survives");
    assert_eq!(cpu.regs.r[3], 0xD3D3D304, "r3 sentinel survives");
    assert_eq!(cpu.regs.r[12], 0xE4E4E405, "r12 sentinel survives");
    assert_eq!(cpu.regs.r[4], 0x44, "r4 survives");
    assert_eq!(cpu.regs.r[5], 0x55, "r5 survives");
    assert_eq!(cpu.regs.control & 2, 2, "CONTROL.SPSEL still PSP");
    assert_eq!(cpu.regs.r[13], 0x20001000, "thread PSP restored");
}

#[test]
fn exception_return_restores_ge_flags() {
    // Crazyflie cf2 root cause: word-wise strlen computes UADD8 (sets
    // GE[19:16]) -> IRQ -> SEL consumes GE. The USB handler's thousands
    // of instructions destroy GE; exception return must restore it from
    // the stacked xPSR (APSR includes GE). The restore mask was
    // 0xF8000000 (NZCVQ only), dropping GE -> SEL picked handler-stale
    // bytes -> strlen returned -6 -> len=-1 CRC march (core-trace
    // proven: take between uadd8 @0x0800462e and sel @0x08004632).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x1); // ISER0: IRQ0
    cpu.regs.xpsr |= 0xF0000; // GE = 0b1111 (as after uadd8 carry lanes)
    cpu.take_exception(sys, &mut mem, 0);
    // Handler ran its own parallel arithmetic: GE now 0.
    cpu.regs.xpsr &= !0xF0000;
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert_eq!(
        cpu.regs.xpsr & 0xF0000,
        0xF0000,
        "GE[19:16] restored from stacked xPSR across exception return"
    );
}

#[test]
fn shcsr_active_bits_track_handlers() {
    // SHCSR active bits set on entry, clear on return (PendSV bit 10 here).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    assert_eq!(mem.read32(0xE000ED24) & (1 << 10), 0, "PENDSVACT reset clear");
    cpu.take_exception(sys, &mut mem, -2);
    assert_ne!(mem.read32(0xE000ED24) & (1 << 10), 0, "PENDSVACT set on entry");
    // Guest-written SHCSR bits elsewhere survive the RMW.
    mem.write32(0xE000ED24, mem.read32(0xE000ED24) | (1 << 16));
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    let shcsr = mem.read32(0xE000ED24);
    assert_eq!(shcsr & (1 << 10), 0, "PENDSVACT clear on return");
    assert_ne!(shcsr & (1 << 16), 0, "MEMFAULTENA preserved");
}

#[test]
fn icsr_vectactive_and_set_clear() {
    // ICSR low bits show the live exception; taking PendSV clears a stored
    // PENDSVSET bit instead of going stale.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    assert_eq!(mem.read32(0xE000ED04) & 0x1FF, 0, "thread VECTACTIVE=0");
    cpu.take_exception(sys, &mut mem, -2);
    assert_eq!(mem.read32(0xE000ED04) & 0x1FF, 14, "VECTACTIVE=PendSV");
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    assert_eq!(mem.read32(0xE000ED04) & 0x1FF, 0, "back to thread");
    // Stored SET bit clears on activation (was stale-forever before).
    mem.write32(0xE000ED04, 1 << 28); // PENDSVSET via ICSR
    assert_ne!(mem.read32(0xE000ED04) & (1 << 28), 0, "SET bit stored");
    cpu.take_exception(sys, &mut mem, -2);
    assert_eq!(mem.read32(0xE000ED04) & (1 << 28), 0, "SET cleared by take");
}

/// Program one MPU SRAM region + enable (PRIVDEFENA for background).
fn mpu_sram_test_setup(mem: &mut FlatMemory) {
    mem.write32(0xE000ED98, 1);
    mem.write32(0xE000ED9C, 0x20000011); // R1: SRAM 128KB base
    mem.write32(0xE000EDA0, 0x01000021); // RW-priv, XN clear (snippets run from SRAM)
    mem.write32(0xE000ED24, mem.read32(0xE000ED24) | (1 << 16)); // MEMFAULTENA
    mem.write32(0xE000ED94, 0x5); // ENABLE|PRIVDEFENA
}

#[test]
fn ldrt_probes_as_unprivileged() {
    // GAS tform.s: ldrt r2,[r5,#4] = F855 2E04 (op2[11:8]==0xE). From a
    // privileged handler, LDRT into a priv-only region must fault
    // (DACCVIOL + MMFAR, escalated past equal-priority MemManage to a
    // taken HardFault); plain LDR to the same address passes; LDRT into
    // a FULL region passes with the right value.
    let _g = lock_boot();
    // Phase A: denied (escalates: MemManage prio 0 can't preempt prio 0).
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0x20000100, 0xA5A5A5A5);
    mpu_sram_test_setup(&mut mem);
    cpu.take_exception(sys, &mut mem, 0);
    mem.write16(0x20002000, 0xF855);
    mem.write16(0x20002002, 0x2E04); // ldrt r2,[r5,#4]
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[5] = 0x200000FC; // +#4 -> 0x20000100
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0xE000ED28) & 0x82, 0x82, "DACCVIOL+MMARVALID");
    assert_eq!(mem.read32(0xE000ED34), 0x20000100, "MMFAR is the probe");
    assert_eq!(cpu.ipsr, 3, "escalated to taken HardFault");

    // Phase B: privileged LDR to the same address passes in-handler.
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0x20000100, 0xA5A5A5A5);
    mpu_sram_test_setup(&mut mem);
    cpu.take_exception(sys, &mut mem, 0);
    mem.write16(0x20002000, 0xF8D5);
    mem.write16(0x20002002, 0x2004); // ldr.w r2,[r5,#4] (priv, GAS tform)
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[5] = 0x200000FC; // +#4 -> 0x20000100
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 4);
    no_fault(&cpu, &mem);
assert_eq!(cpu.regs.r[2], 0xA5A5A5A5, "privileged load passes");
    assert_eq!(cpu.ipsr, 16, "no fault taken");

    // Phase C: LDRT into a FULL region passes with the value.
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0x20001200, 0x11223344);
    mpu_sram_test_setup(&mut mem);
    mem.write32(0xE000ED98, 3);
    mem.write32(0xE000ED9C, 0x20001003); // R3: scratch 1KB base
    mem.write32(0xE000EDA0, 0x13000013); // FULL access
    cpu.take_exception(sys, &mut mem, 0);
    mem.write16(0x20002000, 0xF855);
    mem.write16(0x20002002, 0x2E04); // ldrt r2,[r5,#4]
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[5] = 0x200011FC; // +#4 -> 0x20001200
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 4);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[2], 0x11223344, "unpriv load from FULL region");
    assert_eq!(cpu.ipsr, 16, "no fault taken");
}

#[test]
fn unalign_trp_traps_odd_access() {
    // CCR.UNALIGN_TRP=1: odd halfword access takes UsageFault (UNALIGNED
    // sticky) via vector A; trap clear reads through fine. ldrh.w r2,[r5,#1]
    // is F8B5 2001 (GAS tform probe).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 18); // USGFAULTENA
    mem.write16(0x20002000, 0xF8B5);
    mem.write16(0x20002002, 0x2001); // ldrh.w r2,[r5,#1]
    mem.write16(0x20002004, 0xE7FE);
    mem.write16(0x20000101, 0xBEEF); // halfword straddling .101/.102
    cpu.regs.r[5] = 0x20000100;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 4); // trap clear: odd access reads through
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[2], 0xBEEF, "trap clear: odd access reads through");
    mem.write32(0xE000ED14, 0x208); // keep STKALIGN, add UNALIGN_TRP
    cpu.regs.r[15] = 0x20002001;
    // ldrh.w + 5 handler insns exactly (precise return re-faults).
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "UsageFault handler returned");
    assert_eq!(mem.read32(0x20001000), 1, "UsageFault vector (A) ran");
    assert_ne!(mem.read32(0xE000ED28) & (1 << 24), 0, "UNALIGNED sticky");
}

#[test]
fn div0_trp_traps_zero_divisor() {
    // CCR.DIV_0_TRP=1: sdiv by zero takes UsageFault (DIVBYZERO sticky);
    // trap clear returns 0. sdiv r0,r1,r2 is FB91 F0F2 (GAS).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 18); // USGFAULTENA
    mem.write16(0x20002000, 0xFB91);
    mem.write16(0x20002002, 0xF0F2); // sdiv r0,r1,r2
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[1] = 100;
    cpu.regs.r[2] = 0;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 4); // trap clear
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0, "divide-by-zero returns 0 by default");
    mem.write32(0xE000ED14, 0x210); // STKALIGN + DIV_0_TRP
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "UsageFault handler returned");
    assert_eq!(mem.read32(0x20001000), 1, "UsageFault vector (A) ran");
    assert_ne!(mem.read32(0xE000ED28) & (1 << 25), 0, "DIVBYZERO sticky");
}

#[test]
fn fpu_fpccr_user_gates_unprivileged() {
    // Unprivileged FPU without FPCCR.USER faults NOCP; with USER=1 the
    // same access works. vmov s0,r0 is EE00 0A10 (existing FPU tests).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED88, 0x00F00000); // CPACR full (guest boot did this)
    mem.write32(0xE000ED24, 1 << 18); // USGFAULTENA
    mem.write16(0x20002000, 0xF380);
    mem.write16(0x20002002, 0x8814); // msr control,r0 (drop privilege next)
    mem.write16(0x20002004, 0xEE00);
    mem.write16(0x20002006, 0x0A10); // vmov s0,r0
    mem.write16(0x20002008, 0xE7FE);
    cpu.regs.r[0] = 0x11111111;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1); // MSR only: now unprivileged
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.control & 1, 1, "dropped to unprivileged");
    cpu.run(sys, &mut mem, 8); // vmov faults NOCP (USER=0)
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001000), 1, "UsageFault vector (A) ran");
    assert_ne!(mem.read32(0xE000ED28) & 0x00080000, 0, "NOCP sticky");
    mem.write32(0xE000EF34, mem.read32(0xE000EF34) | 2); // FPCCR.USER
    cpu.regs.r[0] = 0x11111111; // A clobbered r0; restore the sample
    cpu.regs.r[15] = 0x20002004; // the vmov again, still unprivileged
    cpu.run(sys, &mut mem, 4);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.s[0], 0x11111111, "unpriv FPU works with USER=1");
    assert_eq!(mem.read32(0x20001000), 1, "no second fault");
}

#[test]
fn msr_control_ignores_unprivileged_escalation() {
    // Unprivileged MSR CONTROL cannot clear nPRIV (or flip SPSEL).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    mem.write16(0x20002000, 0xF380);
    mem.write16(0x20002002, 0x8814); // msr control,r0
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[0] = 1;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.control & 1, 1, "privileged drop works");
    assert!(!crate::system::current_privileged(), "context unprivileged");
    cpu.regs.r[0] = 0;
    cpu.run(sys, &mut mem, 1); // unprivileged MSR CONTROL=0: ignored
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.control & 1, 1, "nPRIV sticky from unprivileged");
    assert!(!crate::system::current_privileged(), "still unprivileged");
}

#[test]
fn usersetmpend_gates_unprivileged_pends() {
    // CCR.USERSETMPEND=0: unprivileged ICSR PENDSVSET writes are ignored;
    // with the bit set (or privileged) they pend.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    mem.write16(0x20002000, 0xF380);
    mem.write16(0x20002002, 0x8814); // msr control,r0
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[0] = 1;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 1); // drop to unprivileged (CCR bit1 clear)
    // Unprivileged ICSR write still reaches the model (MPU off here), but
    // the pend itself must be suppressed.
    mem.write32(0xE000ED04, 1 << 28);
    assert!(!sys.p.nvic.borrow().irq_pending(-2), "unpriv pend ignored");
    // Same write privileged pends (control case for the gate).
    cpu.regs.control &= !1;
    crate::system::set_cpu_context(true, false);
    mem.write32(0xE000ED04, 1 << 28);
    assert!(sys.p.nvic.borrow().irq_pending(-2), "privileged pend works");
    sys.p.nvic.borrow_mut().clear_pending(-2);
    // With USERSETMPEND set, unprivileged pends work again.
    mem.write32(0xE000ED14, 0x202); // STKALIGN + USERSETMPEND
    cpu.regs.control |= 1;
    crate::system::set_cpu_context(false, false);
    mem.write32(0xE000ED04, 1 << 28);
    assert!(sys.p.nvic.borrow().irq_pending(-2), "USERSETMPEND allows");
}

#[test]
fn busfault_unmapped_data_access() {
    // Wild data read takes BusFault with PRECISERR + BFARVALID + BFAR
    // when BUSFAULTENA is set (vector A), else escalates to HardFault
    // (vector B). ldr r0,[r1,#0] is 0x6808 (GAS). The wild address is
    // 0x30000000, NOT 0: address 0 is the boot flash alias (mapped
    // since the Flipper VTOR=0 fix — a null deref reads vector[0] on
    // silicon booting from user flash, it does not fault).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 17); // SHCSR.BUSFAULTENA
    mem.write16(0x20002000, 0x6808); // ldr r0,[r1,#0]
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[1] = 0x3000_0000;
    cpu.regs.r[15] = 0x20002001;
    // Budget ends exactly at the handler's bx lr (ldr + 5 handler insns):
    // precise stacking means a returning handler re-executes the faulting
    // ldr and re-faults (silicon), so a longer budget counts 2+.
    cpu.run(sys, &mut mem, 6);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 0, "BusFault handler returned");
    assert_eq!(mem.read32(0x20001000), 1, "BusFault vector (A) ran");
    assert_eq!(mem.read32(0xE000ED28) & 0x8200, 0x8200, "PRECISERR+BFARVALID");
    assert_eq!(mem.read32(0xE000ED38), 0x3000_0000, "BFAR is the wild address");

    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write16(0x20002000, 0x6808);
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[1] = 0x3000_0000;
    cpu.regs.r[15] = 0x20002001;
    // ldr + B's 9 handler insns (see above on precise re-fault budgets).
    cpu.run(sys, &mut mem, 10);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(mem.read32(0x20001004), 1, "escalated HardFault (B) ran");
    assert_eq!(mem.read32(0xE000ED28) & 0x8200, 0x8200, "flags latched anyway");
}

#[test]
fn busfault_unmapped_fetch() {
    // Branching into the void faults the fetch: IBUSERR only — a fetch
    // fault does not write BFAR and does not set BFARVALID (see the
    // rand168 pin below).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 17); // SHCSR.BUSFAULTENA
    mem.write16(0x20002000, 0x4700); // bx r0
    cpu.regs.r[0] = 0x30000001;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(mem.read32(0xE000ED28) & 0x8100, 0x0100, "IBUSERR only, BFARVALID clear");
    assert_eq!(mem.read32(0xE000ED38), 0, "BFAR untouched by a fetch fault");
    // Handler returns into the wild PC and faults again (each round
    // re-latches the same values), so count-at-least-once, not exactly.
    assert!(mem.read32(0x20001000) >= 1, "BusFault vector (A) ran");
}

#[test]
fn precise_fetch_busfault_ibuserr_no_bfarvalid_rand168() {
    // S6 rand168 residue (§169/§174): a fetch-class BusFault latches
    // BFSR.IBUSERR only — BFARVALID stays clear and BFAR is NOT written
    // (ARM Cortex-M3/M4 manual BFSR table: IBUSERR "does not write a
    // fault address to the BFAR"; PRECISERR does. rsemu exec.rs
    // `bus_fault`: Fetch => status BF_IBUSERR, far=None; data =>
    // BF_PRECISERR|BF_BFARVALID, far=Some(addr)). Rand168 shape: BL to
    // unmapped 0x07b808e6 with BUSFAULTENA set — the fetch faults at
    // the loop-top unmapped-pc check (this pin drives the same path
    // via bx r0 to a wild PC). Pre-fix ours=0x8100 (IBUSERR|BFARVALID,
    // BFAR=wild PC) vs rsemu=0x0100.
    // Spinning BusFault handler (irq_test_image(true) vector A = b .):
    // exactly one fault, no return-and-refault loop to overwrite
    // anything (excludes the second-fault hypothesis). A BFAR
    // sentinel seeded before the fault must survive untouched.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 17); // SHCSR.BUSFAULTENA
    mem.write32(0xE000ED38, 0x0BAD_F00D); // BFAR sentinel
    mem.write16(0x20002000, 0x4700); // bx r0
    cpu.regs.r[0] = 0x3000_0001;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 5, "spinning in BusFault handler");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0110, "handler A spin");
    assert_eq!(mem.read32(0xE000ED28) & 0x8100, 0x0100, "IBUSERR only, BFARVALID clear (rand168)");
    assert_eq!(mem.read32(0xE000ED38), 0x0BAD_F00D, "BFAR untouched by a fetch fault");
}

#[test]
fn fetch_default_xn_space_memmanage_not_busfault_s6f1() {
    // S6 §227 class F (rand019/062): BX to a wild ODD target in
    // default-XN space (0xEDF9808C / 0xE8D76808, both >= 0xA0000000)
    // with the MPU off. Law: the default memory map is execute-never
    // for the Peripheral (0x40000000-0x5FFFFFFF) and
    // System/Device-above-0xA0000000 spans even with the MPU disabled,
    // and a fetch the default map refuses is a MemManage IACCVIOL,
    // not a BusFault (DDI 0553 `MPUCheck`/`DefaultPermissions`;
    // PM0214 Table 19 "MPU or default memory map mismatch" and
    // §4.4.13 IACCVIOL "even when the MPU is disabled"; rsemu
    // `fetch`: MPU off + `default_xn` => `mpu_fault(Fetch)`).
    // Pre-fix ours took the loop-top unmapped-pc BusFault (CFSR
    // 0x100, handler BF) vs rsemu MemManage (CFSR 0x01).
    // Spinning handlers keep exactly one fault observable; IPSR
    // distinguishes MM (4) from BF (5).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, (1 << 16) | (1 << 17)); // MEMFAULTENA|BUSFAULTENA
    mem.write32(0xE000ED34, 0x0BAD_F00D); // MMFAR sentinel
    mem.write16(0x20002000, 0x4700); // bx r0
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[0] = 0xEDF9_808D; // rand019 shape (odd wild, >= 0xA0000000)
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 4, "MemManage handler (default-map XN fetch)");
    assert_eq!(mem.read32(0xE000ED28) & 0xFF, 0x01, "IACCVIOL only (no MMARVALID)");
    assert_eq!(mem.read32(0xE000ED34), 0x0BAD_F00D, "fetch fault never writes MMFAR");
    assert_eq!(mem.read32(0xE000ED28) & 0x8100, 0, "no IBUSERR latched");
}

#[test]
fn fetch_xn_region_iaccviol_leaves_mmfar_untouched_s6f1() {
    // S6 §227 class F latch half: an IACCVIOL from an XN *region*
    // (MPU on) likewise never writes MMFAR and never sets
    // MMARVALID (PM0214 §4.4.13: "The processor has not written a
    // fault address to the MMAR"; DUI 0553A MMFSR table, same words;
    // rsemu `mpu_fault(Fetch)` => status MM_IACCVIOL, far=None).
    // Pre-fix `raise_memmanage(exec)` latched IACCVIOL|MMARVALID
    // (0x81) + MMFAR=PC.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED98, 1);
    mem.write32(0xE000ED9C, 0x20000011); // R1: SRAM 128KB
    mem.write32(0xE000EDA0, 0x11000021); // RW-priv + XN (bit28), size 16
    mem.write32(0xE000ED24, (1 << 16) | (1 << 17));
    mem.write32(0xE000ED94, 0x5); // ENABLE|PRIVDEFENA (region decides here)
    mem.write32(0xE000ED34, 0x0BAD_F00D); // MMFAR sentinel
    mem.write16(0x20002000, 0x4700); // bx r0 into the XN SRAM region
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[0] = 0x2000_1001;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 4, "MemManage handler (XN region fetch)");
    assert_eq!(mem.read32(0xE000ED28) & 0xFF, 0x01, "IACCVIOL only");
    assert_eq!(mem.read32(0xE000ED34), 0x0BAD_F00D, "MMFAR untouched by fetch fault");
}

#[test]
fn fetch_default_executable_wild_stays_busfault_s6f1() {
    // Negative control for the two pins above: a wild fetch to
    // default-EXECUTABLE space (0x30000000, outside the Peripheral
    // span and below 0xA0000000) with the MPU off is a plain bus
    // fetch refusal: BusFault IBUSERR, BFAR untouched (the rand168
    // law). Guards the default-XN routing from over-firing.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, (1 << 16) | (1 << 17));
    mem.write32(0xE000ED34, 0x0BAD_F00D);
    mem.write32(0xE000ED38, 0x0BAD_F00D);
    mem.write16(0x20002000, 0x4700); // bx r0
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[0] = 0x3000_0001;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 5, "BusFault handler (default map allows fetch; bus refuses)");
    assert_eq!(mem.read32(0xE000ED28) & 0x8100, 0x0100, "IBUSERR only");
    assert_eq!(mem.read32(0xE000ED28) & 0xFF, 0, "no MemManage sticky");
    assert_eq!(mem.read32(0xE000ED34), 0x0BAD_F00D, "MMFAR untouched");
}

#[test]
fn thread_bx_to_exc_return_value_branches_not_returns_s6f1() {
    // S6 §229 class C variant (rand927) + §227 class C family:
    // EXC_RETURN recognition is a HANDLER-mode act (rsemu
    // `bx_write_pc`: `in_handler() && is_magic/target>>24==0xff`;
    // DDI 0403 B1.5.8 exception return). A Thread-mode BX to an
    // 0xFFFFFFxx value is an ordinary BXWritePC branch: odd target
    // fetches there (faulting per the default map -- here MemManage
    // IACCVIOL, >= 0xA0000000), even target faults INVSTATE at the
    // fetch. Pre-fix `branch_k` routed FF targets to
    // `exception_return` regardless of mode: thread BX to
    // 0xFFFFFFFD popped a "frame" (or latched INVPC under v8m)
    // instead of branching.
    let _g = lock_boot();
    // Phase 1: thread BX to odd 0xFFFFFFFD -> fetch fault at target.
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, (1 << 16) | (1 << 17) | (1 << 18));
    mem.write16(0x20002000, 0x4700); // bx r0
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[0] = 0xFFFF_FFFD;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 4, "fetch at the branch target faults MemManage (default XN)");
    assert_eq!(mem.read32(0xE000ED28) & (1 << 18), 0, "no INVPC latch (not a return)");
    assert_eq!(mem.read32(0xE000ED28) & 0xFF, 0x01, "IACCVIOL only");
    // Stacked PC is the branch target (fetch fault), not the BX.
    let sp = cpu.regs.r[13];
    assert_eq!(mem.read32(sp.wrapping_add(24)), 0xFFFF_FFFC, "stacked PC = fetch target");
    assert_eq!(cpu.regs.r[13], 0x2000_1FE0, "one frame pushed (the fetch fault)");

    // Phase 2: thread BX to EVEN 0xE0001000 -> INVSTATE UsageFault.
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, (1 << 16) | (1 << 17) | (1 << 18));
    mem.write16(0x20002000, 0x4700); // bx r0
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[0] = 0xE000_1000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 12);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 6, "UsageFault handler (INVSTATE)");
    assert_eq!(mem.read32(0xE000ED28) & (1 << 17), 1 << 17, "UFSR.INVSTATE latched");
    assert_eq!(mem.read32(0xE000ED28) & (1 << 18), 0, "no INVPC latch");
}

#[test]
fn precise_busfault_load_stacks_faulting_pc_and_preserves_rd() {
    // S6 class 2: a precise data fault stacks the FAULTING instruction
    // and leaves Rd untouched (rsemu boundary; DDI0553). Pre-fix the
    // deferred dummy completed the load (r0=0) and the frame stacked
    // the NEXT pc. Spinning BF handler (A) keeps the frame observable.
    // ldr r0,[r1,#0] = 0x6808 (GAS); r1 wild, r0 sentinel.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 17); // SHCSR.BUSFAULTENA
    mem.write16(0x20002000, 0x6808);
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[0] = 0x1234_5678;
    cpu.regs.r[1] = 0x3000_0000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 8);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 5, "BusFault handler active");
    assert_eq!(cpu.regs.r[0], 0x1234_5678, "Rd preserved on precise load fault");
    let sp = cpu.regs.r[13];
    assert_eq!(mem.read32(sp), 0x1234_5678, "stacked r0 is the pre-load value");
    assert_eq!(mem.read32(sp + 24), 0x20002000, "stacked PC is the faulting ldr");
    assert_ne!(mem.read32(sp + 28) & (1 << 24), 0, "stacked xPSR.T set");
}

#[test]
fn precise_mpu_denied_unaligned_load_no_spurious_unaligned() {
    // S6 class 2 ordering: an MPU-denied unaligned load takes the
    // MemManage fault (escalated to HardFault at prio 0) with NO
    // UFSR.UNALIGNED latch, stacks the faulting PC, and preserves Rd.
    // Region1 = SRAM 128KB FULL+X (AP011 RASR bits[26:24], size16);
    // region2 (higher wins) = 1KB AP000 no-access over 0x20000100.
    // ldrh.w r2,[r5,#1] (F8B5 2001) at 0x20000101 is denied and odd,
    // with UNALIGN_TRP set. Code runs privileged from SRAM region1.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, (1 << 16) | (1 << 18)); // MEMFAULTENA|USGFAULTENA
    mem.write32(0xE000ED98, 1);
    mem.write32(0xE000ED9C, 0x2000_0011);
    mem.write32(0xE000EDA0, 0x0300_0021);
    mem.write32(0xE000ED98, 2);
    mem.write32(0xE000ED9C, 0x2000_0112);
    mem.write32(0xE000EDA0, 0x0000_0013);
    mem.write32(0xE000ED94, 0x5); // ENABLE|PRIVDEFENA
    mem.write32(0xE000ED14, 0x208); // STKALIGN + UNALIGN_TRP
    mem.write16(0x20002000, 0xF8B5);
    mem.write16(0x20002002, 0x2001); // ldrh.w r2,[r5,#1]
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[2] = 0xABCD_EF01;
    cpu.regs.r[5] = 0x2000_0100;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 8);
    no_fault(&cpu, &mem);
    let cfsr = mem.read32(0xE000ED28);
    assert_eq!(cfsr & 0x82, 0x82, "DACCVIOL+MMARVALID latched: {cfsr:#010x}");
    assert_eq!(cfsr & (1 << 24), 0, "no spurious UNALIGNED beside MemManage: {cfsr:#010x}");
    assert_eq!(cpu.regs.r[2], 0xABCD_EF01, "Rd preserved on precise MPU load fault");
    let sp = cpu.regs.r[13];
    assert_eq!(mem.read32(sp + 24), 0x20002000, "stacked PC is the faulting ldrh.w");
    assert_eq!(mem.read32(sp + 8), 0xABCD_EF01, "stacked r2 is the pre-load value");
}

#[test]
fn acqrel_align_stacks_faulting_pc() {
    // S6 class 2 (synchronous arm): unaligned LDAEX stacks the faulting
    // instruction, not pc+4. LDAEX r0,[r1] = E8D1 0FAF (rsemu pin shape);
    // USG handler bump+spins, frame at MSP-32 = 0x20001FE0.
    let _g = lock_boot();
    let main: [u16; 3] = [0xE8D1, 0x0FAF, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[1] = 0x2000_1002;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "unaligned LDAEX did not take UsageFault");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 24), 0, "UFSR.UNALIGNED not latched");
    assert_eq!(mem.read32(0x20001FE0 + 24), 0x0800_0100, "stacked PC is the faulting LDAEX");
}

#[test]
fn ldmia_partial_bind_on_busfault() {
    // S6 class-2 multi-load partials (rsemu `correct_block_load`, DDI
    // 0403E.b B1.5.10): registers loaded before the faulting element
    // stay bound, the faulting/later registers keep their pre-load
    // values, and the base is restored (no writeback). ldmia.w
    // r0!,{r1,r2,r3} = E8B0 000E (GAS); list straddles the RAM top
    // (word0 ok @0x2001FFFC, word1 unmapped) → BusFault, spinning A.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 17); // BUSFAULTENA
    mem.write16(0x20002000, 0xE8B0);
    mem.write16(0x20002002, 0x000E);
    mem.write16(0x20002004, 0xE7FE);
    mem.write32(0x2001FFFC, 0x1111_2222);
    cpu.regs.r[0] = 0x2001_FFFC;
    cpu.regs.r[1] = 0xAAAA_0001;
    cpu.regs.r[2] = 0xBBBB_0002;
    cpu.regs.r[3] = 0xCCCC_0003;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 8);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 5, "BusFault handler active");
    assert_eq!(cpu.regs.r[1], 0x1111_2222, "element before fault stays bound");
    assert_eq!(cpu.regs.r[2], 0xBBBB_0002, "faulting element Rd preserved");
    assert_eq!(cpu.regs.r[3], 0xCCCC_0003, "element after fault untouched");
    assert_eq!(cpu.regs.r[0], 0x2001_FFFC, "base restored (no writeback on fault)");
    assert_eq!(mem.read32(cpu.regs.r[13] + 24), 0x20002000, "stacked PC is the ldmia");
}

#[test]
fn pop16_partial_bind_on_busfault() {
    // pop {r4,r5,r6} = BC70 (GAS); stack straddles the RAM top: r4
    // binds, r5 faults, r6/SP untouched (B1.5.10 partial bind).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 17);
    mem.write16(0x20002000, 0xBC70);
    mem.write16(0x20002002, 0xE7FE);
    mem.write32(0x2001FFFC, 0x3333_4444);
    cpu.regs.r[4] = 0xAAAA_0004;
    cpu.regs.r[5] = 0xBBBB_0005;
    cpu.regs.r[6] = 0xCCCC_0006;
    cpu.regs.r[13] = 0x2001_FFFC;
    cpu.regs.msp = 0x2001_FFFC;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 8);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.r[4], 0x3333_4444, "popped before fault stays bound");
    assert_eq!(cpu.regs.r[5], 0xBBBB_0005, "faulting pop Rd preserved");
    assert_eq!(cpu.regs.r[6], 0xCCCC_0006, "later pop Rd untouched");
    // SP restored to the pre-pop value before stacking: frame base =
    // align8(0x2001FFFC-32) = 0x2001FFD8 (STKALIGN pad word below the
    // basic frame, stacked PC at base+4+24). A completed pop would
    // frame from 0x20020008 instead.
    assert_eq!(cpu.regs.r[13], 0x2001_FFD8, "frame from restored SP (no pop writeback)");
    assert_eq!(mem.read32(cpu.regs.r[13] + 24), 0x20002000, "stacked PC is the pop");
}

#[test]
fn ldrd_second_word_fault_binds_first_only() {
    // ldrd r1,r2,[r3] = E9D3 1200 (GAS); word0 ok, word1 unmapped:
    // Rt bound, Rt2 preserved, base untouched.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 17);
    mem.write16(0x20002000, 0xE9D3);
    mem.write16(0x20002002, 0x1200);
    mem.write16(0x20002004, 0xE7FE);
    mem.write32(0x2001FFFC, 0xCAFE_0001);
    cpu.regs.r[1] = 0xAAAA_0001;
    cpu.regs.r[2] = 0xBBBB_0002;
    cpu.regs.r[3] = 0x2001_FFFC;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 8);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.r[1], 0xCAFE_0001, "first word binds");
    assert_eq!(cpu.regs.r[2], 0xBBBB_0002, "second word Rd preserved");
    assert_eq!(cpu.regs.r[3], 0x2001_FFFC, "base untouched");
}

#[test]
fn pushw_partial_store_aborts_and_restores_sp() {
    // push.w {r4-r11,lr} = E92D 4FF0 (GAS, STMDB sp!): r4's store at
    // sp-36 is MPU-denied by an isolated subregion (region2 32B at
    // 0x20000FC0, SRD enables only sub7 [0x20000FDC,0x20000FE0));
    // abort must restore SP before stacking, commit nothing after the
    // fault, and stack the push.w PC. Region1 (helper) keeps the
    // 128KB SRAM RW-priv incl. the frame footprint [sp-32,sp).
    // MemManage handler (A) spins here.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0x20000FDC, 0xDEAD_0000); // sentinel in r4's slot (pre-MPU)
    mpu_sram_test_setup(&mut mem);
    mem.write32(0xE000ED98, 2);
    mem.write32(0xE000ED9C, 0x2000_0FD2); // R2: 32B @0x20000FC0 + VALID | region
    mem.write32(0xE000EDA0, 0x1000_F709); // XN, SRD=0xF7 (only sub7 denied), size32, EN
    mem.write16(0x20002000, 0xE92D);
    mem.write16(0x20002002, 0x4FF0);
    mem.write16(0x20002004, 0xE7FE);
    cpu.regs.r[4] = 0x4444_4444;
    cpu.regs.r[5] = 0x5555_5555;
    cpu.regs.r[13] = 0x2000_1000;
    cpu.regs.msp = 0x2000_1000;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 8);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.ipsr, 4, "MemManage handler (A) active");
    assert_eq!(mem.read32(0xE000ED28) & 0x82, 0x82, "DACCVIOL+MMARVALID latched");
    assert_eq!(cpu.regs.r[13], 0x2000_0FE0, "frame from restored SP (no push writeback)");
    assert_eq!(mem.read32(cpu.regs.r[13] + 24), 0x20002000, "stacked PC is the push.w");
    // r5's slot (0x20000FE0, first word of the frame) holds stacked r0
    // (=0), NOT the committed sentinel — the abort stopped the push.
    assert_eq!(mem.read32(0x20000FE0), 0, "no store after the faulting element");
}

#[test]
fn vldmia_partial_bind_on_busfault() {
    // vldmia r0,{s0-s3} = EC90 0A04 (GAS, fpv4-sp): s0 binds, s1
    // faults (straddle), s2/s3 preserved. CPACR enabled like the
    // other FPU snippets; BusFault handler A spins.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(true));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED88, 0x00F0_0000); // CPACR CP10/11 full
    mem.write32(0xE000ED24, 1 << 17);
    mem.write16(0x20002000, 0xEC90);
    mem.write16(0x20002002, 0x0A04);
    mem.write16(0x20002004, 0xE7FE);
    mem.write32(0x2001FFFC, 0x3F80_0000);
    cpu.regs.s[0] = 0xAAAA_0000;
    cpu.regs.s[1] = 0xBBBB_0001;
    cpu.regs.s[2] = 0xCCCC_0002;
    cpu.regs.s[3] = 0xDDDD_0003;
    cpu.regs.r[0] = 0x2001_FFFC;
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 8);
    assert!(cpu.fault.is_none(), "cpu faulted: {:?}", cpu.fault);
    assert_eq!(cpu.regs.s[0], 0x3F80_0000, "element before fault binds");
    assert_eq!(cpu.regs.s[1], 0xBBBB_0001, "faulting element preserved");
    assert_eq!(cpu.regs.s[2], 0xCCCC_0002, "later element untouched");
    assert_eq!(cpu.regs.s[3], 0xDDDD_0003, "later element untouched");
}

#[test]
fn nonbasethrdena_zero_faults_nested_thread_return() {
    // ARM pseudocode (ExceptionReturn): a return to Thread while another
    // exception is still active faults INVPC only when
    // CCR.NONBASETHRDENA == 0. (This replaces a pin that asserted the
    // inverted polarity plus a fabricated BASEPRI-boost condition —
    // neither exists in the pseudocode.)
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 18); // USGFAULTENA
    mem.write32(0xE000ED14, 0x200); // CCR: STKALIGN only (bit0 = 0)
    cpu.take_exception(sys, &mut mem, 0); // A
    cpu.take_exception(sys, &mut mem, 1); // B nested inside A
    cpu.regs.r[15] = 0x08000100; // park PC at the main spin (aborted return)
    assert!(cpu.exception_return(sys, &mut mem, super::EXC_RETURN_MSP, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    cpu.run(sys, &mut mem, 8); // through B's counter store (its 8th insn)
    no_fault(&cpu, &mem);
    // UsageFault at the same priority as still-active A cannot preempt:
    // silicon escalates to HardFault (vector 3 -> B handler, counter
    // 0x20001004), exactly like the pseudocode's escalation rule.
    assert_eq!(mem.read32(0x20001004), 1, "HardFault vector (B) ran via escalation");
    assert_eq!(cpu.ipsr, 3, "escalated into HardFault");
    assert_ne!(mem.read32(0xE000ED28) & (1 << 18), 0, "INVPC sticky (CFSR bit 18)");
    assert_eq!(cpu.dbg_invpc_path, 2, "nested-thread-return path");
    assert_eq!(cpu.dbg_invpc_depth, 1, "one outer entry remained");
    assert_eq!(cpu.dbg_invpc_outer, 16, "outer = irq0 (+16)");
}

#[test]
fn nonbasethrdena_one_allows_nested_thread_return() {
    // NONBASETHRDENA=1: thread mode may be entered from any level by the
    // controlled return value — the nested thread return succeeds and
    // the abandoned outer entries are dropped.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 18); // USGFAULTENA
    mem.write32(0xE000ED14, 0x201); // CCR: STKALIGN + NONBASETHRDENA
    cpu.take_exception(sys, &mut mem, 0); // A
    cpu.take_exception(sys, &mut mem, 1); // B nested inside A
    assert!(cpu.exception_return(sys, &mut mem, super::EXC_RETURN_MSP, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0xE000ED28) & (1 << 18), 0, "no INVPC with the bit set");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert_eq!(cpu.exc_depth(), 0, "abandoned outer entries dropped");
}

#[test]
fn nonbasethrdena_one_allows_boosted_thread_return() {
    // The pseudocode has no BASEPRI/PRIMASK boost condition on thread
    // return: with NONBASETHRDENA=1 a boosted return at base depth
    // succeeds (thread BASEPRI masking is the feature's purpose).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 18); // USGFAULTENA
    mem.write32(0xE000ED14, 0x201); // CCR: STKALIGN + NONBASETHRDENA
    cpu.regs.basepri = 0x50; // boosted
    cpu.take_exception(sys, &mut mem, 0);
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0xE000ED28) & (1 << 18), 0, "no INVPC for a boosted return");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
}

#[test]
fn tail_chain_crafted_return_uses_frame_stack() {
    // A taken from a PSP thread (recorded take stack = PSP) returns
    // through a CRAFTED MSP EXC_RETURN (a context switch loaded the
    // next task's F9) with IRQ1 ready: tail-chaining must name the
    // frame's stack (MSP, from the return's own SPSEL), not the
    // recorded take stack. Pre-fix the chained LR was FD (PSP) and the
    // chained handler would save against the outgoing task's stack.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x3);
    mem.write32(0xE000E400, 0x000040C0);
    cpu.regs.control |= 2;
    cpu.regs.psp = 0x20001400;
    cpu.regs.r[13] = 0x20001400;
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(cpu.regs.r[14], super::EXC_RETURN_PSP, "take from PSP thread");
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    assert!(cpu.exception_return(sys, &mut mem, super::EXC_RETURN_MSP, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 17, "chained into B");
    assert_eq!(cpu.regs.r[14], super::EXC_RETURN_MSP, "chained LR names the MSP frame returned through");
    assert_eq!(cpu.exc_depth(), 1, "one live entry (pop+push)");
    assert_eq!(cpu.dbg_tail_stack_mismatch, 1, "crafted-stack return counted");
}

#[test]
fn itm_port0_console_gated() {
    // ITM STIM0 writes reach UART output only with TCR.ITMENA + TER[0].
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    let _ = (cpu, sys);
    crate::system::get_uart_output().lock().unwrap().clear();
    mem.write8(0xE0000000, b'Q'); // gated off: dropped
    assert!(!crate::system::get_uart_output().lock().unwrap().contains('Q'));
    mem.write32(0xE0000E80, 1); // TCR.ITMENA
    mem.write32(0xE0000E00, 1); // TER[0]
    assert_ne!(mem.read32(0xE0000000) & 1, 0, "STIM0 reads ready when on");
    mem.write8(0xE0000000, b'A');
    mem.write8(0xE0000000, b'B');
    let out = crate::system::get_uart_output().lock().unwrap().clone();
    assert!(out.contains('A') && out.contains('B'), "console got {}", out);
}

#[test]
fn dwt_exccnt_counts_takes() {
    // EXCCNT ticks once per taken exception while DEMCR.TRCENA is set.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    cpu.take_exception(sys, &mut mem, 0);
    assert_eq!(mem.read32(0xE000100C), 0, "frozen without TRCENA");
    mem.write32(0xE000EDFC, 1 << 24); // DEMCR.TRCENA
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    cpu.take_exception(sys, &mut mem, 1);
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    cpu.take_exception(sys, &mut mem, 1);
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, cpu.regs.r[15] & !1));
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0xE000100C), 2, "two TRCENA-gated takes counted");
}

#[test]
fn unaligned_device_faults_without_trap() {
    // MPU Device region (TEX=0,C=0,B=1), TRP clear: an odd halfword access
    // still faults (the one observable memory-type rule). strh.w r2,[r5,#1]
    // is F8A5 2001 (GAS: T2 imm12 class, like ldrh.w F8B5 2001).
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, 1 << 18); // USGFAULTENA
    mem.write32(0xE000ED98, 4);
    mem.write32(0xE000ED9C, 0x20002004); // R4: 32B @0x20002000
    mem.write32(0xE000EDA0, 0x03010009); // FULL, TEX=0,C=0,B=1 Device
    mem.write32(0xE000ED94, 0x5); // ENABLE|PRIVDEFENA
    mem.write16(0x20002100, 0xF8A5);
    mem.write16(0x20002102, 0x2001); // strh.w r2,[r5,#1]
    mem.write16(0x20002104, 0xE7FE);
    cpu.regs.r[5] = 0x20002000;
    cpu.regs.r[2] = 0xBE;
    cpu.regs.r[15] = 0x20002101;
    // strh.w + 5 handler insns exactly (precise return re-faults).
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "UsageFault handler returned");
    assert_eq!(mem.read32(0x20001000), 1, "UsageFault vector (A) ran");
    assert_ne!(mem.read32(0xE000ED28) & (1 << 24), 0, "UNALIGNED sticky");
}

// §157 AE3 shape at the WasmCpu seam: emulator.js applies CPU1's profile
// (set_v8m/set_tz/set_secure_only) BEFORE cpu2_set_pc_sp creates CPU2.
// CPU2 creation constructs a second Cpu (whose `new` clears the
// process-global mode latches as fresh-instance hygiene); that must not
// strip CPU1's live profile — every model path (MPU PMSAv8 decode, CCR/
// TYPE composition, is_device) reads the global latch, not the Cpu field.
#[test]
fn cpu2_creation_preserves_cpu1_v8m_latch() {
    let _g = lock_boot();
    let sys = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys);
    crate::system::get_uart_output().lock().unwrap().clear();
    crate::system::set_current_core(0);
    let mut cpu = crate::WasmCpu::new(0x2003_0000, 0x0800_0101, 0x100000, 0x40000);
    cpu.set_v8m(true);
    cpu.set_tz(true);
    cpu.set_secure_only(true);
    cpu.set_v8m2(true);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    assert!(crate::system::v8m_active(), "cpu2 creation cleared CPU1 v8M latch");
    assert!(crate::system::tz_active(), "cpu2 creation cleared CPU1 TZ latch");
    assert!(crate::system::secure_only_active(), "cpu2 creation cleared CPU1 SecureOnly latch");
    assert!(cpu.get_v8m2(), "cpu2 v8m field lost at creation");
    crate::system::set_v8m_active(false);
    crate::system::set_tz_active(false);
    crate::system::set_secure_only_active(false);
}

// Functional §157 pin: same emulator.js order, then the guest programs a
// PMSAv8 region whose RLAR decodes as v7 Device (TEX=0,C=0,B=1: RLAR
// 0x20010009 — v7 SIZE=4/32B at 0x20000000) and executes an odd STRH.W
// inside it with UNALIGN_TRP=0. Under the live v8m latch MAIR is
// stored-never-interpreted (rsemu v8m.rs; tree mpu.rs is_device), so the
// store completes with no UsageFault. With the latch lost at cpu2
// creation the v7 decode denies it (the AE3 REPL-eval wall).
#[test]
fn v8m_unaligned_in_pmsav8_region_no_fault_after_cpu2_creation() {
    let _g = lock_boot();
    let sys = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys);
    crate::system::get_uart_output().lock().unwrap().clear();
    crate::system::set_current_core(0);
    let mut cpu = crate::WasmCpu::new(0x2003_0000, 0x0800_0101, 0x100000, 0x40000);
    cpu.set_v8m(true);
    cpu.set_v8m2(true);
    cpu.set_deliver_irqs(true);
    // strh.w r2,[r5,#1]; movs r1,#1; str r1,[r6]; b .
    let code: [u16; 5] = [0xF8A5, 0x2001, 0x2101, 0x6031, 0xE7FE];
    cpu.load_firmware(&dual_img(&code, &[]), 0x0800_0000);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    cpu.write32(0xE000_ED24, 1 << 18); // SHCSR.USGFAULTENA
    cpu.write32(0xE000_ED98, 0); // RNR=0
    cpu.write32(0xE000_ED9C, 0x2000_0002); // RBAR0: base 0x20000000, AP01
    cpu.write32(0xE000_EDA0, 0x2001_0009); // RLAR0: limit 0x2001001F, ENABLE
    cpu.write32(0xE000_ED94, 0x5); // CTRL: ENABLE|PRIVDEFENA
    cpu.set_reg(5, 0x2000_0000);
    cpu.set_reg(2, 0xBEEF);
    cpu.set_reg(6, 0x2000_0128);
    cpu.set_pc(0x0800_0100);
    cpu.step(8);
    assert_eq!(cpu.fault_pc(), 0xFFFF_FFFF, "cpu1 loud-faulted");
    assert_eq!(cpu.read32(0x2000_0128), 1, "DONE not reached (unaligned store faulted?)");
    assert_eq!(cpu.read32(0x2000_0000), 0x00BE_EF00, "odd STRH.W bytes missing");
    assert_eq!(cpu.read32(0xE000_ED28) & (1 << 24), 0, "UFSR.UNALIGNED latched");
    crate::system::set_v8m_active(false);
}

#[test]
fn sevonpend_pending_wakes_wfe() {
    // SEVONPEND=1: a masked-but-enabled pending IRQ wakes WFE (no sleep,
    // no take); with the bit clear the same setup sleeps. WFE=BF20.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x2); // ISER0: IRQ1
    mem.write32(0xE000E400, 0x00004000); // IPR: B=0x40
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    cpu.regs.basepri = 0x40; // masks B (group-equal)
    mem.write32(0xE000ED10, 1 << 4); // SCR.SEVONPEND
    mem.write16(0x20002000, 0xBF20); // wfe
    mem.write16(0x20002002, 0xE7FE);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 2);
    no_fault(&cpu, &mem);
    assert!(!cpu.sleeping, "SEVONPEND pending wakes WFE");
    assert_eq!(cpu.regs.r[15] & !1, 0x20002002, "continued past WFE");
    assert_eq!(cpu.ipsr, 0, "masked IRQ not taken");
    mem.write32(0xE000ED10, 0); // SEVONPEND clear
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 2);
    no_fault(&cpu, &mem);
    assert!(cpu.sleeping, "same setup sleeps without SEVONPEND");
}

#[test]
fn stir_pends_and_gates() {
    // STIR write pends the low-9-bit IRQ (taken with ISER); unprivileged
    // writes are ignored without USERSETMPEND; out-of-range ignored; reads 0.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    assert_eq!(mem.read32(0xE000EF00), 0, "STIR reads 0 (WO)");
    mem.write32(0xE000E100, 0x3); // ISER0: IRQ0+IRQ1
    mem.write32(0xE000EF00, 0); // STIR -> IRQ0
    assert!(sys.p.nvic.borrow().irq_pending(0), "STIR pends");
    cpu.run(sys, &mut mem, 12);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001000), 1, "pended IRQ0 ran (A)");
    // Unprivileged without USERSETMPEND: ignored.
    cpu.regs.control |= 1;
    crate::system::set_cpu_context(false, false);
    mem.write32(0xE000EF00, 1);
    assert!(!sys.p.nvic.borrow().irq_pending(1), "unpriv STIR ignored");
    // Same write privileged works (control case).
    cpu.regs.control &= !1;
    crate::system::set_cpu_context(true, false);
    mem.write32(0xE000EF00, 1);
    assert!(sys.p.nvic.borrow().irq_pending(1), "priv STIR pends");
    sys.p.nvic.borrow_mut().clear_pending(1);
    // With USERSETMPEND, unprivileged works again.
    mem.write32(0xE000ED14, 0x202); // STKALIGN + USERSETMPEND
    cpu.regs.control |= 1;
    crate::system::set_cpu_context(false, false);
    mem.write32(0xE000EF00, 1);
    assert!(sys.p.nvic.borrow().irq_pending(1), "USERSETMPEND allows");
    // Out-of-range (>=97) ignored, no panic, nothing pended.
    let before = sys.p.nvic.borrow().pending_bits();
    mem.write32(0xE000EF00, 500);
    assert_eq!(sys.p.nvic.borrow().pending_bits(), before, "range-checked");
}

#[test]
fn dwt_foldcnt_counts_skipped_slots() {
    // ite eq with Z set: moveq executes, movne folds (FOLDCNT+1, zero
    // guest cycles). GAS: cmp=4289 ite=BF0C moveq=2001 movne=2002.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let sys = crate::sys();
    mem.write32(0xE000EDFC, 1 << 24); // DEMCR.TRCENA
    mem.write16(0x20002000, 0x4289); // cmp r1,r1 (Z=1)
    mem.write16(0x20002002, 0xBF0C); // ite eq
    mem.write16(0x20002004, 0x2001); // moveq r0,#1
    mem.write16(0x20002006, 0x2002); // movne r0,#2 (skipped)
    mem.write16(0x20002008, 0xE7FE);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 1, "taken slot executed");
    assert_eq!(mem.read32(0xE0001018), 1, "one folded slot counted");
}

#[test]
fn flash_test_programs_and_erases() {
    // Real flash_test.bin through program + sector-erase + re-erase. Program
    // stores land with NOR 1->0 semantics while PG is set (mem.rs gate);
    // the erase fill + BSY/EOP completion is the JS flash driver's role,
    // played natively here (take_flash_erase -> fill_flash_erase ->
    // flash_erase_applied), mirroring emulator.js wProcessFlash.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/flash_test/flash_test.bin"));
    let sys = crate::sys();
    let mut uart = String::new();
    for _ in 0..4000 {
        cpu.run(sys, &mut mem, 50_000);
        no_fault(&cpu, &mem);
        uart.push_str(&crate::system::get_uart_output().lock().unwrap().clone());
        crate::system::get_uart_output().lock().unwrap().clear();
        if let Some((start, len)) = crate::system::take_flash_erase() {
            assert_eq!((start, len), (0x08020000, 0x20000), "sector 5 range");
            mem.fill_flash_erase(start, len);
            sys.flash_erase_applied();
        }
        if uart.contains("FLASH TEST DONE") {
            break;
        }
    }
    assert!(uart.contains("FLASH TEST DONE"), "no done marker: {uart:?}");
    assert!(!uart.contains("FAIL "), "failures: {uart:?}");
}

#[test]
fn mdma_linked_list_core_drain() {
    // MDMA linked list through the real FlatMemory: SWRQ store stages
    // block1 and the core drains it inline; the ISR-read latch queues
    // a descriptor fetch; service_sync_dma reads the descriptor from
    // guest RAM, loads channel regs and copies block2; CTCIF only at
    // the chain end. Then an SWRM=0 channel starts via the harness
    // HW trigger (mdma_trigger) and drains the same way.
    let _g = lock_boot();
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32h743.svd"));
    crate::init_svd_for_test(sys_new);
    let sys = crate::sys();
    // read_range (the descriptor-fetch view) declines under MPU-on /
    // UNALIGN_TRP; a prior firmware test may have left either set.
    crate::system::set_mpu_enabled(false);
    crate::system::set_unalign_trp(false);
    let _ = crate::system::mdma_link_pending();
    let mut mem = FlatMemory::new(0x100000, 0x20000);
    let (src1, dst1) = (0x2000_1000u32, 0x2000_2000u32);
    let (src2, dst2) = (0x2000_1100u32, 0x2000_2100u32);
    for i in 0..2u32 {
        mem.write32(src1 + i * 4, 0xA0A0_0000 + i);
        mem.write32(src2 + i * 4, 0xB0B0_0000 + i);
    }
    // Descriptor in guest RAM: block2 src2->dst2, 8B, LAR=0, SWRM=1.
    let desc_addr = 0x2000_3000u32;
    let words: [u32; 9] = [1 << 30, 7, src2, dst2, 0, 0, 0, 0, 0];
    let mut bytes = [0u8; 36];
    for i in 0..9 {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&words[i].to_le_bytes());
    }
    assert!(mem.write_range(desc_addr, &bytes), "descriptor lands in RAM");
    let m = 0x5200_0040u32; // MDMA C0
    mem.write32(m + 0x18, src1);
    mem.write32(m + 0x1C, dst1);
    mem.write32(m + 0x10, 1 << 30);
    mem.write32(m + 0x14, 7);
    mem.write32(m + 0x24, desc_addr);
    mem.write32(m + 0x0C, 1 | (1 << 16)); // EN|SWRQ: core drains block1 inline
    assert_eq!(mem.read32(dst1), 0xA0A0_0000, "block1 copied by the core drain");
    assert_eq!(mem.read32(dst1 + 4), 0xA0A0_0001);
    // ISR-read latch: BTIF latched, CTCIF not, fetch queued.
    let isr = mem.read32(m);
    assert_ne!(isr & (1 << 3), 0, "BTIF after block1, isr={isr:#x}");
    assert_eq!(isr & (1 << 1), 0, "no CTCIF mid-chain");
    assert!(crate::system::mdma_link_pending(), "descriptor fetch queued");
    // The drain point the run loop peeks every instruction.
    mem.service_sync_dma();
    assert!(!crate::system::mdma_link_pending(), "fetch drained");
    assert_eq!(mem.read32(dst2), 0xB0B0_0000, "block2 copied after descriptor fetch");
    assert_eq!(mem.read32(dst2 + 4), 0xB0B0_0001);
    assert_eq!(mem.read32(m + 0x18), src2, "SAR loaded from descriptor");
    let isr = mem.read32(m);
    assert_ne!(isr & (1 << 1), 0, "CTCIF at chain end, isr={isr:#x}");
    assert_eq!(mem.read32(m + 0x0C) & 1, 0, "EN cleared at chain end");
    // HW request on a fresh SWRM=0 config (src2 -> dst1: dst1 changes
    // value, so the copy assertion below is not vacuous).
    mem.write32(m + 0x18, src2);
    mem.write32(m + 0x1C, dst1);
    mem.write32(m + 0x10, 0);
    mem.write32(m + 0x14, 3);
    mem.write32(m + 0x24, 0);
    mem.write32(m + 0x0C, 1); // EN only: nothing staged yet
    assert_eq!(sys.pending_dma_count(), 0, "EN alone stages nothing");
    assert!(crate::peripherals::mdma::mdma_trigger(sys, 0), "HW trigger stages");
    mem.service_sync_dma();
    assert_eq!(mem.read32(dst1), 0xB0B0_0000, "HW block copied");
    let isr = mem.read32(m);
    assert_ne!(isr & (1 << 1), 0, "CTCIF after the HW block, isr={isr:#x}");
}

#[test]
fn gpdma_linked_list_core_drain() {
    // GPDMA linked list through the real FlatMemory (MDMA analog
    // mdma_linked_list_core_drain): EN store stages LLI0 and the core
    // drains it inline; the SR-read latch queues a descriptor fetch;
    // service_sync_dma reads the descriptor from guest RAM, loads
    // channel regs (dynamic UB1|USA|UDA|ULL layout) and copies LLI1;
    // EN clears only at the chain end (loaded LLR=0).
    let _g = lock_boot();
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32u585.svd"));
    crate::init_svd_for_test(sys_new);
    let sys = crate::sys();
    // read_range (the descriptor-fetch view) declines under MPU-on /
    // UNALIGN_TRP; a prior firmware test may have left either set.
    crate::system::set_mpu_enabled(false);
    crate::system::set_unalign_trp(false);
    let _ = crate::system::gpdma_link_pending();
    let mut mem = FlatMemory::new(0x200000, 0x80000);
    let (s0, d0, s1, d1) = (0x2000_0100u32, 0x2000_0200u32, 0x2000_0300u32, 0x2000_0400u32);
    for i in 0..2u32 {
        mem.write32(s0 + i * 4, 0xB0B0_0000 + i);
        mem.write32(s1 + i * 4, 0xC0C0_0000 + i);
        mem.write32(d0 + i * 4, 0xEEEE_EEEE);
        mem.write32(d1 + i * 4, 0xEEEE_EEEE);
    }
    // LLI1 descriptor at LBAR+0x1000: BR1=8, SAR=s1, DAR=d1, LLR=0.
    let desc_addr = 0x2000_1000u32;
    let words: [u32; 4] = [8, s1, d1, 0];
    let mut bytes = [0u8; 16];
    for i in 0..4 {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&words[i].to_le_bytes());
    }
    assert!(mem.write_range(desc_addr, &bytes), "descriptor lands in RAM");
    let g = 0x4002_0000u32; // GPDMA1 base; ch0 page at +0x50
    mem.write32(g + 0x90, 2 | (1 << 3) | (2 << 16) | (1 << 19)); // TR1 word/inc
    mem.write32(g + 0x94, 1 << 9); // TR2 SWREQ
    mem.write32(g + 0x98, 8); // BR1 BNDT=8
    mem.write32(g + 0x9C, s0); // SAR
    mem.write32(g + 0xA0, d0); // DAR
    mem.write32(g + 0x50, 0x2000_0000); // LBAR (64K-aligned)
    mem.write32(g + 0xCC, 0x1000 | (1 << 29) | (1 << 28) | (1 << 27) | (1 << 16)); // LLR UB1|USA|UDA|ULL
    mem.write32(g + 0x64, 1 | (1 << 8)); // CR EN|TCIE: core drains LLI0 inline
    assert_eq!(mem.read32(d0), 0xB0B0_0000, "LLI0 copied by the core drain");
    assert_eq!(mem.read32(d0 + 4), 0xB0B0_0001);
    // SR-read latch: TCF set, EN still set, fetch queued.
    let sr = mem.read32(g + 0x60);
    assert_ne!(sr & (1 << 8), 0, "TCF after LLI0, sr={sr:#x}");
    assert!(crate::system::gpdma_link_pending(), "descriptor fetch queued");
    mem.service_sync_dma();
    assert!(!crate::system::gpdma_link_pending(), "fetch drained");
    assert_eq!(mem.read32(d1), 0xC0C0_0000, "LLI1 copied after descriptor fetch");
    assert_eq!(mem.read32(d1 + 4), 0xC0C0_0001);
    let _ = mem.read32(g + 0x60);
    assert_eq!(mem.read32(g + 0x64) & 1, 0, "EN cleared at chain end");
    assert_eq!(mem.read32(g + 0x98), 0, "BNDT=0 at chain end");
    assert_eq!(mem.read32(g + 0x9C), s1 + 8, "SAR loaded from descriptor then advanced");
    let _ = sys;
}

#[test]
fn gpdma_fixed_exchange_2d_core_drain() {
    // Parked-mode bytes-land proof (§199 residuals): fixed-side mem2mem,
    // SBX/DBX/DHX exchange (RM0456 Table 141), and ch12 2D/repeated
    // blocks (SAO/DAO per burst, BRSAO/BRDAO per block) through the real
    // FlatMemory core drain. Fail-pre: EN parked, dst sentinels kept.
    let _g = lock_boot();
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32u585.svd"));
    crate::init_svd_for_test(sys_new);
    let sys = crate::sys();
    crate::system::set_mpu_enabled(false);
    crate::system::set_unalign_trp(false);
    let _ = crate::system::gpdma_link_pending();
    let mut mem = FlatMemory::new(0x200000, 0x80000);
    let g = 0x4002_0000u32; // GPDMA1
    let (s, d) = (0x2000_0100u32, 0x2000_0200u32);
    let ch = |n: u32, rel: u32| g + 0x50 + 0x80 * n + rel;
    // A: fixed source (SINC=0): one word broadcast over 4 dest words.
    mem.write32(s, 0xCAFE_BABE);
    for i in 0..4u32 { mem.write32(d + i * 4, 0xEEEE_EEEE); }
    mem.write32(ch(0, 0x40), 2 | (2 << 16) | (1 << 19)); // TR1 word, SINC=0, word, DINC
    mem.write32(ch(0, 0x44), 1 << 9);
    mem.write32(ch(0, 0x48), 16);
    mem.write32(ch(0, 0x4C), s);
    mem.write32(ch(0, 0x50), d);
    mem.write32(ch(0, 0x14), 1 | (1 << 8));
    for i in 0..4u32 {
        assert_eq!(mem.read32(d + i * 4), 0xCAFE_BABE, "fixed-src word {i} landed");
    }
    let _ = mem.read32(ch(0, 0x10)); // SR latch
    assert_eq!(mem.read32(ch(0, 0x4C)), s, "SAR fixed");
    assert_eq!(mem.read32(ch(0, 0x50)), d + 16, "DAR advanced");
    // B: fixed destination (DINC=0): last source word wins at DAR.
    for i in 0..4u32 { mem.write32(s + i * 4, 0xA0A0_0000 + i); }
    mem.write32(d, 0xEEEE_EEEE);
    mem.write32(d + 4, 0xEEEE_EEEE);
    mem.write32(ch(0, 0x40), 2 | (1 << 3) | (2 << 16)); // SINC=1, DINC=0
    mem.write32(ch(0, 0x48), 16);
    mem.write32(ch(0, 0x4C), s);
    mem.write32(ch(0, 0x50), d);
    mem.write32(ch(0, 0x14), 1 | (1 << 8));
    assert_eq!(mem.read32(d), 0xA0A0_0003, "fixed-dst keeps last beat");
    assert_eq!(mem.read32(d + 4), 0xEEEE_EEEE, "fixed-dst touches only DAR");
    let _ = mem.read32(ch(0, 0x10));
    assert_eq!(mem.read32(ch(0, 0x4C)), s + 16, "SAR advanced");
    assert_eq!(mem.read32(ch(0, 0x50)), d, "DAR fixed");
    // C: exchange modes on word 0x11223344 / 0x55667788 (bytes LE
    // 44 33 22 11). SBX swaps middle bytes; DBX swaps byte pairs;
    // DHX swaps half-words; all three = full byte reverse.
    let cases: [(u32, u32, u32); 4] = [
        (1 << 13, 0x1133_2244, 0x5577_6688),                    // SBX
        (1 << 26, 0x2211_4433, 0x6655_8877),                    // DBX
        (1 << 27, 0x3344_1122, 0x7788_5566),                    // DHX
        ((1 << 13) | (1 << 26) | (1 << 27), 0x4422_3311, 0x8866_7755), // all
    ];
    for (xbits, w0, w1) in cases {
        mem.write32(s, 0x1122_3344);
        mem.write32(s + 4, 0x5566_7788);
        mem.write32(d, 0xEEEE_EEEE);
        mem.write32(d + 4, 0xEEEE_EEEE);
        mem.write32(ch(0, 0x40), 2 | (1 << 3) | xbits | (2 << 16) | (1 << 19));
        mem.write32(ch(0, 0x44), 1 << 9);
        mem.write32(ch(0, 0x48), 8);
        mem.write32(ch(0, 0x4C), s);
        mem.write32(ch(0, 0x50), d);
        mem.write32(ch(0, 0x14), 1 | (1 << 8));
        assert_eq!(mem.read32(d), w0, "exchange {xbits:#x} word0");
        assert_eq!(mem.read32(d + 4), w1, "exchange {xbits:#x} word1");
        let _ = mem.read32(ch(0, 0x10)); // SR latch: EN clears for reprogram
    }
    // D: 2D repeated block on ch12 (BRC=1): block = 2 words via one
    // 8-byte source burst; dest bursts are 1 word with DAO=8 jumps;
    // BRSAO=0x20 / BRDAO=0x40 jumps between blocks (RM0456 §17.8.16-17).
    let c12 = |rel: u32| ch(12, rel);
    let (s2, d2) = (0x2000_2000u32, 0x2000_3000u32);
    mem.write32(s2, 0xA0A0_0000);
    mem.write32(s2 + 4, 0xA0A0_0001);
    // Block 1 starts at SRC + BNDT + BRSAO (BRSAO is additional on
    // top of the normal within-block advance, §17.8.17).
    mem.write32(s2 + 0x28, 0xA0A0_0002);
    mem.write32(s2 + 0x2C, 0xA0A0_0003);
    for i in 0..40u32 { mem.write32(d2 + i * 4, 0xEEEE_EEEE); }
    mem.write32(c12(0x40), 2 | (1 << 3) | (1 << 4) | (2 << 16) | (1 << 19)); // SBL_1=1
    mem.write32(c12(0x44), 1 << 9);
    mem.write32(c12(0x48), 8 | (1 << 16)); // BNDT=8, BRC=1
    mem.write32(c12(0x4C), s2);
    mem.write32(c12(0x50), d2);
    mem.write32(c12(0x54), 8 << 16); // TR3 DAO=8
    mem.write32(c12(0x58), 0x40 << 16 | 0x20); // BR2 BRDAO=0x40 BRSAO=0x20
    mem.write32(c12(0x14), 1 | (1 << 8));
    assert_eq!(mem.read32(d2), 0xA0A0_0000, "2D blk0 w0");
    assert_eq!(mem.read32(d2 + 4), 0xEEEE_EEEE, "2D DAO gap kept");
    assert_eq!(mem.read32(d2 + 12), 0xA0A0_0001, "2D blk0 w1 after DAO");
    assert_eq!(mem.read32(d2 + 24), 0xEEEE_EEEE, "2D BRDAO gap kept");
    assert_eq!(mem.read32(d2 + 88), 0xA0A0_0002, "2D blk1 w0 after BRDAO");
    assert_eq!(mem.read32(d2 + 100), 0xA0A0_0003, "2D blk1 w1");
    let _ = mem.read32(c12(0x10));
    assert_eq!(mem.read32(c12(0x4C)), s2 + 80, "2D SAR final (40/block)");
    assert_eq!(mem.read32(c12(0x50)), d2 + 176, "2D DAR final (88/block)");
    assert_eq!(mem.read32(c12(0x48)), 0, "2D BNDT+BRC zero");
    // E: SAO per-burst source jump, single block (BRC=0).
    mem.write32(s2, 0xB0B0_0000);
    mem.write32(s2 + 4, 0xDEAD_DEAD);
    mem.write32(s2 + 12, 0xB0B0_0001);
    mem.write32(d2, 0xEEEE_EEEE);
    mem.write32(d2 + 4, 0xEEEE_EEEE);
    mem.write32(c12(0x40), 2 | (1 << 3) | (2 << 16) | (1 << 19)); // SBL_1=0
    mem.write32(c12(0x48), 8); // BNDT=8, BRC=0
    mem.write32(c12(0x4C), s2);
    mem.write32(c12(0x50), d2);
    mem.write32(c12(0x54), 8); // TR3 SAO=8
    mem.write32(c12(0x58), 0);
    mem.write32(c12(0x14), 1 | (1 << 8));
    assert_eq!(mem.read32(d2), 0xB0B0_0000, "SAO w0");
    assert_eq!(mem.read32(d2 + 4), 0xB0B0_0001, "SAO w1 from SRC+12");
    let _ = mem.read32(c12(0x10));
    assert_eq!(mem.read32(c12(0x4C)), s2 + 24, "SAR final: 2 bursts x (4+SAO8)");
    let _ = sys;
}

#[test]
fn hpdma_dwx_core_drain() {
    // HPDMA double-word widths + DWX (N657 RM: DDW=3 valid with
    // DAP=0): the two words of each destination double-word swap.
    let _g = lock_boot();
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32n657.svd"));
    crate::init_svd_for_test(sys_new);
    let sys = crate::sys();
    crate::system::set_mpu_enabled(false);
    crate::system::set_unalign_trp(false);
    let mut mem = FlatMemory::new(0x200000, 0x80000);
    let g = 0x4802_0000u32; // HPDMA
    // FlatMemory RAM base is 0x20000000 (mem.rs new()) — the HPDMA
    // source/dest are plain bus addresses for the drain either way.
    let (s, d) = (0x2000_1000u32, 0x2000_2000u32);
    mem.write32(s, 0x1122_3344);
    mem.write32(s + 4, 0x5566_7788);
    mem.write32(s + 8, 0x99AA_BBCC);
    mem.write32(s + 12, 0xDDEE_FF00);
    for i in 0..4u32 { mem.write32(d + i * 4, 0xEEEE_EEEE); }
    mem.write32(g + 0x90, 3 | (1 << 3) | (3 << 16) | (1 << 19) | (1 << 28)); // TR1 DWX
    mem.write32(g + 0x94, 1 << 9);
    mem.write32(g + 0x98, 16);
    mem.write32(g + 0x9C, s);
    mem.write32(g + 0xA0, d);
    mem.write32(g + 0x64, 1 | (1 << 8)); // CR EN|TCIE: core drains inline
    assert_eq!(mem.read32(d), 0x5566_7788, "DWX word0 = src word1");
    assert_eq!(mem.read32(d + 4), 0x1122_3344, "DWX word1 = src word0");
    assert_eq!(mem.read32(d + 8), 0xDDEE_FF00, "DWX word2 = src word3");
    assert_eq!(mem.read32(d + 12), 0x99AA_BBCC, "DWX word3 = src word2");
    let _ = mem.read32(g + 0x60); // SR latch
    assert_eq!(mem.read32(g + 0x9C), s + 16, "SAR advanced by 16");
    assert_eq!(mem.read32(g + 0xA0), d + 16, "DAR advanced by 16");
    let _ = sys;
}

/// Synthetic nested-preemption image for the stale-bank check (cpu_bug #11):
/// outer handler A (IRQ0, low prio) pushes regs then pends B; inner handler
/// B (IRQ1, high prio) returns immediately. A writes a marker after B
/// returns, then pops-pc home. If the outer return unstacks from the stale
/// MSP bank instead of live r13, it pops garbage (fault / wrong resume).
/// Vector table + main spin + A @0x110 + pools + B @0x140.
fn nested_push_image() -> Vec<u8> {
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // SP
    w32(&mut img, 0x04, 0x08000101); // reset -> main
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000101);
    }
    w32(&mut img, 0x40, 0x08000111); // IRQ0 -> A
    w32(&mut img, 0x44, 0x08000141); // IRQ1 -> B
    w16(&mut img, 0x100, 0xE7FE); // main: b .
    // A: push {r4,lr}; pend B via ISPR0; marker; pop {r4,pc} (EXC_RETURN home)
    for (o, v) in [
        (0x110, 0xB510u16), // push {r4, lr}
        (0x112, 0x4803),    // ldr r0, [pc, #12] -> 0x120 (pool; #8 would hit code)
        (0x114, 0x2102),    // movs r1, #2
        (0x116, 0x6001),    // str r1, [r0] (ISPR0: pend B)
        (0x118, 0x4802),    // ldr r0, [pc, #8] -> 0x124
        (0x11A, 0x21A5),    // movs r1, #0xA5
        (0x11C, 0x6001),    // str r1, [r0] (marker, proves post-nest resume)
        (0x11E, 0xBD10),    // pop {r4, pc}
    ] {
        w16(&mut img, o, v);
    }
    w32(&mut img, 0x120, 0xE000E200); // ISPR0
    w32(&mut img, 0x124, 0x20001000); // marker slot
    // B: bx lr (balanced, immediate F1 return)
    w16(&mut img, 0x140, 0x4770);
    w16(&mut img, 0x142, 0xBF00);
    img
}

#[test]
fn nested_push_outer_returns_clean() {
    // Outer A pushes {r4,lr} (r13 moves, MSP bank goes stale by design —
    // handler-mode bank sync is skipped), B preempts and returns, A pops
    // and returns home. Post-fix: marker written, thread resumed, no fault.
    // Pre-fix: the outer return unstacks from stale MSP and faults.
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&nested_push_image());
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x3); // ISER0: IRQ0+IRQ1
    mem.write32(0xE000E400, 0x000000C0); // A=0xC0 (low), B=0x00 (high)
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 400);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001000), 0xA5, "outer handler must resume after nesting");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
}

// ---- ArduPilot/ChibiOS FP context-switch repro lane ----
// GAS-assembled (arm-none-eabi-as -mcpu=cortex-m4 -mfpu=fpv4-sp-d16,
// .pw-scratch/ardu_fp_asm.s) ChibiOS ARMCMx shapes at VA base 0x08000100:
// main_setup (PSP=0x20003000, CONTROL=6, spin), handlerA (counter++,
// bx lr), outerB/innerB (nested FP pair), epilogueC (verbatim
// __port_irq_epilogue FP path: vmrs fpscr -> lazy-stack trigger,
// PSP-=104, crafted xPSR/PC/FPSCR, pop{r4,pc} fake return),
// switch_from_isrC + port_switchC (stmdb/vpush{s16-s31}/str sp/ldr sp/
// vpop/ldmia{pc}), svc_handlerC (ChibiOS SVC exit: PSP+=104, FPCCR
// LSPACT bic, bx lr), threadB_entryC (marker + spin).
const CHIBI_CODE_BASE: u32 = 0x0800_0100;
fn chibi_fp_image(irq0_off: u32, irq1_off: u32) -> Vec<u8> {
    // obj offsets (GAS object): main 0x00, handlerA 0x0e, outerB 0x18,
    // innerB 0x2a, epilogueC 0x30, preempt_stubC 0x74, switch_from_isrC
    // 0x78, exit_from_isrC 0x88, port_switchC 0x8c, svc_handlerC 0xa4,
    // threadB_entryC 0xc2, pools 0xcc.
    let code: &[u16] = &[
        // main_setup
        0x4832, 0xF380, 0x8809, 0x2006, 0xF380, 0x8814, 0xE7FE,
        // handlerA
        0x4830, 0x6801, 0x3101, 0x6001, 0x4770,
        // outerB
        0xB510, 0x482E, 0x2102, 0x6001, 0xEE10, 0x0A10, 0x492C, 0x6008, 0xBD10,
        // innerB
        0xEEB7, 0x0A00, 0x4770,
        // epilogueC
        0xB510, 0x2330, 0xF383, 0x8811, 0x4B28, 0x685B, 0xF413, 0x6300, 0xD014,
        0xEEF1, 0x3A10, 0xF3EF, 0x8409, 0x3C68, 0xF04F, 0x7380, 0x61E3, 0x4B23,
        0x6BDB, 0x6623, 0xF384, 0x8809, 0xF000, 0xF80A, 0xB108, 0x4B20, 0xE000,
        0x4B20, 0x61A3, 0xBD10, 0x2300, 0xF383, 0x8811, 0xBD10,
        // preempt_stubC
        0x2001, 0x4770,
        // switch_from_isrC (bl encoding is the LINKED form F000 F804 for
        // offset +8; the .o bytes F7FF FFFE are R_ARM_THM_CALL placeholders)
        0x481C, 0x6800, 0x491C, 0x6809, 0xF000, 0xF804, 0xDF00, 0xE7FE,
        // exit_from_isrC
        0xDF00, 0xE7FE,
        // port_switchC
        0xE92D, 0x4FF0, 0xED2D, 0x8A10, 0xF8C1, 0xD00C, 0x68C3, 0x469D,
        0xECBD, 0x8A10, 0xE8BD, 0x8FF0,
        // svc_handlerC
        0xF3EF, 0x8309, 0x490D, 0x6B4A, 0xF022, 0x0201, 0x634A, 0x3368,
        0xF383, 0x8809, 0x2300, 0xF383, 0x8811, 0x4770,
        // resumeC (bx lr, unused placeholder kept for layout parity)
        0x4770,
        // threadB_entryC: marker + spin (no SVC: the SVC-exit leg needs a
        // previously-interrupted B frame; switch-back is out of this pair)
        0x480C, 0x21B1, 0x6001, 0xE7FE,
    ];
    let mut img = vec![0u8; 0x400];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    // Vector table: SP (MSP top), reset=main_setup, SVC=svc_handlerC,
    // IRQ0/IRQ1 per-test, everything else -> main spin.
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, CHIBI_CODE_BASE | 1);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, CHIBI_CODE_BASE | 1);
    }
    w32(&mut img, 11 * 4, (CHIBI_CODE_BASE + 0xA4) | 1); // SVC -> svc_handlerC
    w32(&mut img, 16 * 4, (CHIBI_CODE_BASE + irq0_off) | 1);
    w32(&mut img, 17 * 4, (CHIBI_CODE_BASE + irq1_off) | 1);
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    // Literal pools at obj 0xcc.. (img 0x1cc), ldr offsets from GAS layout.
    let pools: &[(usize, u32)] = &[
        (0x1CC, 0x20003000),              // PSP_A top (main_setup)
        (0x1D0, 0x20001000),              // handlerA counter
        (0x1D4, 0xE000E200),              // ISPR0 (outerB pend)
        (0x1D8, 0x20001004),              // outerB S0-read marker
        (0x1DC, 0xE000ED00),              // SCB (epilogue ICSR read)
        (0x1E0, 0xE000EF00),              // FPU (epilogue FPDSCR read)
        (0x1E4, (CHIBI_CODE_BASE + 0x78) | 1), // switch_from_isrC
        (0x1E8, (CHIBI_CODE_BASE + 0x88) | 1), // exit_from_isrC
        (0x1EC, 0x20001020),              // &tcbB_slot
        (0x1F0, 0x20001024),              // &tcbA_slot
        (0x1F4, 0x20001008),              // threadB entry marker
    ];
    for &(off, v) in pools {
        w32(&mut img, off, v);
    }
    img
    // (returned as bytes; caller converts via boot())
}

fn chibi_fp_boot(irq0_off: u32, irq1_off: u32) -> (Cpu, FlatMemory) {
    let img = chibi_fp_image(irq0_off, irq1_off);
    let (mut cpu, mut mem) = boot(&img);
    mem.write32(0xE000ED88, 0x00F0_0000); // CPACR CP10+CP11 full access
    cpu.deliver_irqs = true;
    cpu.regs.fpscr = 0;
    cpu.regs.control |= 4; // FPCA: thread has used the FPU (sticky, read-only)
    for i in 0..16 {
        cpu.regs.s[i] = 0xA000_0000 + i as u32;
    }
    for j in 0..16 {
        cpu.regs.s[16 + j] = 0xB000_0000 + j as u32;
    }
    // Poison both stacks: a lazy frame's unwritten S slots must never be
    // mistaken for live thread FP state on the return path.
    for a in (0x20002E00..0x20003000).step_by(4) {
        mem.write32(a, 0xBAD0_0000 + (a - 0x20002E00) / 4);
    }
    for a in (0x20001F00..0x20002000).step_by(4) {
        mem.write32(a, 0xBAD0_0000 + (a - 0x20001F00) / 4);
    }
    (cpu, mem)
}

#[test]
fn fp_lazy_irq_return_preserves_thread_sregs() {
    // Plain lazy path: thread (PSP+FPCA) takes IRQ0 whose handler touches
    // NO FPU insn, so LSPACT is still set at return. Silicon: FPSCR only
    // is restored; S0-S15 stay live. (Defect pinned: exception_return
    // popped fp_stack — restoring the OUTER factor LSPACT=0 — before
    // deciding lazy-vs-full, so it full-restored S0-S15 from the never-
    // written reserved slots: thread FP clobbered with stack garbage.)
    let _g = lock_boot();
    let (mut cpu, mut mem) = chibi_fp_boot(0x0E, 0x00); // IRQ0=handlerA
    let sys = crate::sys();
    mem.write32(0xE000E100, 0x1); // ISER0 IRQ0
    cpu.run(sys, &mut mem, 20); // main_setup: PSP + CONTROL(SPSEL|FPCA), spin
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 300);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001000), 1, "handlerA must run exactly once");
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert_eq!(cpu.exc_depth(), 0, "exc_stack must be empty after return");
    assert_eq!(cpu.regs.r[13], 0x20003000, "thread SP (PSP) restored");
    assert_eq!(cpu.regs.psp, 0x20003000, "PSP bank restored");
    assert_eq!(cpu.regs.control & 6, 6, "SPSEL|FPCA coherent");
    for i in 0..16 {
        assert_eq!(cpu.regs.s[i], 0xA000_0000 + i as u32,
            "s{i} clobbered by lazy return (reserved-slot garbage?)");
    }
}

#[test]
fn fp_nested_irq_return_preserves_thread_sregs() {
    // Nested preempt during FP: outer IRQ0 (low prio, no FP use before
    // preempting) pends inner IRQ1; inner handler clobbers s0 via FP
    // (completing ITS lazy stacking). Inner return must restore s0 from
    // the inner frame; outer handler then reads s0 (marker) and returns;
    // thread s0-s15 must be exact at the end. (Same pop-order defect,
    // nested arm: inner return saw the OUTER saved LSPACT=1 and skipped
    // the S restore, leaking the clobber; the outer return then stacked
    // the clobbered file into the outer frame.)
    let _g = lock_boot();
    let (mut cpu, mut mem) = chibi_fp_boot(0x18, 0x2A); // IRQ0=outerB IRQ1=innerB
    let sys = crate::sys();
    mem.write32(0xE000E100, 0x3); // ISER0 IRQ0+IRQ1
    mem.write32(0xE000E400, 0x0000_00C0); // IRQ0 prio low, IRQ1 high
    cpu.run(sys, &mut mem, 20); // main_setup first (PSP established)
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 400);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "back in thread mode");
    assert_eq!(cpu.exc_depth(), 0, "exc_stack must be empty after returns");
    assert_eq!(mem.read32(0x20001004), 0xA000_0000,
        "outer handler must observe thread s0 restored after inner return");
    for i in 0..16 {
        assert_eq!(cpu.regs.s[i], 0xA000_0000 + i as u32,
            "thread s{i} clobbered across nested FP returns");
    }
    assert_eq!(cpu.regs.r[13], 0x20003000, "thread SP (PSP) restored");
    assert_eq!(cpu.regs.psp, 0x20003000, "PSP bank restored");
}

#[test]
fn fp_chibi_epilogue_switch_vpush_vpop() {
    // The exact ChibiOS manual switch shape: IRQ0 handler is the
    // __port_irq_epilogue FP path (RETTOBASE -> vmrs triggers lazy
    // stacking -> PSP-=104 crafted frame -> stacked-PC := 
    // switch_from_isr -> pop{r4,pc} fake EXC_RETURN), then
    // __port_switch stmdb/vpush{s16-s31}/save SP/load B SP/vpop/ldmia{pc}
    // into thread B. Asserts SP coherence, saved-SP exactness, callee-
    // saved FP preservation across the switch, and no BusFault/fault.
    let _g = lock_boot();
    let (mut cpu, mut mem) = chibi_fp_boot(0x30, 0x00); // IRQ0=epilogueC
    let sys = crate::sys();
    // TCB slots + structs: tcbA @0x20001100, tcbB @0x20001200.
    mem.write32(0x20001020, 0x20001200); // tcbB_slot -> &tcbB
    mem.write32(0x20001024, 0x20001100); // tcbA_slot -> &tcbA
    // Thread B saved context at B_saved = 0x20004000-100: s16-s31 (C
    // pattern, IA order), then r4-r9,sl,fp=0, pc=threadB_entryC.
    let b_saved: u32 = 0x20004000 - 100;
    for j in 0..16 {
        mem.write32(b_saved + 4 * j, 0xC000_0000 + j as u32);
    }
    for k in 0..8 {
        mem.write32(b_saved + 64 + 4 * k, 0);
    }
    mem.write32(b_saved + 64 + 32, (CHIBI_CODE_BASE + 0xC2) | 1); // pc slot (odd: Thumb)
    mem.write32(0x20001200 + 12, b_saved); // tcbB.sp
    cpu.regs.r[4] = 0xABC4_0001; // entry-r4 sentinel (epilogue push/pop pin)
    mem.write32(0xE000E100, 0x1); // ISER0 IRQ0
    cpu.run(sys, &mut mem, 20); // main_setup first (PSP established)
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    // Pumped loop (a single run() may return early at a delivery
    // boundary); stop once thread B has entered.
    for _ in 0..50 {
        cpu.run(sys, &mut mem, 200);
        if mem.read32(0x20001008) == 0xB1 || cpu.fault.is_some() {
            break;
        }
    }
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "thread mode after fake return + switch");
    assert_eq!(cpu.exc_depth(), 0, "IRQ entry popped by fake return");
    // (The crafted epilogue frame at frame_A-104 is consumed by the fake
    // return, then legitimately overwritten by port_switch's save region
    // frame_A-100..frame_A — same on silicon — so no end-state asserts on
    // its slots; reaching switch_from_isr/B-entry proves the craft.)
    let frame_a: u32 = 0x20003000 - 104;
    // port_switch saved A SP: frame_A -36 (stmdb) -64 (vpush) = -100
    // (BL pushes nothing — LR is a register; the end-state itself was
    // 0x20002F34 in the trace).
    let expect_sp_a = frame_a - 100;
    assert_eq!(mem.read32(0x20001100 + 12), expect_sp_a,
        "tcbA.sp must be the exact post-vpush SP");
    // vpush {s16-s31} is STMDB: ascending from the decremented SP,
    // so slot j holds s16+j.
    for j in 0..16u32 {
        assert_eq!(mem.read32(expect_sp_a + 4 * j), 0xB000_0000 + j,
            "saved s{} slot wrong", 16 + j);
    }
    // Thread B entered, FP callee-saved restored from B's stack.
    assert_eq!(mem.read32(0x20001008), 0xB1, "thread B entry must run");
    for j in 0..16 {
        assert_eq!(cpu.regs.s[16 + j], 0xC000_0000 + j as u32,
            "B s{} not restored by vpop", 16 + j);
    }
    // Handler-banking pin: the epilogue's pushed r4 (at MSP, frame-8 on
    // the merged-stack bug) must survive the crafted-FPSCR store at
    // [crafted+96]; port_switch's stmdb saved it at expect_sp_a+64.
    assert_eq!(mem.read32(expect_sp_a + 64), 0xABC4_0001,
        "entry r4 corrupted across epilogue craft (handler MSP merged into PSP stack?)");
    assert_eq!(cpu.regs.msp, 0x20002000,
        "MSP bank must stay the main-stack top across a PSP-thread entry");
    assert_eq!(cpu.regs.r[13], 0x20004000, "B thread SP after ldmia");
    assert_eq!(cpu.regs.psp, 0x20004000, "PSP bank = B SP");
    assert_eq!(cpu.regs.control & 6, 6, "SPSEL|FPCA coherent on B");
}

#[test]
fn fp_chibi_epilogue_nested_preempt_during_craft() {
    // Extension of the epilogue-switch repro: a higher-priority IRQ1
    // (FP-clobbering inner handler) preempts the epilogue AFTER
    // `msr PSP` crafted the fake frame but BEFORE the pop{pc} return.
    // The nested entry/exit must leave the crafted PSP frame, the
    // outer lazy-FP state, and the subsequent switch exactly coherent:
    // same end state as the non-nested epilogue test.
    let _g = lock_boot();
    let (mut cpu, mut mem) = chibi_fp_boot(0x30, 0x2A); // IRQ0=epilogueC IRQ1=innerB
    let sys = crate::sys();
    mem.write32(0x20001020, 0x20001200); // tcbB_slot
    mem.write32(0x20001024, 0x20001100); // tcbA_slot
    let b_saved: u32 = 0x20004000 - 100;
    for j in 0..16 {
        mem.write32(b_saved + 4 * j, 0xC000_0000 + j as u32);
    }
    for k in 0..8 {
        mem.write32(b_saved + 64 + 4 * k, 0);
    }
    mem.write32(b_saved + 64 + 32, (CHIBI_CODE_BASE + 0xC2) | 1);
    mem.write32(0x20001200 + 12, b_saved);
    mem.write32(0xE000E100, 0x3); // ISER0 IRQ0+IRQ1
    mem.write32(0xE000E400, 0x0000_00C0); // IRQ0 low, IRQ1 high
    cpu.run(sys, &mut mem, 20);
    sys.p.nvic.borrow_mut().set_intr_pending(0);
    // Step until the epilogue has crafted PSP and reached the bl to
    // preempt_stubC (VA 0x0800015C), then pend IRQ1: delivery lands
    // before the bl executes, mid-craft.
    let mut saw_inner = false;
    let mut pended_inner = false;
    for _ in 0..300 {
        cpu.run(sys, &mut mem, 1);
        let pc = cpu.regs.r[15] & !1;
        if pc == CHIBI_CODE_BASE + 0x2A {
            saw_inner = true;
        }
        if pc == CHIBI_CODE_BASE + 0x5C && !pended_inner {
            sys.p.nvic.borrow_mut().set_intr_pending(1);
            pended_inner = true;
        }
        if mem.read32(0x20001008) == 0xB1 || cpu.fault.is_some() {
            break;
        }
    }
    for _ in 0..50 {
        cpu.run(sys, &mut mem, 200);
        if mem.read32(0x20001008) == 0xB1 || cpu.fault.is_some() {
            break;
        }
    }
    cpu.run(sys, &mut mem, 50);
    no_fault(&cpu, &mem);
    assert!(pended_inner, "test never reached the mid-craft pend point");
    assert!(saw_inner, "inner IRQ1 handler never ran");
    assert_eq!(cpu.ipsr, 0, "thread mode at end");
    assert_eq!(cpu.exc_depth(), 0, "all entries popped");
    let frame_a: u32 = 0x20003000 - 104;
    assert_eq!(mem.read32(0x20001100 + 12), frame_a - 100,
        "tcbA.sp exact after nested preempt");
    for j in 0..16u32 {
        assert_eq!(mem.read32(frame_a - 100 + 4 * j), 0xB000_0000 + j,
            "saved s{} slot wrong", 16 + j);
    }
    assert_eq!(mem.read32(0x20001008), 0xB1, "thread B entered after switch");
    for j in 0..16 {
        assert_eq!(cpu.regs.s[16 + j], 0xC000_0000 + j as u32,
            "B s{} not restored", 16 + j);
    }
    assert_eq!(cpu.regs.r[13], 0x20004000, "B SP coherent");
    assert_eq!(cpu.regs.psp, 0x20004000, "PSP bank coherent");
}

#[test]
fn ldrh_t1_zero_offset_reads_ram() {
    // IPCO root-cause probe: the firmware's content-match does
    //   ldrh r2, [r2]        (8812)
    //   ldrh r1, [r1]        (8809)
    //   uxth r3, r2 ; cmp r3, r1
    // i.e. 16-bit LDRH T1 with imm5=0 against SRAM. If the core's T1
    // path mis-decoded imm5 (or the class), equal halfwords would
    // compare unequal — exactly the observed symptom (dump equal,
    // chain false). Synthetic image, no firmware needed.
    let _g = lock_boot();
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // SP
    w32(&mut img, 0x04, 0x08000101); // reset -> main
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000101);
    }
    // Layout @0x100 (all Thumb, pc-relative pools):
    //   0x100: ldr r2, [pc, #16]  (4A04 -> (0x104&!3)+16 = 0x114)
    //   0x102: ldr r1, [pc, #16]  (4904 -> 0x118)
    //   0x104: ldrh r2, [r2]      (8812)
    //   0x106: ldrh r1, [r1]      (8809)
    //   0x108: uxth r3, r2        (B292)
    //   0x10A: cmp r3, r1         (429B)
    //   0x10C: beq good           (D000 -> 0x110: Bcond target is
    //                              (pc+4)+imm8*2 = 0x110+0)
    //   0x10E: movs r0, #1        (bad marker)
    //   0x110: movs r0, #2        (good marker — beq skips exactly the
    //                              1-insn bad marker, so good FOLLOWS it)
    //   0x112: b .                (spin)
    //   pools @0x114: 0x20000670 / @0x118: 0x20000656
    //   (LDR pools: 0x100 uses #16 -> (0x104&!3)+16 = 0x114;
    //   0x102 uses #16 -> 0x118. Two earlier layouts were wrong: #20
    //   loaded CODE as the address (both ldrhs read one pool word);
    //   then D002-aimed-at-0x112 landed on the spin (D002 from 0x10C
    //   lands at 0x114 — Bcond is (pc+4)+imm8*2, and the markers were
    //   swapped on top of it). D000 is the correct skip-one encoding.)
    for (o, v) in [
        (0x100, 0x4A04u16), (0x102, 0x4904),
        (0x104, 0x8812), (0x106, 0x8809),
        (0x108, 0xB292), (0x10A, 0x429B),
        (0x10C, 0xD000), (0x10E, 0x2001),
        (0x110, 0x2002), (0x112, 0xE7FE),
    ] {
        w16(&mut img, o, v);
    }
    w32(&mut img, 0x114, 0x20000670);
    w32(&mut img, 0x118, 0x20000656);
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    // Seed the two halfwords EQUAL (like rx_buf SA == my_mac SA).
    mem.write16(0x20000670, 0x0002);
    mem.write16(0x20000656, 0x0002);
    cpu.regs.r[15] = 0x08000101;
    cpu.deliver_irqs = true; // mem cmds raise loudly otherwise (0xDEAD)
    // Run to settlement: 9 insns to the good marker + margin (the
    // spin loops execute b . forever — run() just keeps stepping).
    for i in 0..11 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            panic!("fault after {} steps: {:?}", i, cpu.fault);
        }
    }
    no_fault(&cpu, &mem);
    // r0 == 2 proves beq taken (equal halfwords compared equal).
    assert_eq!(cpu.regs.r[0], 2, "ldrh T1 imm0 + uxth + cmp must see equal halfwords as equal");
}

#[test]
fn ldrb_postindexed_imm8_writes_back() {
    // Post-indexed LDRB-imm8 `ldrb.w Rt, [Rn], #imm8` (GAS: F813 1B01,
    // o2[11:8]==0xB, P=0/U=1/W=1) loads [Rn] then advances Rn by imm8.
    // (Provenance: the IPCO mcmp loop does exactly this shape
    // `ldrb.w r1, [r3], #1` per byte; a routing slip here would walk
    // every SA/ports compare off the buffer. Verified the routing was
    // always correct ([11:10]==10 hits the PUW arm, never reg-offset);
    // this test pins the behavior.)
    let _g = lock_boot();
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // SP
    w32(&mut img, 0x04, 0x08000101); // reset -> main
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000101);
    }
    // main @0x100:
    //   ldr r3, [pc, #8]    (4B02 -> (0x104&!3)+8 = 0x10C)
    //   ldrb.w r1, [r3], #1 (F813 1B01)
    //   ldrb.w r0, [r3], #1 (F813 0B01 — LDRB needs o1 c=1; F803 is
    //                          STRB (c=0), not a load. An earlier
    //                          revision used F803 here and "proved" a
    //                          core bug that was a bad test encoding.)
    //   b .                 (spin; assert r0/r1/r3 below)
    //   pool @0x10C: 0x20000670
    for (o, v) in [
        (0x100, 0x4B02u16),
        (0x102, 0xF813u16), (0x104, 0x1B01u16),
        (0x106, 0xF813u16), (0x108, 0x0B01u16),
        (0x10A, 0xE7FE),
    ] {
        w16(&mut img, o, v);
    }
    w32(&mut img, 0x10C, 0x20000670);
    // NOTE: pool math: 0x100 uses imm8 -> (pc+4)&!3 + imm8*4.
    // (0x104&!3)+8 = 0x10C. An earlier #12 aimed at 0x110 and loaded
    // CODE as the pointer (fault at the ldrb, pc=0x8000106).
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    mem.write8(0x20000670, 0xAA);
    mem.write8(0x20000671, 0xBB);
    cpu.regs.r[15] = 0x08000101;
    cpu.deliver_irqs = true;
    for i in 0..5 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            panic!("fault after {} steps: {:?}", i, cpu.fault);
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[1], 0xAA, "first post-indexed byte");
    assert_eq!(cpu.regs.r[0], 0xBB, "second post-indexed byte");
    assert_eq!(cpu.regs.r[3], 0x20000672, "Rn advanced by 2 total");
}

#[test]
fn ldrb_preindexed_rt_eq_rn_load_wins() {
    // Pre-indexed LDRB-imm8 with Rt == Rn (`ldrb.w r0, [r2, #1]!` =
    // F812 0F01): the loaded byte must win over the writeback (silicon
    // writeback-then-load order). The old order (load-write first,
    // writeback second) left base+off in Rt — every mcmp second-byte
    // compare read the POINTER, failing the whole IPCO/SAF/JABBER-WD
    // content match with the frame sitting correctly in RAM.
    let _g = lock_boot();
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // SP
    w32(&mut img, 0x04, 0x08000101); // reset -> main
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000101);
    }
    // main @0x100:
    //   ldr r2, [pc, #8]    (4A02 -> (0x104&!3)+8 = 0x10C. NOT 4B02 —
    //                          that loads r3; the decoder reads rt from
    //                          (o>>8)&7 = 3 for 0x4B. An earlier revision
    //                          used 4B02 and faulted on r2==2 garbage.)
    //   ldrb.w r0, [r2, #1]! (F812 0F01)
    //   b .                 (spin; assert r0/r2 below)
    //   pool @0x10C: 0x20000670
    for (o, v) in [
        (0x100, 0x4A02u16),
        (0x102, 0xF812u16), (0x104, 0x0F01u16),
        (0x106, 0xE7FE),
    ] {
        w16(&mut img, o, v);
    }
    w32(&mut img, 0x10C, 0x20000670);
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    mem.write8(0x20000670, 0xAA);
    mem.write8(0x20000671, 0xBB);
    cpu.regs.r[15] = 0x08000101;
    cpu.deliver_irqs = true;
    for i in 0..4 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            panic!("fault after {} steps: {:?}", i, cpu.fault);
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0xBB, "Rt==Rn pre-indexed: loaded byte wins");
    assert_eq!(cpu.regs.r[2], 0x20000671, "Rn advanced by 1");
}

#[test]
fn tst16_preserves_rn_and_sets_z() {
    // 16-bit TST `tst r2, r3` (421A, sop=8) is a TEST op: N/Z from
    // r2&r3, Rn preserved, C/V untouched. The first cut dispatched it
    // as SUB-flags (`sub_flags(a,b,1)`), which set Z from r2-r3: with
    // r2=0x3C0000, r3=0x8081 the verdict TST read Z=0 (0x3C0000-0x8081
    // != 0) instead of Z=1 (0x3C0000&0x8081 == 0), so the IPCO-OFF
    // `beq` never took and the phase always FAILed with the frame
    // sitting correctly in RAM. (A `rs != rd` writeback guard was
    // tried first — wrong fix: TST must not write back at all, and it
    // left the flags wrong.)
    let _g = lock_boot();
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000); // SP
    w32(&mut img, 0x04, 0x08000101); // reset -> main
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000101);
    }
    // main @0x100:
    //   tst r2, r3            (421A)
    //   beq good              (D000 -> 0x108; skipped on Z=0)
    //   movs r0, #1           (bad marker)
    //   good: movs r0, #2
    //   b .                   (spin)
    for (o, v) in [
        (0x100, 0x421Au16),
        (0x102, 0xD000u16),
        (0x104, 0x2001u16),
        (0x106, 0x2002u16),
        (0x108, 0xE7FEu16),
    ] {
        w16(&mut img, o, v);
    }
    // Case 1 (Z=1): r2=0x3C0000, r3=0x8081 -> 0x3C0000&0x8081==0.
    // (r2-r3 = 0x33FF7F != 0 would MISSET Z under the SUB bug.)
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    cpu.regs.r[2] = 0x003C0000;
    cpu.regs.r[3] = 0x00008081;
    cpu.regs.r[15] = 0x08000101;
    cpu.deliver_irqs = true;
    for i in 0..4 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            panic!("fault after {} steps: {:?}", i, cpu.fault);
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 2, "tst Z=1 must take beq");
    assert_eq!(cpu.regs.r[2], 0x003C0000, "tst must not write Rn");
    // Case 2 (Z=0): r2=0xFF00, r3=0x0F00 -> 0x0F00 != 0, so beq
    // falls through to the bad marker (3 steps: tst, beq-ntaken,
    // movs #1 — a 4th step would run the good marker and overwrite
    // r0=1 with 2, which is what the first cut asserted against).
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    cpu.regs.r[2] = 0xFF00;
    cpu.regs.r[3] = 0x0F00;
    cpu.regs.r[15] = 0x08000101;
    cpu.deliver_irqs = true;
    for i in 0..3 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            panic!("fault after {} steps: {:?}", i, cpu.fault);
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 1, "tst Z=0 must fall through to bad marker");
    assert_eq!(cpu.regs.r[2], 0xFF00, "tst must not write Rn");
}

/// Ground truth for the nested-call differential shape: single-step the
/// REAL interpreter until the outer exit (hw24) and assert exact counts.
/// Settles whether the fused count should be 11 or 12.
#[test]
fn call_shape_native_truth() {
    let _g = lock_boot();
    let ops: [u16; 24] = [
        0x3A01, 0xD015, 0xD205, 0x2007, 0xE7FA, 0xBF00, 0xBF00, 0xBF00, 0xBF00, 0x680C,
        0x3D01, 0xD202, 0x784E, 0x701E, 0xE7FA, 0xBF00, 0x7888, 0xD1F6, 0xBF00, 0xE7EB,
        0xBF00, 0xBF00, 0xBF00, 0xBF00,
    ];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    // Seed RAM backing the loads.
    mem.write8(0x20000000, 0x11);
    mem.write8(0x20000001, 0x22);
    mem.write8(0x20000002, 0x55);
    mem.write8(0x20000003, 0x44);
    cpu.regs.r[1] = 0x20000000;
    cpu.regs.r[2] = 2;
    cpu.regs.r[3] = 0x20000100;
    cpu.regs.r[5] = 1;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    let mut n = 0u32;
    let mut trace = Vec::new();
    loop {
        let pc = cpu.regs.r[15] & !1;
        if pc == 0x20002000 + 48 {
            break;
        }
        assert!(n < 500, "runaway: pc={:#x} r2={} r5={}", pc, cpu.regs.r[2], cpu.regs.r[5]);
        trace.push(pc);
        cpu.run(sys, &mut mem, 1);
        n += 1;
    }
    eprintln!("TRACE {}", trace.iter().map(|a| format!("{:x}", (a - 0x20002000) / 2)).collect::<Vec<_>>().join(" "));
    eprintln!(
        "NATIVE-TRUTH n={} r2={} r5={} r4={:#x} r6={} r0={} dst={:#x}",
        n,
        cpu.regs.r[2],
        cpu.regs.r[5],
        cpu.regs.r[4],
        cpu.regs.r[6],
        cpu.regs.r[0],
        mem.read8(0x20000100),
    );
    // 13 = L1[SUBS,BEQ,BCS] + MID[setup,SUBS,BCS,NOP,LDRB,BNE,NOP,B-ret]
    // + L1[SUBS,BEQ]. (The BCS lands mid-dup on hw15-NOP — hand-counts
    // saying 11 miss it and the return-branch B@19.)
    assert_eq!(n, 13, "native executed count");
}

/// Fused memcpy loop: the exact newlib shape from doom.elf memcpy+0xe
/// (F811 4B01 / F803 4F01 / 4291 / D1F9) copies 5 bytes with the fused
/// arm live. Asserts exact end state + exact count (4/iter) + that the
/// fused arm actually fired (cfg-test counter — a bail-out would pass
/// the state asserts vacuously).
#[test]
fn fused_memcpy_copies() {
    use crate::cpu::thumb::FUSED_MEMCPY_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_MEMCPY_FIRES.swap(0, Ordering::Relaxed);
    let ops: [u16; 6] = [0xF811, 0x4B01, 0xF803, 0x4F01, 0x4291, 0xD1F9];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    let src = [0x48u8, 0x45, 0x4C, 0x4C, 0x4F]; // HELLO
    for (i, b) in src.iter().enumerate() {
        mem.write8(0x20000100 + i as u32, *b);
    }
    cpu.regs.r[1] = 0x20000100;
    cpu.regs.r[2] = 0x20000105;
    // r3 = dst-1: the real prologue (memcpy+0x4: add.w r3,r0,#-1) biases the
    // dest because the loop stores pre-indexed [r3,#1]!.
    cpu.regs.r[3] = 0x2000010F;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    let mut n = 0u32;
    loop {
        let pc = cpu.regs.r[15] & !1;
        if pc == 0x20002000 + 12 {
            break;
        }
        assert!(n < 500, "runaway: pc={:#x}", pc);
        cpu.run(sys, &mut mem, 1);
        n += 1;
    }
    // n counts DISPATCHES (one run(1) call each): 5 fused iters x 1 = 5.
    // (Unfused would be 20 dispatches — n==5 is itself the fusion proof;
    // the fires counter below pins it directly.)
    assert_eq!(n, 5, "fused dispatch count");
    for (i, b) in src.iter().enumerate() {
        assert_eq!(mem.read8(0x20000110 + i as u32), *b, "dst byte {}", i);
    }
    assert_eq!(cpu.regs.r[1], 0x20000105, "src pointer advanced");
    assert_eq!(cpu.regs.r[3], 0x20000114, "dst pointer advanced");
    assert_eq!(cpu.regs.r[4], 0x4F, "last byte in r4");
    assert_ne!(cpu.regs.xpsr & 0x40000000, 0, "Z set at exit (BNE not taken)");
    assert!(
        FUSED_MEMCPY_FIRES.load(Ordering::Relaxed) > 0,
        "fused arm must fire (else this test is vacuous)"
    );
}

/// Bulk memcpy: the same newlib shape, but with a budget that lets the whole
/// run finish in ONE dispatch. Asserts exact end state, exact instruction
/// charge (4/byte), the byte count actually moved, and PC past the loop.
/// The one-iteration path above is the budget-starved fallback; this is the
/// shipped DOOM path (42.8% of gameplay instructions measured).
#[test]
fn fused_memcpy_bulk_whole_run() {
    use crate::cpu::thumb::{FUSED_MEMCPY_BYTES, FUSED_MEMCPY_FIRES};
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_MEMCPY_FIRES.swap(0, Ordering::Relaxed);
    FUSED_MEMCPY_BYTES.swap(0, Ordering::Relaxed);
    let ops: [u16; 6] = [0xF811, 0x4B01, 0xF803, 0x4F01, 0x4291, 0xD1F9];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    let src = [0x48u8, 0x45, 0x4C, 0x4C, 0x4F]; // HELLO
    for (i, b) in src.iter().enumerate() {
        mem.write8(0x20000100 + i as u32, *b);
    }
    cpu.regs.r[1] = 0x20000100;
    cpu.regs.r[2] = 0x20000105;
    cpu.regs.r[3] = 0x2000010F;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    let before = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
    // One dispatch with room for exactly the whole loop (5 bytes = 20 inst).
    let n = cpu.run(sys, &mut mem, 20);
    assert_eq!(n, 20, "one bulk dispatch charges 4*5");
    assert_eq!(cpu.regs.r[15] & !1, 0x2000200C, "PC past the loop (BNE not taken)");
    for (i, b) in src.iter().enumerate() {
        assert_eq!(mem.read8(0x20000110 + i as u32), *b, "dst byte {}", i);
    }
    assert_eq!(cpu.regs.r[1], 0x20000105, "src pointer at end");
    assert_eq!(cpu.regs.r[3], 0x20000114, "dst pointer advanced");
    assert_eq!(cpu.regs.r[4], 0x4F, "last byte in r4");
    assert_ne!(cpu.regs.xpsr & 0x40000000, 0, "Z set at exit");
    assert_eq!(FUSED_MEMCPY_FIRES.load(Ordering::Relaxed), 1, "one dispatch");
    assert_eq!(FUSED_MEMCPY_BYTES.load(Ordering::Relaxed), 5, "moved 5 bytes");
    // The model clock advanced by the full charge (chunked publisher).
    let after = crate::system::INSTRUCTION_COUNT.load(Ordering::Relaxed);
    assert!(after - before >= 16, "virtual clock published, got {}", after - before);
}

/// Bulk memcpy chunking: a 5000-byte run is two dispatches (4096 + 904),
/// exact charge each time, and the pointer/flags state is right between them.
#[test]
fn fused_memcpy_bulk_chunks() {
    use crate::cpu::thumb::{FUSED_MEMCPY_BYTES, FUSED_MEMCPY_FIRES};
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_MEMCPY_FIRES.swap(0, Ordering::Relaxed);
    FUSED_MEMCPY_BYTES.swap(0, Ordering::Relaxed);
    let ops: [u16; 6] = [0xF811, 0x4B01, 0xF803, 0x4F01, 0x4291, 0xD1F9];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    // Code page at 0x20004000 — the 5000-byte data pattern starts at
    // 0x20001000 and would otherwise overwrite the instructions.
    const CODE: u32 = 0x20004000;
    for (i, w) in ops.iter().enumerate() {
        mem.write16(CODE + (i as u32) * 2, *w);
    }
    for i in 0..5000u32 {
        mem.write8(0x20001000 + i, (i.wrapping_mul(37) & 0xFF) as u8);
    }
    cpu.regs.r[1] = 0x20001000;
    cpu.regs.r[2] = 0x20001000 + 5000;
    cpu.regs.r[3] = 0x200008FF; // dst base -> first store byte 0x20000900
    cpu.regs.r[15] = CODE | 1;
    let sys = crate::sys();
    let n1 = cpu.run(sys, &mut mem, 4 * 4096);
    assert_eq!(n1, 4 * 4096, "first chunk capped at 4096 bytes");
    assert_eq!(cpu.regs.r[15] & !1, CODE, "still inside the loop");
    assert_eq!(cpu.regs.r[1], 0x20001000 + 4096);
    assert_eq!(cpu.regs.r[3], 0x20000900 + 4096 - 1, "dst base = last written byte");
    assert_eq!(cpu.regs.xpsr & 0x40000000, 0, "Z clear mid-loop");
    let n2 = cpu.run(sys, &mut mem, 4 * 904);
    assert_eq!(n2, 4 * 904, "second chunk is the remainder");
    assert_eq!(cpu.regs.r[15] & !1, CODE + 12, "done");
    for i in 0..5000u32 {
        assert_eq!(mem.read8(0x20000900 + i), mem.read8(0x20001000 + i), "byte {}", i);
    }
    assert_eq!(FUSED_MEMCPY_BYTES.load(Ordering::Relaxed), 5000, "total moved");
    assert!(FUSED_MEMCPY_FIRES.load(Ordering::Relaxed) >= 2, "chunked dispatches");
}

/// Bulk memcpy must NOT reinterpret an overlapping dst>src copy: the byte
/// loop smears (read-after-write), a bulk move would not. The bulk arm has to
/// bail and the one-iteration fusion must reproduce the smear exactly.
#[test]
fn fused_memcpy_bulk_bails_on_forward_overlap() {
    use crate::cpu::thumb::{FUSED_MEMCPY_BYTES, FUSED_MEMCPY_FIRES};
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_MEMCPY_FIRES.swap(0, Ordering::Relaxed);
    FUSED_MEMCPY_BYTES.swap(0, Ordering::Relaxed);
    let ops: [u16; 6] = [0xF811, 0x4B01, 0xF803, 0x4F01, 0x4291, 0xD1F9];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    let src = [0x48u8, 0x45, 0x4C, 0x4C, 0x4F]; // HELLO
    for (i, b) in src.iter().enumerate() {
        mem.write8(0x20000100 + i as u32, *b);
    }
    cpu.regs.r[1] = 0x20000100;
    cpu.regs.r[2] = 0x20000105;
    // dst = 0x102 (overlaps src): the forward byte loop smears to H,E,H,E,H.
    cpu.regs.r[3] = 0x20000101;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    // A budget large enough that the bulk arm WOULD fire on a non-overlapping
    // copy: the bail must come from the overlap check, not the budget. The
    // exact smear below is the anti-vacuous proof — a bulk move would have
    // produced H,E,L,L,O. (The last 1-2 iterations are naturally
    // non-overlapping as the source pointer catches the end; those may take
    // the bulk path and are still exact.)
    cpu.run(sys, &mut mem, 100);
    let expect = [0x48u8, 0x45, 0x48, 0x45, 0x48];
    for (i, b) in expect.iter().enumerate() {
        assert_eq!(mem.read8(0x20000102 + i as u32), *b, "smear byte {}", i);
    }
    assert!(FUSED_MEMCPY_FIRES.load(Ordering::Relaxed) >= 3, "byte loop still fused");
}

/// Differential: the bulk arm must produce the SAME guest state as the
/// one-iteration byte-loop arm, across sizes, addresses and chunk splits.
/// The byte-loop arm is the reference (it is the validated §43 fusion, and
/// it bails to literal interpretation for anything it cannot do). Compares
/// memory, all registers, xPSR flags and the instruction charge.
#[test]
fn fused_memcpy_bulk_matches_byte_loop() {
    use crate::cpu::thumb::FUSED_MEMCPY_BYTES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    let ops: [u16; 6] = [0xF811, 0x4B01, 0xF803, 0x4F01, 0x4291, 0xD1F9];
    const CODE: u32 = 0x20004000;
    const SRC: u32 = 0x20001000;
    const DST: u32 = 0x200008FF; // base, first stored byte is DST+1
    // Sizes chosen to hit: 1, a few, exactly one chunk, chunk+1, two chunks.
    // (A r1==r2 entry is excluded on purpose: the guest copies one byte and
    // then compares SRC+1 against SRC, so it walks 4G bytes — a runaway in
    // silicon too. `fused_memcpy_bulk_declines_zero_remaining` pins the
    // guard for that entry without waiting for the walk.)
    for &count in &[1u32, 2, 7, 64, 4095, 4096, 4097, 5000] {
        let mut snap = |bulk: bool| {
            FUSED_MEMCPY_BYTES.swap(0, Ordering::Relaxed);
            let (mut cpu, mut mem) =
                boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
            for (i, w) in ops.iter().enumerate() {
                mem.write16(CODE + (i as u32) * 2, *w);
            }
            // Deterministic pattern in a disjoint data area.
            for i in 0..count {
                mem.write8(SRC + i, (i.wrapping_mul(29).wrapping_add(7) & 0xFF) as u8);
            }
            cpu.regs.r[1] = SRC;
            cpu.regs.r[2] = SRC + count;
            cpu.regs.r[3] = DST;
            cpu.regs.r[5] = 0xDEAD_BEEF; // untouched sentinel
            cpu.regs.r[15] = CODE | 1;
            let sys = crate::sys();
            let mut total = 0u32;
            let mut guard = 0u32;
            while cpu.regs.r[15] & !1 != CODE + 12 {
                guard += 1;
                assert!(guard < 200_000, "runaway count={}", count);
                // Byte path: budget 1 forces the one-iteration arm
                // (budget_left/4 == 0). Bulk: enough for the whole run.
                let b = if bulk { count.saturating_mul(4) } else { 1 };
                total += cpu.run(sys, &mut mem, b);
            }
            let mut memsnap = Vec::new();
            for i in 0..count.max(1) {
                memsnap.push(mem.read8(DST + 1 + i));
                memsnap.push(mem.read8(SRC + i));
            }
            (
                total,
                cpu.regs.r,
                cpu.regs.xpsr,
                memsnap,
                FUSED_MEMCPY_BYTES.load(Ordering::Relaxed),
            )
        };
        let byte_run = snap(false);
        let bulk_run = snap(true);
        assert_eq!(byte_run.0, bulk_run.0, "instruction charge count={}", count);
        assert_eq!(byte_run.1, bulk_run.1, "registers count={}", count);
        assert_eq!(byte_run.2, bulk_run.2, "flags count={}", count);
        assert_eq!(byte_run.3, bulk_run.3, "memory count={}", count);
        assert_eq!(byte_run.3.len(), 2 * count.max(1) as usize);
        if count > 4096 {
            assert_eq!(byte_run.4, 0, "byte reference moves no bulk bytes");
            assert_eq!(bulk_run.4, count, "bulk moved the whole run");
        }
    }
}

/// A `r1 == r2` entry is a runaway in the guest (one byte copied, then
/// `SRC+1 != SRC` forever), so the bulk arm must decline it and leave the
/// one-iteration arm to match the interpreter exactly. One dispatch is the
/// observable window: with a big budget the bulk arm would otherwise move
/// `2^32` bytes through its stack buffer.
#[test]
fn fused_memcpy_bulk_declines_zero_remaining() {
    use crate::cpu::thumb::FUSED_MEMCPY_BYTES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    let ops: [u16; 6] = [0xF811, 0x4B01, 0xF803, 0x4F01, 0x4291, 0xD1F9];
    const CODE: u32 = 0x20004000;
    const SRC: u32 = 0x20001000;
    const DST: u32 = 0x200008FF;
    let run = |budget: u32| {
        FUSED_MEMCPY_BYTES.swap(0, Ordering::Relaxed);
        let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
        for (i, w) in ops.iter().enumerate() {
            mem.write16(CODE + (i as u32) * 2, *w);
        }
        mem.write8(SRC, 0xA5);
        cpu.regs.r[1] = SRC;
        cpu.regs.r[2] = SRC; // remaining == 0 (runaway shape)
        cpu.regs.r[3] = DST;
        cpu.regs.r[15] = CODE | 1;
        let sys = crate::sys();
        let insts = cpu.run(sys, &mut mem, budget);
        (
            insts,
            cpu.regs.r[1],
            cpu.regs.r[2],
            cpu.regs.r[3],
            cpu.regs.r[4],
            cpu.regs.xpsr,
            mem.read8(DST + 1),
            FUSED_MEMCPY_BYTES.load(Ordering::Relaxed),
        )
    };
    // Budget 1 cannot reach the bulk arm: the byte reference.
    let reference = run(1);
    // Budget 4 satisfies the bulk arm's budget gate, so only the length guard
    // can keep it off. One iteration either way.
    let guarded = run(4);
    assert_eq!(reference.0, 4, "byte reference runs one iteration");
    assert_eq!(guarded.0, 4, "guarded dispatch runs one iteration");
    assert_eq!(reference.1, guarded.1, "r1 after one iteration");
    assert_eq!(reference.1, SRC + 1);
    assert_eq!(reference.2, guarded.2, "end pointer untouched");
    assert_eq!(reference.3, guarded.3, "r3 after one iteration");
    assert_eq!(reference.4, guarded.4, "Rt holds the copied byte");
    assert_eq!(reference.4, 0xA5);
    assert_eq!(reference.5, guarded.5, "flags after one iteration");
    assert_eq!(reference.6, guarded.6, "stored byte");
    assert_eq!(reference.6, 0xA5);
    assert_eq!(
        guarded.7, 0,
        "the length guard must decline a zero-length (runaway) copy"
    );
    // Across many dispatches the runaway shape keeps walking one byte per
    // iteration in the guest's own time; no chunk may ever be moved in bulk.
    let long = run(1_000);
    assert_eq!(long.0, 1_000, "runaway shape keeps executing guest iterations");
    assert_eq!(long.7, 0, "no bulk bytes for a zero-length copy");
}

/// Fused countdown-spin: [NOP][SUBS r2,#1][BNE->NOP] runs 3 iterations
/// with the fused arm live. 8 instructions total (3 fused x2 + 2 NOP),
/// fires>0 (the wrong-origin first cut NEVER fired — this assert is the
/// regression pin), exact count + flags.
#[test]
fn fused_spin_fires() {
    use crate::cpu::thumb::FUSED_SPIN_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_SPIN_FIRES.swap(0, Ordering::Relaxed);
    // NOP@P-2 / SUBS r2,#1@P / BNE->P-2@P+2 (imm=-8: origin P+6).
    let ops: [u16; 3] = [0xBF00, 0x3A01, 0xD1FC];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    cpu.regs.r[2] = 3;
    cpu.regs.r[15] = 0x20002003; // SUBS@P
    let sys = crate::sys();
    let mut n = 0u32;
    loop {
        let pc = cpu.regs.r[15] & !1;
        if pc == 0x20002000 + 6 {
            break;
        }
        assert!(n < 500, "runaway: pc={:#x}", pc);
        cpu.run(sys, &mut mem, 1);
        n += 1;
    }
    // n counts DISPATCHES: 3 fused + 2 NOP = 5. (Unfused would be 8 —
    // n==5 is itself the fusion proof; fires==3 pins it directly.)
    assert_eq!(n, 5, "fused spin dispatch count");
    assert_eq!(cpu.regs.r[2], 0, "countdown exhausted");
    assert_ne!(cpu.regs.xpsr & 0x40000000, 0, "Z set at exit");
    assert!(
        FUSED_SPIN_FIRES.load(Ordering::Relaxed) == 3,
        "all 3 iters must fuse (else the origin regressed)"
    );
}

/// Fused stack-counter loop (blinky's delay loop): LDR/ADDS/STR/LDR/
/// CMP.W/BLT, six instructions per iteration. Two iterations from 3998
/// exit at 4000; fires==2 proves the shape was recognized (without the
/// fuse this would need 12 plain dispatches), flags/counter/pc exact.
#[test]
fn fused_memcntdn_fires() {
    use crate::cpu::thumb::FUSED_MEMCOUNT_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_MEMCOUNT_FIRES.swap(0, Ordering::Relaxed);
    // LDR r3,[sp,#4] / ADDS r3,#1 / STR r3,[sp,#4] / LDR r3,[sp,#4] /
    // CMP.W r3,#4000 / BLT -> P (imm=-16: origin P+16).
    let ops: [u16; 7] = [0x9B01, 0x3301, 0x9301, 0x9B01, 0xF5B3, 0x6F7A, 0xDBF8];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    mem.write16(0x2000200E, 0xBF00); // NOP after the loop
    mem.write32(0x20000104, 3998);
    cpu.regs.r[13] = 0x20000100;
    cpu.regs.r[15] = 0x20002001; // loop top (Thumb)
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 13); // 2 fused iterations (12) + NOP
    assert_eq!(mem.read32(0x20000104), 4000, "counter reached the limit");
    assert_eq!(cpu.regs.r[3], 4000, "Rt holds the last loaded value");
    assert_ne!(cpu.regs.xpsr & 0x40000000, 0, "Z set by final CMP");
    assert_eq!(cpu.regs.r[15] & !1, 0x20002010, "fell through past the NOP");
    // One fused dispatch covers BOTH iterations (12 charged instructions)
    // — that is the fusion; an unfused run would dispatch 12 times.
    assert_eq!(
        FUSED_MEMCOUNT_FIRES.load(Ordering::Relaxed),
        1,
        "both iterations must fuse in one dispatch"
    );
}

/// TB-active gate: with the driver flag on, the stack-counter fusion
/// stands down (identical end state via plain dispatches, fires==0);
/// clearing it restores fusion (fires==1). Pins the submit-starvation
/// fix from the Round-5 analysis.
#[test]
fn tb_active_gates_memcntdn_fusion() {
    use crate::cpu::thumb::FUSED_MEMCOUNT_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_MEMCOUNT_FIRES.swap(0, Ordering::Relaxed);
    let ops: [u16; 7] = [0x9B01, 0x3301, 0x9301, 0x9B01, 0xF5B3, 0x6F7A, 0xDBF8];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    mem.write16(0x2000200E, 0xBF00); // NOP after the loop
    mem.write32(0x20000104, 3998);
    cpu.regs.r[13] = 0x20000100;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    crate::cpu::set_tb_active(true);
    cpu.run(sys, &mut mem, 13); // 2 iterations unfused (12 inst) + NOP
    assert_eq!(mem.read32(0x20000104), 4000, "gated: counter still reaches limit");
    assert_eq!(
        FUSED_MEMCOUNT_FIRES.load(Ordering::Relaxed), 0,
        "gated: fusion must not fire"
    );
    crate::cpu::set_tb_active(false);
    mem.write32(0x20000104, 3998);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 13);
    assert_eq!(
        FUSED_MEMCOUNT_FIRES.load(Ordering::Relaxed), 1,
        "ungated: fusion fires again"
    );
}

/// Fused flag-poll: [LDR r3,[r2,#0]][LSLS r4,r3,#24][BPL->top] spins taken
/// (N=0) then exits on a bit7-set byte (N=1). Both directions, fires>0.
#[test]
fn fused_poll_fires() {
    use crate::cpu::thumb::FUSED_POLL_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_POLL_FIRES.swap(0, Ordering::Relaxed);
    // LDR r3,[r2,#0]=0x6813 / LSLS r4,r3,#24=0x061C / BPL->P=0xD5FC.
    let ops: [u16; 3] = [0x6813, 0x061C, 0xD5FC];
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    // Taken case: byte bit7 clear -> N=0 -> BPL loops.
    mem.write32(0x20000100, 0x00000000);
    cpu.regs.r[2] = 0x20000100;
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6); // 2 fused iters (3 each)
    assert_eq!(cpu.regs.r[15] & !1, 0x20002000, "still polling");
    assert_eq!(cpu.regs.r[4], 0, "shifted value");
    assert!(
        FUSED_POLL_FIRES.load(Ordering::Relaxed) == 2,
        "both iters must fuse"
    );
    // Exit case: byte bit7 set -> N=1 -> BPL falls through.
    FUSED_POLL_FIRES.swap(0, Ordering::Relaxed);
    mem.write32(0x20000100, 0x00000080);
    cpu.regs.r[15] = 0x20002001;
    cpu.run(sys, &mut mem, 3); // 1 fused iter
    assert_eq!(cpu.regs.r[15] & !1, 0x20002006, "poll exit falls to P+6");
    assert_eq!(cpu.regs.r[4], 0x80000000, "shifted bit31");
    assert!(
        FUSED_POLL_FIRES.load(Ordering::Relaxed) == 1,
        "exit iter must fuse"
    );
}

/// Fused audio sample loop (audio_play_test body @poll top): poll triple
/// + CMP/UXTB/STR/BEQ/LDRH.W/ADDS/B bulk-executed arm-for-arm. Oracle =
/// the same shape unfused (debug STEP_ONE stands every fusion down);
/// regs/xpsr/cycles/DR-cell must match exactly in the bulk, exit-beq and
/// poll-never-ready phases. Encodings mirror the guest bytes verbatim
/// (LDR r3,[r4,#8] / LSLS r3,r3,#30 / BPL P / CMP r0,r2 / UXTB r3,r2 /
/// STR r1,[r4,#12] / BEQ exit / LDRH.W r1,[r12,r3,lsl#1] / ADDS r2,#1 / B P).
#[test]
fn fused_audioloop_bulk_exit_poll_exact() {
    use crate::cpu::thumb::FUSED_AUDIOLOOP_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    const OPS: [u16; 11] = [0x68A3, 0x079B, 0xD5FC, 0x4290, 0xB2D3, 0x60E1, 0xD003, 0xF83C, 0x1013, 0x3201, 0xE7F4];
    fn setup(cpu: &mut Cpu, mem: &mut FlatMemory, sr: u32, end: u32) {
        for (i, w) in OPS.iter().enumerate() {
            mem.write16(0x20002000 + (i as u32) * 2, *w);
        }
        mem.write32(0x20000108, sr);
        mem.write32(0x2000010C, 0xDEAD);
        for i in 0..256u32 {
            mem.write16(0x20000200 + i * 2, (0x1000 + i) as u16);
        }
        cpu.regs.r[4] = 0x20000100;
        cpu.regs.r[12] = 0x20000200;
        cpu.regs.r[1] = 0x1111;
        cpu.regs.r[2] = 0;
        cpu.regs.r[0] = end;
        cpu.regs.r[3] = 0xFFFF;
        cpu.regs.r[15] = 0x20002001;
    }
    fn phase(fused: bool, budget: u32, sr: u32, end: u32) -> (Cpu, FlatMemory, u64) {
        let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
        setup(&mut cpu, &mut mem, sr, end);
        let sys = crate::sys();
        let cyc0 = cpu.cycles;
        if !fused {
            crate::debug_fabric::set_step_one(true);
        }
        let done = cpu.run(sys, &mut mem, budget);
        if !fused {
            crate::debug_fabric::set_step_one(false);
        }
        assert_eq!(done, budget, "budget must execute fully");
        no_fault(&cpu, &mem);
        let d = cpu.cycles - cyc0;
        (cpu, mem, d)
    }
    // Bulk: 200 insns = 20 samples (poll succeeds first try), one dispatch.
    FUSED_AUDIOLOOP_FIRES.swap(0, Ordering::Relaxed);
    let (cf, mf, cyf) = phase(true, 200, 2, 100000);
    assert!(FUSED_AUDIOLOOP_FIRES.load(Ordering::Relaxed) >= 1, "audioloop fusion must fire");
    assert_eq!(cf.regs.r[15] & !1, 0x20002000, "back at poll top after 20 samples");
    assert_eq!(cf.regs.r[2], 20, "counter advanced per sample");
    assert_eq!(cf.regs.r[1], 0x1013, "next sample loaded from table[19]");
    assert_eq!(mf.read32(0x2000010C), 0x1012, "last stored sample is table[18]");
    FUSED_AUDIOLOOP_FIRES.swap(0, Ordering::Relaxed);
    let (cu, mu, cyu) = phase(false, 200, 2, 100000);
    assert_eq!(FUSED_AUDIOLOOP_FIRES.load(Ordering::Relaxed), 0, "unfused oracle must not fuse");
    assert_eq!(cf.regs.r, cu.regs.r, "regs exact vs unfused");
    assert_eq!(cf.regs.xpsr, cu.regs.xpsr, "flags exact vs unfused");
    assert_eq!(cyf, cyu, "cycles exact vs unfused");
    assert_eq!(cyf, 200);
    assert_eq!(mf.read32(0x2000010C), mu.read32(0x2000010C));
    // Exit-beq: end=5 exits on the 6th sample (57 insns), sample not advanced.
    let (cf, mf, cyf) = phase(true, 57, 2, 5);
    assert_eq!(cf.regs.r[15] & !1, 0x20002016, "exit target reached");
    assert_eq!(cf.regs.r[2], 5);
    assert_eq!(cf.regs.r[1], 0x1004, "r1 holds the just-stored sample");
    assert_eq!(mf.read32(0x2000010C), 0x1004);
    let (cu, mu, cyu) = phase(false, 57, 2, 5);
    assert_eq!(cf.regs.r, cu.regs.r, "exit regs exact vs unfused");
    assert_eq!(cf.regs.xpsr, cu.regs.xpsr, "exit flags exact vs unfused");
    assert_eq!(cyf, cyu);
    assert_eq!(mf.read32(0x2000010C), mu.read32(0x2000010C));
    // Poll never ready: 99 insns = 33 poll attempts, budget stops at top.
    FUSED_AUDIOLOOP_FIRES.swap(0, Ordering::Relaxed);
    let (cf, _mf, cyf) = phase(true, 99, 0, 100000);
    assert!(FUSED_AUDIOLOOP_FIRES.load(Ordering::Relaxed) >= 1, "poll phase fused");
    assert_eq!(cf.regs.r[15] & !1, 0x20002000, "still polling at budget end");
    assert_eq!(cf.regs.r[3], 0, "last poll shift result");
    let (cu, _mu, cyu) = phase(false, 99, 0, 100000);
    assert_eq!(cf.regs.r, cu.regs.r, "poll regs exact vs unfused");
    assert_eq!(cf.regs.xpsr, cu.regs.xpsr, "poll flags exact vs unfused");
    assert_eq!(cyf, cyu);
}

/// Delivery yield: the bulk charges while the IRQ is BASEPRI-masked, but
/// yields so the handler runs once unmasked (selfbranch pin shape).
#[test]
fn fused_audioloop_yields_to_ready_irq() {
    use crate::cpu::thumb::FUSED_AUDIOLOOP_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let ops: [u16; 11] = [0x68A3, 0x079B, 0xD5FC, 0x4290, 0xB2D3, 0x60E1, 0xD003, 0xF83C, 0x1013, 0x3201, 0xE7F4];
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002000 + (i as u32) * 2, *w);
    }
    mem.write32(0x20000108, 2);
    for i in 0..256u32 {
        mem.write16(0x20000200 + i * 2, (0x1000 + i) as u16);
    }
    cpu.regs.r[4] = 0x20000100;
    cpu.regs.r[12] = 0x20000200;
    cpu.regs.r[1] = 0x1111;
    cpu.regs.r[0] = 100000;
    cpu.regs.r[15] = 0x20002001;
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x2); // ISER0: IRQ1 only
    mem.write32(0xE000E400, 0x00004000); // IPR0: B=0x40
    let sys = crate::sys();
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    FUSED_AUDIOLOOP_FIRES.swap(0, Ordering::Relaxed);
    cpu.regs.basepri = 0x40; // masked
    cpu.run(sys, &mut mem, 5000);
    assert_eq!(mem.read32(0x20001004), 0, "masked: handler must not run");
    assert!(FUSED_AUDIOLOOP_FIRES.load(Ordering::Relaxed) >= 1, "masked loop bulk-charges");
    cpu.regs.basepri = 0; // unmask
    cpu.run(sys, &mut mem, 5000);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001004), 1, "unmasked: handler runs within budget");
}

/// ART accounting through the bulk charge equals unfused execution
/// (STEP_ONE oracle; strict mode would fault the wide LDRH.W).
#[test]
fn art_fused_audioloop_matches_unfused() {
    use crate::cpu::thumb::FUSED_AUDIOLOOP_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    let ops: [u16; 11] = [0x68A3, 0x079B, 0xD5FC, 0x4290, 0xB2D3, 0x60E1, 0xD003, 0xF83C, 0x1013, 0x3201, 0xE7F4];
    let code: Vec<(u32, u16)> = ops.iter().enumerate().map(|(i, w)| (0x08001000 + (i as u32) * 2, *w)).collect();
    let setup = |cpu: &mut Cpu, mem: &mut FlatMemory| {
        mem.write32(0x20000108, 2);
        for i in 0..256u32 {
            mem.write16(0x20000200 + i * 2, (0x1000 + i) as u16);
        }
        cpu.regs.r[4] = 0x20000100;
        cpu.regs.r[12] = 0x20000200;
        cpu.regs.r[1] = 0x1111;
        cpu.regs.r[0] = 100000;
    };
    FUSED_AUDIOLOOP_FIRES.swap(0, Ordering::Relaxed);
    let (df, pf) = art_run_ex(&code, 0x08001000, 100, 0x305, false, false, &setup);
    assert!(FUSED_AUDIOLOOP_FIRES.load(Ordering::Relaxed) >= 1, "fused arm must fire");
    assert_eq!(pf, (0x08001000 | 1) as u64, "back at poll top after 10 samples");
    assert!(df > 100, "LATENCY=5 must charge stalls: {df}");
    FUSED_AUDIOLOOP_FIRES.swap(0, Ordering::Relaxed);
    crate::debug_fabric::set_step_one(true);
    let (du, pu) = art_run_ex(&code, 0x08001000, 100, 0x305, false, false, &setup);
    crate::debug_fabric::set_step_one(false);
    assert_eq!(FUSED_AUDIOLOOP_FIRES.load(Ordering::Relaxed), 0, "unfused oracle must not fire");
    assert_eq!(du, df, "unfused ART delta must equal fused");
    assert_eq!(pu, pf);
    let (df, _) = art_run_ex(&code, 0x08001000, 100, 0, false, false, &setup);
    assert_eq!(df, 100, "latency 0: delta == insts");
}

/// Fused Arduino delay() tail: [BL yield][BL getCurrentMillis]
/// [SUBS r3,r0,r5][CMP r3,r4][BCC -> top], with the REAL core encodings
/// (yield = bx lr; getCurrentMillis = b.w HAL_GetTick; HAL_GetTick =
/// ldr r3,[pc,#4] / ldr r0,[r3] / bx lr — objdump of
/// arduino_board.ino.elf). One fused dispatch must execute the whole
/// 10-instruction iteration (2 BL + 1 bx + B.W + 2 ldr + bx + SUBS +
/// CMP + BCC) with exact regs/flags/LR; fires==1 per iteration is the
/// anti-vacuous pin (a declined shape would leave fires==0).
#[test]
fn fused_delay_fires() {
    use crate::cpu::thumb::FUSED_DELAY_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_DELAY_FIRES.swap(0, Ordering::Relaxed);
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let p = 0x20002000u32;
    // Loop: BL yield / BL getNow / SUBS r3,r0,r5 / CMP r3,r4 / BCC->P / NOP
    let loop_ops: [u16; 7] = [0xF000, 0xF87E, 0xF000, 0xF884, 0x1B43, 0x42A3, 0xD3F8];
    for (i, w) in loop_ops.iter().enumerate() {
        mem.write16(p + (i as u32) * 2, *w);
    }
    mem.write16(p + 14, 0xBF00); // NOP after the loop
    // yield @0x20002100: bx lr
    mem.write16(0x20002100, 0x4770);
    // getCurrentMillis @0x20002110: b.w HAL_GetTick
    mem.write16(0x20002110, 0xF000);
    mem.write16(0x20002112, 0xB806);
    // HAL_GetTick @0x20002120: ldr r3,[pc,#4] / ldr r0,[r3,#0] / bx lr / nop / lit
    mem.write16(0x20002120, 0x4B01);
    mem.write16(0x20002122, 0x6818);
    mem.write16(0x20002124, 0x4770);
    mem.write16(0x20002126, 0xBF00);
    mem.write32(0x20002128, 0x200001AC); // literal: &tick (Align(H+4,4)+4 = H+8)
    mem.write32(0x200001AC, 1004); // tick var: start(1000) + 4
    cpu.regs.r[5] = 1000; // start millis
    cpu.regs.r[4] = 5; // delay ms
    cpu.regs.r[15] = p | 1;
    let sys = crate::sys();
    // Iteration 1: now-start = 4 < 5 -> BCC taken, back to loop top.
    let done = cpu.run(sys, &mut mem, 10);
    assert_eq!(done, 10, "one iteration = 10 guest insns");
    assert_eq!(cpu.regs.r[3], 4, "r3 = now - start");
    assert_eq!(cpu.regs.r[0], 1004, "r0 = tick load");
    assert_eq!(cpu.regs.r[15] & !1, p, "BCC taken back to loop top");
    assert_eq!(cpu.regs.r[14], (p + 8) | 1, "LR = BL2 return (unfused end state)");
    assert_eq!(
        FUSED_DELAY_FIRES.load(Ordering::Relaxed), 1,
        "iteration must fuse (BL-leaf shape)"
    );
    // Iteration 2: tick reaches the deadline -> fall through.
    mem.write32(0x200001AC, 1005);
    let done = cpu.run(sys, &mut mem, 10);
    assert_eq!(done, 10);
    assert_eq!(cpu.regs.r[3], 5);
    assert_eq!(cpu.regs.r[15] & !1, p + 14, "BCC not taken: exit past loop");
    assert_eq!(FUSED_DELAY_FIRES.load(Ordering::Relaxed), 2);
    // Negative pin: a non-leaf callee (BL inside the leaf) must decline.
    mem.write16(0x20002110, 0xF000);
    mem.write16(0x20002112, 0xF87E); // getNow now BLs yield (nested call)
    cpu.regs.r[15] = p | 1;
    let before = FUSED_DELAY_FIRES.load(Ordering::Relaxed);
    cpu.run(sys, &mut mem, 1); // executes BL1 unfused
    assert_eq!(
        FUSED_DELAY_FIRES.load(Ordering::Relaxed), before,
        "nested-call leaf must decline the fusion"
    );
}

/// Shared-memory translation, slice 1: region buffers never move at
/// runtime. Growth happens only in load()/map_extra() (setup time);
/// runtime writes never grow (unmapped writes BusFault instead). So a
/// stable layout_version + stable buffer pointers across a run PROVES
/// baked region addresses stay valid — the load-bearing assumption for
/// deleting the mirror. If this test ever fails, translations must pin
/// (reserve upfront) instead of merely version-guarding.
#[test]
fn layout_version_bumps_on_grow_only() {
    let _g = lock_boot();
    let (cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    let _ = cpu;
    let v0 = mem.layout_version;
    let flash_p0 = mem.flash.as_ptr() as usize;
    let ram_p0 = mem.ram.as_ptr() as usize;
    // Plain stores (all paths: RAM fast, RAM slow, periph-drop,
    // flash-program-attempt) must NOT bump the layout version.
    mem.write8(0x20000000, 0x11);
    mem.write16(0x20000002, 0x2233);
    mem.write32(0x20000004, 0x44556677);
    mem.write8(0x50000000, 0xFF); // periph: model call, no buffer
    assert_eq!(mem.layout_version, v0, "plain stores keep layout");
    assert_eq!(mem.flash.as_ptr() as usize, flash_p0, "flash stable");
    assert_eq!(mem.ram.as_ptr() as usize, ram_p0, "ram stable");
    // Growth bumps: new region, forward push, backward insert.
    mem.map_extra(0xC0000000, 4096);
    assert!(mem.layout_version > v0, "map_extra bumps");
    let v1 = mem.layout_version;
    mem.load(&[0xAA], 0xC0001000); // forward push past the end
    assert!(mem.layout_version > v1, "forward growth bumps");
    let v2 = mem.layout_version;
    mem.load(&[0xBB], 0xBFFFFFFF); // backward insert
    assert!(mem.layout_version > v2, "backward growth bumps");
    // Untouched regions stay put across others' growth.
    assert_eq!(mem.flash.as_ptr() as usize, flash_p0, "flash stable across grows");
    assert_eq!(mem.ram.as_ptr() as usize, ram_p0, "ram stable across grows");
}

/// The heavyweight stability proof: DOOM boots (megabyte WAD/EXTRAM
/// mapping = many version bumps) then runs 5M instructions with ZERO
/// layout change and ZERO buffer moves. If this holds, runtime-baked
/// addresses are sound for the heaviest firmware shipped.
#[test]
fn layout_stable_across_doom_run() {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot_doom();
    let sys = crate::sys();
    // Settle past boot mapping (any late growth happens here, if at all).
    cpu.run(sys, &mut mem, 1_000_000);
    let v = mem.layout_version;
    let flash_p = mem.flash.as_ptr() as usize;
    let ram_p = mem.ram.as_ptr() as usize;
    let extras: Vec<(u32, usize, usize)> = mem
        .extra
        .iter()
        .map(|r| (r.base, r.data.as_ptr() as usize, r.data.len()))
        .collect();
    cpu.run(sys, &mut mem, 5_000_000);
    assert_eq!(mem.layout_version, v, "no growth during doom run");
    assert_eq!(mem.flash.as_ptr() as usize, flash_p, "flash pinned");
    assert_eq!(mem.ram.as_ptr() as usize, ram_p, "ram pinned");
    assert_eq!(mem.extra.len(), extras.len(), "no new regions");
    for (r, (base, ptr, len)) in mem.extra.iter().zip(extras.iter()) {
        assert_eq!(r.base, *base, "extra base stable");
        assert_eq!(r.data.as_ptr() as usize, *ptr, "extra buffer pinned");
        assert_eq!(r.data.len(), *len, "extra len stable");
    }
}

// ---- ART-lite fetch stalls + oscillator ppm pins ----
//
// Both features act ONLY on the cycle publication (INSTRUCTION_COUNT):
// executed-instruction accounting (`done`, budgets) is untouched, so the
// pins measure (published delta - executed insts) = stalls, and the
// ppm-scaled delta. They hold BOOT_LOCK across boot+run (run() is the
// only publisher; the gate also runs --test-threads=1), and restore the
// process-global ppm/ACR mirror before asserting.

const FLASH_ACR_ADDR: u32 = 0x4002_3C00;

fn art_run(code: &[(u32, u16)], start: u32, budget: u32, acr: u32, ppm: i32) -> (u64, Cpu) {
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for &(addr, hw) in code {
        mem.load(&hw.to_le_bytes(), addr);
    }
    let sys = crate::sys();
    sys.p.write(sys, FLASH_ACR_ADDR, 4, acr);
    crate::system::set_clock_ppm(ppm);
    cpu.regs.r[15] = start | 1;
    let before = crate::system::instruction_count();
    let done = cpu.run(sys, &mut mem, budget);
    let delta = crate::system::instruction_count() - before;
    // Restore globals BEFORE asserts so a failure cannot leak into the
    // next test (both are process-global).
    crate::system::set_clock_ppm(0);
    sys.p.write(sys, FLASH_ACR_ADDR, 4, 0);
    assert!(cpu.fault.is_none(), "art pin faulted: {:?}", cpu.fault);
    assert_eq!(done, budget, "budget must execute fully");
    (delta, cpu)
}

#[test]
fn art_latency_prefetch_and_zero() {
    let _g = lock_boot();
    // NOP sled: 64 halfwords (128B = 8 lines L0..L7) then `b .` in L8.
    let mut sled: Vec<(u32, u16)> = (0..64u32).map(|i| (0x0800_1000 + i * 2, 0xBF00u16)).collect();
    sled.push((0x0800_1080, 0xE7FE)); // b .
    let n = 200u32;
    // LATENCY=5 + PRFTEN|ICEN: only the first line misses (+5); every
    // following line arrives prefetched.
    let (d, _) = art_run(&sled, 0x0800_1000, n, 0x305, 0);
    assert_eq!(d, n as u64 + 5, "prefetch on: one miss total");
    // LATENCY=5 + ICEN, no prefetch: every new line misses (9 lines).
    let (d, _) = art_run(&sled, 0x0800_1000, n, 0x205, 0);
    assert_eq!(d, n as u64 + 45, "prefetch off: 9 lines x 5");
    // LATENCY=0 (reset state): bit-identical to no ART model.
    let (d, _) = art_run(&sled, 0x0800_1000, n, 0, 0);
    assert_eq!(d, n as u64, "latency 0: zero stalls");
}

/// Fused self-branch spin (`b .`): one dispatch bulk-charges the whole
/// budget with pc/flags/registers/cycles exact (heavyexec census:
/// comprehensive_test_f413 + arduino f767 steady state = 100% this PC).
#[test]
fn fused_selfbranch_b_spin_bulk_exact() {
    use crate::cpu::thumb::FUSED_SELFBRANCH_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_SELFBRANCH_FIRES.swap(0, Ordering::Relaxed);
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write16(0x20002000, 0xE7FE); // b .
    cpu.regs.r[15] = 0x20002001;
    cpu.regs.r[0] = 0xDEADBEEF;
    cpu.regs.xpsr |= 0xF0000000; // N/Z/C/V all set — branch must not touch them
    let xpsr0 = cpu.regs.xpsr;
    let cyc0 = cpu.cycles;
    let sys = crate::sys();
    let done = cpu.run(sys, &mut mem, 100000);
    assert_eq!(done, 100000, "budget fully charged");
    assert_eq!(cpu.regs.r[15] & !1, 0x20002000, "pc stays at the spin");
    assert_eq!(cpu.regs.xpsr, xpsr0, "flags untouched by the spin");
    assert_eq!(cpu.regs.r[0], 0xDEADBEEF, "registers untouched");
    assert_eq!(cpu.cycles - cyc0, 100000, "cycle charge exact");
    assert!(
        FUSED_SELFBRANCH_FIRES.load(Ordering::Relaxed) >= 1,
        "fused arm must fire (else this pin is vacuous)"
    );
}

/// Taken B.cond self-branch spins bulk-charged; not-taken falls through
/// exactly once through the normal path (no fusion fire).
#[test]
fn fused_selfbranch_bcond_taken_and_fallthrough() {
    use crate::cpu::thumb::FUSED_SELFBRANCH_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write16(0x20002000, 0xD1FE); // bne .
    mem.write16(0x20002002, 0xBF00); // nop (fallthrough target)
    let sys = crate::sys();
    // Z=0 -> BNE taken: spin.
    FUSED_SELFBRANCH_FIRES.swap(0, Ordering::Relaxed);
    cpu.regs.r[15] = 0x20002001;
    cpu.regs.xpsr &= !0x40000000;
    let done = cpu.run(sys, &mut mem, 50000);
    assert_eq!(done, 50000);
    assert_eq!(cpu.regs.r[15] & !1, 0x20002000, "taken spin stays");
    assert!(FUSED_SELFBRANCH_FIRES.load(Ordering::Relaxed) >= 1, "taken spin fused");
    // Z=1 -> BNE not taken: one normal dispatch, pc = fallthrough.
    FUSED_SELFBRANCH_FIRES.swap(0, Ordering::Relaxed);
    cpu.regs.xpsr |= 0x40000000;
    let done = cpu.run(sys, &mut mem, 1);
    assert_eq!(done, 1);
    assert_eq!(cpu.regs.r[15] & !1, 0x20002002, "not-taken falls through");
    assert_eq!(FUSED_SELFBRANCH_FIRES.load(Ordering::Relaxed), 0, "no fusion on fallthrough");
}

/// Wide B.W self-branch (F7FF BFFE = b.w ., offset -4) spins bulk-charged.
#[test]
fn fused_selfbranch_bw_spin() {
    use crate::cpu::thumb::FUSED_SELFBRANCH_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_SELFBRANCH_FIRES.swap(0, Ordering::Relaxed);
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    mem.write16(0x20002000, 0xF7FF);
    mem.write16(0x20002002, 0xBFFE);
    cpu.regs.r[15] = 0x20002001;
    let sys = crate::sys();
    let done = cpu.run(sys, &mut mem, 70000);
    assert_eq!(done, 70000, "wide budget fully charged");
    assert_eq!(cpu.regs.r[15] & !1, 0x20002000, "wide spin stays");
    assert!(
        FUSED_SELFBRANCH_FIRES.load(Ordering::Relaxed) >= 1,
        "wide fused arm must fire"
    );
}

/// Delivery yield (basepri shape): the spin bulk-charges while the IRQ
/// is masked, but must yield the dispatch the moment it becomes
/// deliverable so the handler enters within the caller's budget.
#[test]
fn fused_selfbranch_yields_to_ready_irq() {
    use crate::cpu::thumb::FUSED_SELFBRANCH_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&irq_test_image(false));
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000E100, 0x2); // ISER0: IRQ1 only
    mem.write32(0xE000E400, 0x00004000); // IPR0: B=0x40
    sys.p.nvic.borrow_mut().set_intr_pending(1);
    FUSED_SELFBRANCH_FIRES.swap(0, Ordering::Relaxed);
    cpu.regs.basepri = 0x40; // masked
    cpu.run(sys, &mut mem, 5000);
    assert_eq!(mem.read32(0x20001004), 0, "masked: handler must not run");
    assert!(
        FUSED_SELFBRANCH_FIRES.load(Ordering::Relaxed) >= 1,
        "masked spin bulk-charges"
    );
    cpu.regs.basepri = 0; // unmask
    cpu.run(sys, &mut mem, 5000);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x20001004), 1, "unmasked: handler runs within budget");
}

/// ART accounting through the bulk charge: spin fetches after the entry
/// miss are line hits (prefetch on) — delta = budget + one miss, exactly
/// as the unfused sled pin measures (art_latency_prefetch_and_zero).
#[test]
fn fused_selfbranch_art_stalls_exact() {
    let _g = lock_boot();
    let mut sled: Vec<(u32, u16)> = (0..64u32).map(|i| (0x0800_1000 + i * 2, 0xBF00u16)).collect();
    sled.push((0x0800_1080, 0xE7FE)); // b .
    let n = 5000u32;
    let (d, cpu) = art_run(&sled, 0x0800_1000, n, 0x305, 0);
    assert_eq!(d, n as u64 + 5, "prefetch on: one miss total across the bulk spin");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_1080, "parked at the spin");
}

/// strict16 fusion admission (ardtail lane): under m0_strict the
/// pure-16-bit fusions fire exactly as unfused-tight — selfbranch
/// bulk (done/cycles/pc exact), the poll triple, and the countdown
/// spin — mirroring the §313 strict16 TB classify law. Wide shapes
/// (B.W self-branch here; memcntdn/memcpy/delay/audioloop/backedge by
/// the same mod.rs gate) stay interpreted so strict faults stay loud.
#[test]
fn strict16_fusions_fire_selfbranch_poll_spin() {
    use crate::cpu::thumb::{FUSED_POLL_FIRES, FUSED_SELFBRANCH_FIRES, FUSED_SPIN_FIRES};
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    cpu.m0_strict = true;
    let sys = crate::sys();
    // Self-branch bulk under strict.
    mem.write16(0x20002000, 0xE7FE); // b .
    cpu.regs.r[15] = 0x20002001;
    cpu.regs.r[0] = 0xDEADBEEF;
    let cyc0 = cpu.cycles;
    FUSED_SELFBRANCH_FIRES.swap(0, Ordering::Relaxed);
    let done = cpu.run(sys, &mut mem, 50000);
    assert_eq!(done, 50000, "strict selfbranch budget fully charged");
    assert_eq!(cpu.regs.r[15] & !1, 0x20002000, "pc stays at the spin");
    assert_eq!(cpu.regs.r[0], 0xDEADBEEF, "registers untouched");
    assert_eq!(cpu.cycles - cyc0, 50000, "cycle charge exact under strict");
    assert!(
        FUSED_SELFBRANCH_FIRES.load(Ordering::Relaxed) >= 1,
        "strict16 selfbranch must fire (else this pin is vacuous)"
    );
    // Poll triple under strict (shape mirrors fused_poll_fires).
    let ops: [u16; 3] = [0x6813, 0x061C, 0xD5FC];
    for (i, w) in ops.iter().enumerate() {
        mem.write16(0x20002010 + (i as u32) * 2, *w);
    }
    mem.write32(0x20000100, 0x00000000);
    cpu.regs.r[2] = 0x20000100;
    cpu.regs.r[15] = 0x20002011;
    FUSED_POLL_FIRES.swap(0, Ordering::Relaxed);
    cpu.run(sys, &mut mem, 6);
    assert_eq!(cpu.regs.r[15] & !1, 0x20002010, "strict poll still polling");
    assert_eq!(
        FUSED_POLL_FIRES.load(Ordering::Relaxed),
        2,
        "strict16 poll must fire both iters"
    );
    mem.write32(0x20000100, 0x00000080);
    cpu.regs.r[15] = 0x20002011;
    FUSED_POLL_FIRES.swap(0, Ordering::Relaxed);
    cpu.run(sys, &mut mem, 3);
    assert_eq!(cpu.regs.r[15] & !1, 0x20002016, "strict poll exit falls to P+6");
    assert_eq!(cpu.regs.r[4], 0x80000000, "shifted bit31");
    assert_eq!(FUSED_POLL_FIRES.load(Ordering::Relaxed), 1, "exit iter fused");
    // Countdown spin under strict (shape mirrors fused_spin_fires).
    let sops: [u16; 3] = [0xBF00, 0x3A01, 0xD1FC];
    for (i, w) in sops.iter().enumerate() {
        mem.write16(0x20002020 + (i as u32) * 2, *w);
    }
    cpu.regs.r[2] = 3;
    cpu.regs.r[15] = 0x20002023; // SUBS@P
    FUSED_SPIN_FIRES.swap(0, Ordering::Relaxed);
    let mut n = 0u32;
    loop {
        let pc = cpu.regs.r[15] & !1;
        if pc == 0x20002020 + 6 {
            break;
        }
        assert!(n < 500, "runaway: pc={:#x}", pc);
        cpu.run(sys, &mut mem, 1);
        n += 1;
    }
    assert_eq!(n, 5, "strict fused spin dispatch count (unfused would be 8)");
    assert_eq!(cpu.regs.r[2], 0, "countdown exhausted");
    assert_ne!(cpu.regs.xpsr & 0x40000000, 0, "Z set at exit");
    assert_eq!(
        FUSED_SPIN_FIRES.load(Ordering::Relaxed),
        3,
        "strict16 spin must fire all 3 iters"
    );
}

/// Wide B.W self-branch under m0_strict: never fused — the strict
/// interpreter faults it to HardFault with the stacked PC at the B.W,
/// exactly like MOVW (m0_strict_movw_hardfault law).
#[test]
fn strict16_wide_selfbranch_not_fused_hardfaults() {
    use crate::cpu::thumb::FUSED_SELFBRANCH_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    FUSED_SELFBRANCH_FIRES.swap(0, Ordering::Relaxed);
    // b.w . (F7FF BFFE); b.n . (unreached fallthrough padding)
    let main: [u16; 3] = [0xF7FF, 0xBFFE, 0xE7FE];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 1);
    assert_eq!(
        FUSED_SELFBRANCH_FIRES.load(Ordering::Relaxed),
        0,
        "wide selfbranch fused under strict"
    );
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "HardFault handler did not run exactly once");
    assert_eq!(cpu.ipsr, 3, "not in HardFault handler");
    let (spc, _) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0100, "stacked PC is not the B.W address");
}

#[test]
fn art_branch_miss_repeat_hit_free() {
    let _g = lock_boot();
    // A=0x08001000: b B(0x08001040); B: nop; nop; b A. Body = 4 insts.
    // A and B are never each other's prefetched next line, so every
    // arrival misses (+5 x2 per iter); the NOP fetches inside B's line
    // hit the buffered line (free). 25 iters = 100 insts, 250 stalls.
    let code: [(u32, u16); 4] = [
        (0x0800_1000, 0xE01E), // b +0x3C -> 0x1040
        (0x0800_1040, 0xBF00), // nop
        (0x0800_1042, 0xBF00), // nop
        (0x0800_1044, 0xE7DC), // b -0x48 -> 0x1000
    ];
    let n = 100u32;
    let (d, cpu) = art_run(&code, 0x0800_1000, n, 0x305, 0);
    assert_eq!(d, n as u64 + 250, "branch loop: 2 misses x 25 iters x 5");
    let pc = cpu.regs.r[15] & !1;
    assert!(pc == 0x0800_1000 || (0x0800_1040..0x0800_1046).contains(&pc), "pc in loop: {pc:08x}");
}

#[test]
fn ppm_scales_publication_only() {
    let _g = lock_boot();
    let sled: [(u32, u16); 2] = [(0x0800_1000, 0xBF00), (0x0800_1002, 0xE7FE)];
    // +100000 ppm (10%): published delta over 100000 insts = exactly
    // 110000 (fractional carry telescopes from a fresh Cpu).
    let n = 100_000u32;
    let (d, _) = art_run(&sled, 0x0800_1000, n, 0, 100_000);
    assert_eq!(d, 110_000, "ppm +10% scales published cycles");
    // 0 ppm: unchanged (also covered by the latency-0 pin).
    let (d, _) = art_run(&sled, 0x0800_1000, n, 0, 0);
    assert_eq!(d, n as u64, "ppm 0: published == executed");
}

// ---- ART stalls on fused paths (interpreter fusions charge the same
// fetch sequence as unfused execution) ----
//
// art_run_ex mirrors art_run with two extra knobs: TB_ACTIVE (stands
// the stack-counter fusion down for an unfused differential) and
// m0_strict (stands ALL fusions down; the spin/poll shapes are
// Thumb-1-only, so strict execution is a faithful unfused oracle).
// Globals are restored before returning so failures cannot leak.
fn art_run_ex(
    code: &[(u32, u16)],
    start: u32,
    budget: u32,
    acr: u32,
    tb_active: bool,
    strict: bool,
    setup: &dyn Fn(&mut Cpu, &mut FlatMemory),
) -> (u64, u64) {
    let (mut cpu, mut mem) = boot(include_bytes!("../../../firmware/blinky/blinky.bin"));
    for &(addr, hw) in code {
        mem.load(&hw.to_le_bytes(), addr);
    }
    setup(&mut cpu, &mut mem);
    let sys = crate::sys();
    sys.p.write(sys, FLASH_ACR_ADDR, 4, acr);
    crate::cpu::set_tb_active(tb_active);
    cpu.m0_strict = strict;
    cpu.regs.r[15] = start | 1;
    let before = crate::system::instruction_count();
    let done = cpu.run(sys, &mut mem, budget);
    let delta = crate::system::instruction_count() - before;
    crate::cpu::set_tb_active(false);
    sys.p.write(sys, FLASH_ACR_ADDR, 4, 0);
    assert!(cpu.fault.is_none(), "art fused pin faulted: {:?}", cpu.fault);
    assert_eq!(done, budget, "budget must execute fully");
    (delta, cpu.regs.r[15] as u64)
}

#[test]
fn art_fused_memcntdn_matches_unfused() {
    use crate::cpu::thumb::FUSED_MEMCOUNT_FIRES;
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    // Loop at 0x08001008: LDR@08 ADDS@0A STR@0C LDR@0E (line L0),
    // CMP.W@10 BLT@14 (line L1) — the body straddles the 128-bit line.
    // 10 iterations (3990->4000) + trailing NOP = 61 insts.
    let code: [(u32, u16); 9] = [
        (0x0800_1008, 0x9B01), (0x0800_100A, 0x3301), (0x0800_100C, 0x9301),
        (0x0800_100E, 0x9B01), (0x0800_1010, 0xF5B3), (0x0800_1012, 0x6F7A),
        (0x0800_1014, 0xDBF8), (0x0800_1016, 0xBF00), (0x0800_1018, 0xE7FE),
    ];
    let setup = |cpu: &mut Cpu, mem: &mut FlatMemory| {
        cpu.regs.r[13] = 0x2000_0100;
        mem.write32(0x2000_0104, 3990);
    };
    // PRFTEN on: one miss per iteration (the L0 re-entry; L1 arrives
    // prefetched) = 10 x 5 = 50 stalls -> delta 61 + 50.
    FUSED_MEMCOUNT_FIRES.swap(0, Ordering::Relaxed);
    let (df, _) = art_run_ex(&code, 0x0800_1008, 61, 0x305, false, false, &setup);
    assert_eq!(FUSED_MEMCOUNT_FIRES.load(Ordering::Relaxed), 1, "fused: one dispatch");
    assert_eq!(df, 111, "fused stalls (prefetch on)");
    FUSED_MEMCOUNT_FIRES.swap(0, Ordering::Relaxed);
    let (du, _) = art_run_ex(&code, 0x0800_1008, 61, 0x305, true, false, &setup);
    assert_eq!(FUSED_MEMCOUNT_FIRES.load(Ordering::Relaxed), 0, "unfused via TB_ACTIVE");
    assert_eq!(du, df, "unfused delta must equal fused delta");
    // Prefetch off: both lines miss per iteration = 10 x 2 x 5 = 100.
    let (df, _) = art_run_ex(&code, 0x0800_1008, 61, 0x205, false, false, &setup);
    let (du, _) = art_run_ex(&code, 0x0800_1008, 61, 0x205, true, false, &setup);
    assert_eq!(df, 161, "fused stalls (prefetch off)");
    assert_eq!(du, df, "unfused (prefetch off) must equal fused");
    // LATENCY=0: bit-identical, zero stalls either way.
    let (df, _) = art_run_ex(&code, 0x0800_1008, 61, 0, false, false, &setup);
    assert_eq!(df, 61, "latency 0: no stalls");
}

#[test]
fn art_fused_memcpy_bulk_stalls() {
    use crate::cpu::thumb::{FUSED_MEMCPY_BYTES, FUSED_MEMCPY_FIRES};
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    // newlib loop at 0x08001008: LDRB.W@08 STRB.W@0C (L0), CMP@10
    // BNE@12 (L1). 5 bytes = 20 insts. Prefetch on: entry L0 miss on
    // iteration 1 + L0 re-entry miss on iterations 2-5 = 5 x 5 = 25.
    let code: [(u32, u16); 6] = [
        (0x0800_1008, 0xF811), (0x0800_100A, 0x4B01), (0x0800_100C, 0xF803),
        (0x0800_100E, 0x4F01), (0x0800_1010, 0x4291), (0x0800_1012, 0xD1F9),
    ];
    let setup = |cpu: &mut Cpu, mem: &mut FlatMemory| {
        for (i, b) in [0x48u8, 0x45, 0x4C, 0x4C, 0x4F].iter().enumerate() {
            mem.write8(0x2000_0100 + i as u32, *b);
        }
        cpu.regs.r[1] = 0x2000_0100;
        cpu.regs.r[2] = 0x2000_0105;
        cpu.regs.r[3] = 0x2000_010F;
    };
    FUSED_MEMCPY_FIRES.swap(0, Ordering::Relaxed);
    FUSED_MEMCPY_BYTES.swap(0, Ordering::Relaxed);
    let (d, _) = art_run_ex(&code, 0x0800_1008, 20, 0x305, false, false, &setup);
    assert_eq!(FUSED_MEMCPY_BYTES.load(Ordering::Relaxed), 5, "bulk path moved the bytes");
    assert_eq!(d, 45, "bulk stalls: 20 inst + 25 (5 misses x LATENCY 5)");
    let (d, _) = art_run_ex(&code, 0x0800_1008, 20, 0, false, false, &setup);
    assert_eq!(d, 20, "latency 0: bulk delta == insts");
}

#[test]
fn art_fused_spin_poll_match_unfused() {
    use crate::cpu::thumb::{FUSED_POLL_FIRES, FUSED_SPIN_FIRES};
    use std::sync::atomic::Ordering;
    let _g = lock_boot();
    // Spin: NOP@0x0C(L0) SUBS@0x0E(L0) BNE@0x10(L1), r2=2.
    // Iter1: SUBS L0 miss (+5, next=L1), BNE prefetched free, NOP L0
    // miss (+5). Iter2: SUBS buffered hit, BNE prefetched free.
    // 5 insts + 10 stalls = 15. Debug STEP_ONE is the unfused oracle
    // (strict mode now admits these pure-16-bit fusions — strict16 lane).
    let spin: [(u32, u16); 3] = [
        (0x0800_100C, 0xBF00), (0x0800_100E, 0x3A01), (0x0800_1010, 0xD1FC),
    ];
    let setup_spin = |cpu: &mut Cpu, _mem: &mut FlatMemory| {
        cpu.regs.r[2] = 2;
    };
    FUSED_SPIN_FIRES.swap(0, Ordering::Relaxed);
    let (df, _) = art_run_ex(&spin, 0x0800_100E, 5, 0x305, false, false, &setup_spin);
    assert_eq!(FUSED_SPIN_FIRES.load(Ordering::Relaxed), 2, "spin fused both iters");
    assert_eq!(df, 15, "spin fused stalls");
    FUSED_SPIN_FIRES.swap(0, Ordering::Relaxed);
    crate::debug_fabric::set_step_one(true);
    let (du, _) = art_run_ex(&spin, 0x0800_100E, 5, 0x305, false, false, &setup_spin);
    crate::debug_fabric::set_step_one(false);
    assert_eq!(FUSED_SPIN_FIRES.load(Ordering::Relaxed), 0, "spin unfused under STEP_ONE");
    assert_eq!(du, df, "spin unfused delta must equal fused");
    // Poll: LDR@0x0C(L0) LSLS@0x0E(L0) BPL@0x10(L1), word 0 -> taken.
    // Per iter: L0 entry miss (+5), L1 prefetched free. 6 insts + 10.
    let poll: [(u32, u16); 3] = [
        (0x0800_100C, 0x6813), (0x0800_100E, 0x061C), (0x0800_1010, 0xD5FC),
    ];
    let setup_poll = |cpu: &mut Cpu, mem: &mut FlatMemory| {
        mem.write32(0x2000_0100, 0);
        cpu.regs.r[2] = 0x2000_0100;
    };
    FUSED_POLL_FIRES.swap(0, Ordering::Relaxed);
    let (df, _) = art_run_ex(&poll, 0x0800_100C, 6, 0x305, false, false, &setup_poll);
    assert_eq!(FUSED_POLL_FIRES.load(Ordering::Relaxed), 2, "poll fused both iters");
    assert_eq!(df, 16, "poll fused stalls");
    FUSED_POLL_FIRES.swap(0, Ordering::Relaxed);
    crate::debug_fabric::set_step_one(true);
    let (du, _) = art_run_ex(&poll, 0x0800_100C, 6, 0x305, false, false, &setup_poll);
    crate::debug_fabric::set_step_one(false);
    assert_eq!(FUSED_POLL_FIRES.load(Ordering::Relaxed), 0, "poll unfused under STEP_ONE");
    assert_eq!(du, df, "poll unfused delta must equal fused");
}

// ---- Cortex-M0+ (ARMv6-M) strict mode pins ----
//
// Synthetic flash image: SP=0x20002000, reset configurable (default
// 0x08000100), main halfwords at 0x100. Vector handlers bump RAM
// counters: HardFault (vec 3) @0x200 -> [0x20001000], SVC (vec 11)
// @0x240 (returns) -> [0x20001004], BusFault (vec 5) @0x280 ->
// [0x20001008], UsageFault (vec 6) @0x2C0 -> [0x2000100C]. Fault
// handlers do NOT return (branch-to-self after the bump) so the
// post-fault state is frozen and exactly assertable.
const M0_HF_CTR: u32 = 0x2000_1000;
const M0_SVC_CTR: u32 = 0x2000_1004;
const M0_BF_CTR: u32 = 0x2000_1008;
const M0_USG_CTR: u32 = 0x2000_100C;

fn m0_bump_handler(counter: u32, ret: bool) -> [u8; 16] {
    // ldr r0,[pc,#8]; ldr r1,[r0]; adds r1,#1; str r1,[r0]; bx lr|b.n .
    let mut h: [u8; 16] = [
        0x02, 0x48, 0x01, 0x68, 0x01, 0x31, 0x01, 0x60, 0x70, 0x47, 0x00, 0xBF, 0, 0, 0, 0,
    ];
    if !ret {
        h[8] = 0xFE;
        h[9] = 0xE7; // b.n . (spin in handler: frozen post-fault state)
    }
    h[12..16].copy_from_slice(&counter.to_le_bytes());
    h
}

fn m0_img(main: &[u16], reset_pc: u32) -> Vec<u8> {
    let mut img = vec![0u8; 0x400];
    img[0..4].copy_from_slice(&0x2000_2000u32.to_le_bytes());
    img[4..8].copy_from_slice(&reset_pc.to_le_bytes());
    let vec = |img: &mut Vec<u8>, exc: usize, handler: u32| {
        img[exc * 4..exc * 4 + 4].copy_from_slice(&handler.to_le_bytes());
    };
    vec(&mut img, 3, 0x0800_0201); // HardFault @0x200
    vec(&mut img, 11, 0x0800_0241); // SVC @0x240
    vec(&mut img, 5, 0x0800_0281); // BusFault @0x280
    vec(&mut img, 6, 0x0800_02C1); // UsageFault @0x2C0
    img[0x200..0x210].copy_from_slice(&m0_bump_handler(M0_HF_CTR, false));
    img[0x240..0x250].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    img[0x280..0x290].copy_from_slice(&m0_bump_handler(M0_BF_CTR, false));
    img[0x2C0..0x2D0].copy_from_slice(&m0_bump_handler(M0_USG_CTR, false));
    for (i, w) in main.iter().enumerate() {
        img[0x100 + i * 2..0x102 + i * 2].copy_from_slice(&w.to_le_bytes());
    }
    img
}

fn m0_boot(main: &[u16]) -> (Cpu, FlatMemory) {
    let img = m0_img(main, 0x0800_0101);
    let (mut cpu, mem) = boot(&img);
    cpu.deliver_irqs = true;
    cpu.m0_strict = true;
    (cpu, mem)
}

/// Frame stacked by a HardFault taken from thread mode with SP aligned
/// (no STKALIGN pad): [sp+24] = PC, [sp+28] = xPSR. The core stacks r15
/// verbatim (Thumb bit set) for EVERY take — SVC included — and
/// exception_return masks bit 0 on the way back; assertions below mask
/// it the same way rather than pinning silicon's even-PC spelling.
fn m0_stacked(mem: &FlatMemory) -> (u32, u32) {
    let sp = 0x2000_2000 - 32;
    (mem.read32(sp + 24) & !1, mem.read32(sp + 28))
}

#[test]
fn m0_strict_thumb1_svc_roundtrip() {
    let _g = lock_boot();
    // movs r0,#7; movs r1,#5; adds r0,r0,r1 (=12); cmp r0,#12 (Z=1);
    // bne.n +2 (not taken); adds r0,#1 (=13); svc #0; b.n .
    let main: [u16; 8] = [0x2007, 0x2105, 0x1840, 0x280C, 0xD101, 0x3001, 0xDF00, 0xE7FE];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 13, "Thumb-1 arithmetic/branch wrong");
    assert_eq!(cpu.regs.r[1], 5);
    assert_eq!(mem.read32(M0_SVC_CTR), 1, "SVC handler did not run exactly once");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "v6-M program took a HardFault");
    assert_eq!(cpu.ipsr, 0, "still in handler mode");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_010E, "did not resume into the self-loop");
}

#[test]
fn m0_strict_mrs_msr_carveout() {
    let _g = lock_boot();
    // mrs r0, primask (F3EF 8010 — GAS cortex-m0plus); msr primask, r0
    // (F380 8810); b.n . — the only 32-bit shapes v6-M defines.
    let main: [u16; 5] = [0xF3EF, 0x8010, 0xF380, 0x8810, 0xE7FE];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 0, "legal v6-M MRS/MSR faulted");
    assert_eq!(cpu.regs.r[0], 0, "PRIMASK reset value disturbed");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0108);
}

#[test]
fn m0_strict_bl_runs() {
    let _g = lock_boot();
    // bl sub (F000 F801 — GAS cortex-m0plus); b.n .; sub: movs r0,#42;
    // bx lr. BL is DEFINED on ARMv6-M (the only wide branch v6-M has)
    // — without the carve-out every real M0 firmware HardFaults at
    // its first call (caught booting Arduino NUCLEO_F072RB, faulting
    // PC at `bl SystemInit`). BLX-imm stays faulted (v7-M only).
    let main: [u16; 5] = [0xF000, 0xF801, 0xE7FE, 0x202A, 0x4770];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 0, "legal v6-M BL faulted");
    assert_eq!(cpu.regs.r[0], 42, "BL target did not run");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0104, "did not return to the self-loop");
}

#[test]
fn m0_strict_barriers_nop() {
    let _g = lock_boot();
    // dsb sy (F3BF 8F4F); dmb sy (F3BF 8F5F); isb sy (F3BF 8F6F);
    // movs r0,#1; b.n . — GAS cortex-m0plus accepts the barrier
    // encodings and ST HAL emits __DSB() for F0/G0 (HAL_NVIC_*
    // calls); ARMv6-M silicon executes them as NOPs. CLREX
    // (F3BF 8F2F) stays faulted (genuinely v7-M and never emitted).
    let main: [u16; 8] = [0xF3BF, 0x8F4F, 0xF3BF, 0x8F5F, 0xF3BF, 0x8F6F, 0x2001, 0xE7FE];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 0, "v6-M barrier NOP faulted");
    assert_eq!(cpu.regs.r[0], 1, "execution did not pass the barriers");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_010E);
}

#[test]
fn m0_strict_movw_hardfault() {
    let _g = lock_boot();
    // movw r0,#0x1234 (F241 2034 — GAS cortex-m4); b.n .
    let main: [u16; 3] = [0xF241, 0x2034, 0xE7FE];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    // SHCSR enables must be INERT in strict mode: MEMFAULTENA(16) |
    // BUSFAULTENA(17) | USGFAULTENA(18) all set, still HardFault only.
    sys.p.write(sys, 0xE000ED24, 4, (1 << 16) | (1 << 17) | (1 << 18));
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "HardFault handler did not run exactly once");
    assert_eq!(mem.read32(M0_USG_CTR), 0, "UsageFault taken in strict mode");
    assert_eq!(mem.read32(M0_BF_CTR), 0, "BusFault taken in strict mode");
    assert_eq!(cpu.ipsr, 3, "not in HardFault handler");
    // Pre-fault r0 survives only in the frame (the handler clobbers the
    // live file): MOVW must not have written it.
    assert_eq!(mem.read32(0x2000_2000 - 32), 0, "MOVW executed in strict mode");
    let (spc, sxpsr) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0100, "stacked PC is not the MOVW address");
    assert_ne!(sxpsr & 0x0100_0000, 0, "stacked xPSR Thumb bit clear");
}

#[test]
fn m0_strict_rbit_hardfault() {
    let _g = lock_boot();
    // rbit r0, r1 (FA91 F0A1 — GAS cortex-m4; ARMv7-M only); b.n .
    let main: [u16; 3] = [0xFA91, 0xF0A1, 0xE7FE];
    let (mut cpu, mut mem) = m0_boot(&main);
    cpu.regs.r[1] = 0x1234_5678;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "RBIT did not HardFault");
    assert_eq!(cpu.ipsr, 3);
    // Stacked r0/r1: RBIT wrote neither (frame, not the handler-clobbered
    // live file).
    assert_eq!(mem.read32(0x2000_2000 - 32), 0, "RBIT wrote its destination in strict mode");
    assert_eq!(mem.read32(0x2000_2000 - 32 + 4), 0x1234_5678, "stacked r1 disturbed");
    let (spc, _) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0100);
}

#[test]
fn m0_strict_udf_hardfault() {
    let _g = lock_boot();
    // udf #0xF0 (0xDEF0); b.n .
    let main: [u16; 2] = [0xDEF0, 0xE7FE];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "UDF did not HardFault");
    assert_eq!(cpu.ipsr, 3);
    let (spc, _) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0100, "stacked PC is not the UDF address");
}

#[test]
fn m0_strict_unmapped_fetch_hardfault() {
    let _g = lock_boot();
    let img = m0_img(&[0xE7FE], 0x1000_0001); // reset PC unmapped
    let (mut cpu, mut mem) = boot(&img);
    cpu.deliver_irqs = true;
    cpu.m0_strict = true;
    let sys = crate::sys();
    // BUSFAULTENA set: a v7-M core would take the BusFault vector;
    // strict mode must ignore SHCSR and take HardFault.
    sys.p.write(sys, 0xE000ED24, 4, 1 << 17);
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "unmapped fetch did not HardFault");
    assert_eq!(mem.read32(M0_BF_CTR), 0, "BusFault vector taken in strict mode");
    assert_eq!(cpu.ipsr, 3);
    let (spc, _) = m0_stacked(&mem);
    assert_eq!(spc, 0x1000_0000, "stacked PC is not the wild fetch");
}

#[test]
fn m0_strict_off_movw_runs() {
    let _g = lock_boot();
    // Mode isolation: the same MOVW image runs fine with strict off.
    let main: [u16; 3] = [0xF241, 0x2034, 0xE7FE];
    let img = m0_img(&main, 0x0800_0101);
    let (mut cpu, mut mem) = boot(&img);
    cpu.deliver_irqs = true;
    assert!(!cpu.m0_strict);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0x1234, "MOVW did not execute with strict off");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "spurious HardFault with strict off");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0104);
}

// ---- Cortex-M3 (ARMv7-M base) strict mode pins ----
//
// Same synthetic image/harness as the M0 pins above. m3_strict makes
// the M4-only surfaces (VFP space, DSP-extension multiplies — NOT
// TBB/TBH, which are ARMv7-M) undefined and routes decoder faults
// through the UsageFault ladder.
fn m3_boot(main: &[u16], usg_en: bool) -> (Cpu, FlatMemory) {
    let img = m0_img(main, 0x0800_0101);
    let (mut cpu, mem) = boot(&img);
    cpu.deliver_irqs = true;
    cpu.m3_strict = true;
    let sys = crate::sys();
    let shcsr = sys.p.read(sys, 0xE000ED24, 4);
    let shcsr = if usg_en { shcsr | (1 << 18) } else { shcsr & !(1 << 18) };
    sys.p.write(sys, 0xE000ED24, 4, shcsr);
    (cpu, mem)
}

#[test]
fn m3_strict_vadd_usagefault() {
    let _g = lock_boot();
    // GAS: vadd.f32 s4,s5,s6 = EE32 2A83. No VFP on Cortex-M3: with
    // SHCSR.USGFAULTENA set the take is UsageFault, never execution.
    let main: [u16; 3] = [0xEE32, 0x2A83, 0xE7FE];
    let (mut cpu, mut mem) = m3_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "VFP insn did not take UsageFault under M3 strict");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "VFP insn escalated despite USGFAULTENA");
    assert_eq!(cpu.regs.s[4], 0, "VFP insn executed under M3 strict");
    // Undefined encodings latch UFSR.UNDEFINSTR (CFSR bit 16) on the
    // take (rsemu v7m Trap::UNDEFINED status law).
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 16), 0, "undefined insn left UFSR.UNDEFINSTR clear (CFSR=0x{cfsr:x})");
}

#[test]
fn m3_strict_vadd_hardfault_when_usagefault_disabled() {
    let _g = lock_boot();
    // USGFAULTENA clear: the same undefined VFP insn escalates to
    // HardFault (silicon escalation rule), UsageFault stays untouched.
    let main: [u16; 3] = [0xEE32, 0x2A83, 0xE7FE];
    let (mut cpu, mut mem) = m3_boot(&main, false);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "VFP insn did not escalate to HardFault");
    assert_eq!(mem.read32(M0_USG_CTR), 0, "UsageFault taken with USGFAULTENA clear");
}

#[test]
fn m3_strict_tbb_tbh_run() {
    let _g = lock_boot();
    // TBB/TBH are ARMv7-M instructions (GNU as -mcpu=cortex-m3 accepts
    // them; rsemu v7m TableBranch) — legal under m3_strict. The earlier
    // "M4-only" pin was wrong: it HardFaulted real F100/F103 guests
    // (Espruino VLDiscovery TBH jump table on the F103CB map).
    // TBB [pc,r0], r0=0: byte at insn+4 is 1 -> target insn+4+2*1 = movs.
    let main: [u16; 5] = [0xE8DF, 0xF000, 0x0001, 0x2137, 0xE7FE];
    let (mut cpu, mut mem) = m3_boot(&main, true);
    cpu.regs.r[0] = 0;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 0, "TBB took UsageFault under M3 strict");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "TBB escalated under M3 strict");
    assert_eq!(cpu.regs.r[1], 0x37, "TBB did not branch through its table");
    // TBH [pc,r0], r0=0: halfword at pc+4 is 1 -> target pc+4+2*1 = movs.
    let main2: [u16; 5] = [0xE8DF, 0xF010, 0x0001, 0x2142, 0xE7FE];
    let (mut cpu2, mut mem2) = m3_boot(&main2, true);
    cpu2.regs.r[0] = 0;
    cpu2.run(sys, &mut mem2, 40);
    assert_eq!(mem2.read32(M0_USG_CTR), 0, "TBH took UsageFault under M3 strict");
    assert_eq!(mem2.read32(M0_HF_CTR), 0, "TBH escalated under M3 strict");
    assert_eq!(cpu2.regs.r[1], 0x42, "TBH did not branch through its table");
}

#[test]
fn m3_strict_smlad_usagefault() {
    let _g = lock_boot();
    // smlad r0,r1,r2,r3 = FB21 3002 (FB op 2, DSP extension, M4-only).
    let main: [u16; 3] = [0xFB21, 0x3002, 0xE7FE];
    let (mut cpu, mut mem) = m3_boot(&main, true);
    cpu.regs.r[1] = 3;
    cpu.regs.r[2] = 4;
    cpu.regs.r[3] = 5;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "SMLAD did not take UsageFault under M3 strict");
    // r0 is the handler's own counter-address load, so execution is
    // excluded by value: SMLAD would have produced 5 + 3*4 + 0 = 17.
    assert_ne!(cpu.regs.r[0], 17, "SMLAD executed under M3 strict");
}

#[test]
fn m3_strict_ssat16_usat16_usagefault() {
    let _g = lock_boot();
    // SSAT16/USAT16 are ARMv7E-M (DSP extension) only: on ARMv7-M the
    // SSAT decode (sh=1, shift=0, !HaveDSPExt) is UNDEFINED (DDI0403E
    // A7-415). ssat16 r4,#8,r0 = F320 0407; usat16 r4,#8,r0 = F3A0 0408.
    let main: [u16; 3] = [0xF320, 0x0407, 0xE7FE];
    let (mut cpu, mut mem) = m3_boot(&main, true);
    cpu.regs.r[0] = 0xFF38_03E8;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "SSAT16 did not take UsageFault under M3 strict");
    assert_eq!(cpu.regs.r[4], 0, "SSAT16 executed under M3 strict");
    let main2: [u16; 3] = [0xF3A0, 0x0408, 0xE7FE];
    let (mut cpu2, mut mem2) = m3_boot(&main2, true);
    cpu2.regs.r[0] = 0x03E8_FFFB;
    cpu2.run(sys, &mut mem2, 40);
    assert_eq!(mem2.read32(M0_USG_CTR), 1, "USAT16 did not take UsageFault under M3 strict");
    assert_eq!(cpu2.regs.r[4], 0, "USAT16 executed under M3 strict");
}

#[test]
fn m3_strict_undef_usagefault() {
    let _g = lock_boot();
    // udf #254 (16-bit undefined): M3 strict routes the decoder fault
    // to UsageFault instead of the M4-profile loud halt.
    let main: [u16; 2] = [0xDEFE, 0xE7FE];
    let (mut cpu, mut mem) = m3_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "UDF did not take UsageFault under M3 strict");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "UDF escalated despite USGFAULTENA");
    assert!(cpu.fault.is_none(), "UDF loud-halted instead of taking UsageFault");
}

#[test]
fn m3_strict_movw_udiv_run() {
    let _g = lock_boot();
    // The wide ARMv7-M space stays legal on M3 (the M0-strict delta):
    // movw r0,#0x1234 (F241 2034); udiv r3,r1,r2 (FBB1 F3F2); b.n .
    let main: [u16; 5] = [0xF241, 0x2034, 0xFBB1, 0xF3F2, 0xE7FE];
    let (mut cpu, mut mem) = m3_boot(&main, true);
    cpu.regs.r[1] = 84;
    cpu.regs.r[2] = 2;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0x1234, "MOVW did not execute under M3 strict");
    assert_eq!(cpu.regs.r[3], 42, "UDIV did not execute under M3 strict");
    assert_eq!(mem.read32(M0_USG_CTR), 0, "M3-legal code took a UsageFault");
}

#[test]
fn m3_strict_off_vadd_runs() {
    let _g = lock_boot();
    // Mode isolation: the same VFP image executes with strict off
    // (CPACR full access + seeded S regs, like run_fpu_snippet).
    let main: [u16; 3] = [0xEE32, 0x2A83, 0xE7FE];
    let img = m0_img(&main, 0x0800_0101);
    let (mut cpu, mut mem) = boot(&img);
    cpu.deliver_irqs = true;
    assert!(!cpu.m3_strict);
    mem.write32(0xE000ED88, 0x00F0_0000);
    cpu.regs.s[5] = f32::to_bits(1.5);
    cpu.regs.s[6] = f32::to_bits(2.5);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.s[4], f32::to_bits(4.0), "VADD did not execute with M3 strict off");
    assert_eq!(mem.read32(M0_USG_CTR), 0, "spurious UsageFault with strict off");
}

// ── Dual-core phase 1 (WB55 CM4 + CM0+): shared FlatMemory, per-core
// NVIC window dispatch, IPCC roundtrip. Guest halfwords are GAS-verbatim
// (assembled cortex-m4 / cortex-m0plus from the .s sources in the lane
// scratch, objdump-transcribed; literal pools follow each program).
fn dual_img(code: &[u16], pool: &[(usize, u32)]) -> Vec<u8> {
    let mut img = vec![0u8; 0x400];
    img[0..4].copy_from_slice(&0x2003_0000u32.to_le_bytes());
    img[4..8].copy_from_slice(&0x0800_0101u32.to_le_bytes());
    for (i, w) in code.iter().enumerate() {
        img[0x100 + i * 2..0x102 + i * 2].copy_from_slice(&w.to_le_bytes());
    }
    for &(off, w) in pool {
        img[off..off + 4].copy_from_slice(&w.to_le_bytes());
    }
    img
}

fn dual_wasmcpu() -> crate::WasmCpu {
    let sys = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32wb55xx.svd"));
    crate::init_svd_for_test(sys);
    crate::system::get_uart_output().lock().unwrap().clear();
    crate::system::set_current_core(0);
    crate::WasmCpu::new(0x2003_0000, 0x0800_0101, 0x100000, 0x40000)
}

#[test]
fn dualcore_ipcc_sharedmem_roundtrip() {
    let _g = lock_boot();
    // CPU1 (M4): SHARED=41; IPCC C1CR.RXOIE=1, C1MR unmask CH1,
    // C1SCR.CH1S generate -> CPU2; poll DONE; then read back C2TOC1SR,
    // C1TO2SR, own ISPR1/ISER1 into OUT1..4 (0x20000110..0x11C).
    let cpu1_code: [u16; 34] = [
        0x4810, 0x2129, 0x6001, 0x4810, 0x2101, 0x6001, 0xF06F, 0x0101,
        0x6041, 0xF44F, 0x3180, 0x6081, 0x480C, 0x6801, 0x2900, 0xD0FB,
        0x480B, 0x6801, 0x480B, 0x6001, 0x480B, 0x6801, 0x480B, 0x6001,
        0x480B, 0x6801, 0x480B, 0x6001, 0x480B, 0x6801, 0x480B, 0x6001,
        0xE7FE, 0x0000,
    ];
    let cpu1_pool: [(usize, u32); 11] = [
        (0x144, 0x2000_0100), (0x148, 0x5800_0C00), (0x14C, 0x2000_0128),
        (0x150, 0x5800_0C1C), (0x154, 0x2000_0110), (0x158, 0x5800_0C0C),
        (0x15C, 0x2000_0114), (0x160, 0xE000_E204), (0x164, 0x2000_0118),
        (0x168, 0xE000_E104), (0x16C, 0x2000_011C),
    ];
    // CPU2 (M0+): poll C1TO2SR; SHARED++; C2SCR.CH1C clear; C2SCR.CH1S
    // generate -> CPU1; enable IRQ44 in OWN NVIC (ISER1=1<<12), read own
    // ISER1 -> OUT6 (0x20000120), own ISPR1 -> OUT5 (0x20000124);
    // DONE (0x20000128)=1; spin.
    let cpu2_code: [u16; 28] = [
        0x480D, 0x6801, 0x2900, 0xD0FB, 0x480C, 0x6801, 0x3101, 0x6001,
        0x480B, 0x2101, 0x6001, 0x490B, 0x6001, 0x480B, 0x490B, 0x6001,
        0x6801, 0x480B, 0x6001, 0x480B, 0x6801, 0x480B, 0x6001, 0x480B,
        0x2101, 0x6001, 0xE7FE, 0x0000,
    ];
    let cpu2_pool: [(usize, u32); 10] = [
        (0x138, 0x5800_0C0C), (0x13C, 0x2000_0100), (0x140, 0x5800_0C18),
        (0x144, 0x0001_0000), (0x148, 0xE000_E104), (0x14C, 0x0000_1000),
        (0x150, 0x2000_0120), (0x154, 0xE000_E204), (0x158, 0x2000_0124),
        (0x15C, 0x2000_0128),
    ];
    let mut cpu = dual_wasmcpu();
    cpu.load_firmware(&dual_img(&cpu1_code, &cpu1_pool), 0x0800_0000);
    cpu.load_firmware(&dual_img(&cpu2_code, &cpu2_pool), 0x0808_0000);
    cpu.set_m0_strict2(true);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);

    // Slice 1 (CPU1): stores 41, generates CH1 -> CPU2, spins on DONE.
    let n1 = cpu.step(100);
    assert!(n1 >= 16, "cpu1 slice too short: {n1}");
    assert_eq!(cpu.read32(0x2000_0100), 41, "cpu1 SHARED store missing");
    assert_eq!(cpu.read32(0x5800_0C0C) & 1, 1, "C1TO2SR.CH1F not set by cpu1");

    // Slice 2 (CPU2, M0+ strict, interpreted): poll sees the flag,
    // increments the shared word, clears it, generates back to CPU1.
    let n2 = cpu.cpu2_step(200);
    assert!(n2 >= 32, "cpu2 slice too short: {n2}");
    assert_eq!(cpu.read32(0x2000_0100), 42, "cpu2 shared-memory increment missing");
    assert_eq!(cpu.read32(0x5800_0C0C) & 1, 0, "cpu2 C2SCR clear did not release C1TO2SR");
    assert_eq!(cpu.read32(0x2000_0128), 1, "cpu2 DONE not written");

    // Slice 3 (CPU1): poll exits, reads back the IPCC/NVIC state.
    cpu.step(300);
    assert_eq!(cpu.fault_pc(), 0xFFFF_FFFF, "cpu1 faulted");
    assert_eq!(cpu.read32(0x2000_0110) & 1, 1, "OUT1: C2TOC1SR.CH1F not set");
    assert_eq!(cpu.read32(0x2000_0114) & 1, 0, "OUT2: C1TO2SR.CH1F not cleared");
    assert_ne!(cpu.read32(0x2000_0118) & (1 << 12), 0,
        "OUT3: IRQ44 not pending in CPU1 NVIC view (ISPR1)");
    assert_eq!(cpu.read32(0x2000_011C), 0,
        "OUT4: CPU2's ISER1 enable leaked into CPU1 NVIC view");
    assert_eq!(cpu.read32(0x2000_0124) & (1 << 12), 0,
        "OUT5: IRQ44 pending in CPU2 NVIC view (must be CPU1-only)");
    assert_eq!(cpu.read32(0x2000_0120), 1 << 12,
        "OUT6: CPU2 own ISER1 readback wrong");

    let sys = crate::sys();
    assert!(sys.p.nvic.borrow().irq_pending(44), "host: IRQ44 not pending on core1 NVIC");
    assert!(!sys.p.nvic2.borrow().irq_pending(44), "host: IRQ44 pending on core2 NVIC");
    assert_eq!(crate::system::current_core(), 0, "current_core not restored to CPU1");
}



/// Phase-2 pin: CPU2 (M0+ strict) exception delivery end-to-end.
/// Guest (GAS cortex-m0plus, objdump-transcribed): writes VTOR2 =
/// 0x08080400 (bit-10 aligned for the VTOR write mask), arms SysTick
/// (RVR=99, CSR=7), pends PendSV via ICSR,
/// SVCs, spins. Handlers in the SAME table increment CNT_ST/PENC/SVC
/// at 0x20000140/44/48. Asserts: SysTick handler ran via VTOR2 (>0),
/// PendSV + SVC each exactly once (M0-strict delivery analog), fire
/// state armed nvic2 only, CPU1 VTOR untouched, CPU2 VTOR readback.
#[test]
fn dualcore_cpu2_delivery_systick_pendsv_svc_via_vtor2() {
    let _g = lock_boot();
    let code: [u16; 29] = [
        0x480E, 0x490F, 0x6001, 0x480F, 0x490F, 0x6041, 0x2107, 0x6001,
        0x480E, 0x2101, 0x0709, 0x6001, 0xDF00, 0xE7FE, 0x480C, 0x6801,
        0x3101, 0x6001, 0x4770, 0x480B, 0x6801, 0x3101, 0x6001, 0x4770,
        0x4809, 0x6801, 0x3101, 0x6001, 0x4770,
    ];
    let pool: [(usize, u32); 8] = [
        (0x13C, 0xE000_ED08), (0x140, 0x0808_0400), (0x144, 0xE000_E010),
        (0x148, 99), (0x14C, 0xE000_ED04), (0x150, 0x2000_0140),
        (0x154, 0x2000_0144), (0x158, 0x2000_0148),
    ];
    let mut img = dual_img(&code, &pool);
    img.resize(0x600, 0);
    // VTAB2 at image offset 0x400 (= 0x08080400): SVC vec11 +44,
    // PendSV vec14 +56, SysTick vec15 +60 -> handlers 0x130/0x126/0x11C (|1).
    img[0x400 + 44..0x400 + 48].copy_from_slice(&0x0808_0131u32.to_le_bytes());
    img[0x400 + 56..0x400 + 60].copy_from_slice(&0x0808_0127u32.to_le_bytes());
    img[0x400 + 60..0x400 + 64].copy_from_slice(&0x0808_011Du32.to_le_bytes());

    let mut cpu = dual_wasmcpu();
    cpu.load_firmware(&img, 0x0808_0000);
    // Delivered BEFORE cpu2 creation: lib.rs mirrors the flag into
    // CPU2 at cpu2_set_pc_sp (phase-2 lib hunk — this pin covers it).
    cpu.set_deliver_irqs(true);
    cpu.set_m0_strict2(true);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    let n = cpu.cpu2_step(20000);
    assert!(n > 1000, "cpu2 slice too short: {n}");
    let cnt_st = cpu.read32(0x2000_0140);
    let cnt_pd = cpu.read32(0x2000_0144);
    let cnt_svc = cpu.read32(0x2000_0148);
    assert!(cnt_st > 0, "CPU2 SysTick handler (via VTOR2) never ran");
    assert_eq!(cnt_pd, 1, "CPU2 PendSV handler must run exactly once");
    assert_eq!(cnt_svc, 1, "CPU2 SVC handler must run exactly once");

    let sys = crate::sys();
    assert_eq!(sys.p.nvic2.borrow().systick_period, Some(99), "nvic2 SysTick unarmed");
    assert_eq!(sys.p.nvic.borrow().systick_period, None, "CPU2 SysTick armed CPU1 nvic");
    // VTOR independence (bracket views, restored to core 0 after).
    crate::system::set_current_core(0);
    assert_eq!(sys.p.read(sys, 0xE000_ED08, 4), 0x0800_0000, "CPU1 VTOR moved by CPU2 guest");
    crate::system::set_current_core(1);
    assert_eq!(sys.p.read(sys, 0xE000_ED08, 4), 0x0808_0400, "CPU2 VTOR readback");
    crate::system::set_current_core(0);
}

#[test]
fn dualcore_cpu2_m0_strict_gate() {
    let _g = lock_boot();
    // movw r0,#1 (F240 0001, GAS cortex-m4); ldr r1,=SENT(0x20000130);
    // str r0,[r1]; b . — strict CPU2 must HardFault on the MOVW (delivery
    // off: loud halt, zero instructions, sentinel untouched); strict off
    // runs it. Proves set_m0_strict2 reaches the CPU2 instance.
    let code: [u16; 6] = [0xF240, 0x0001, 0x4901, 0x6008, 0xE7FE, 0x0000];
    let pool: [(usize, u32); 1] = [(0x10C, 0x2000_0130)];
    let mut cpu = dual_wasmcpu();
    assert_eq!(cpu.cpu2_step(5), 0, "cpu2_step before creation must be a no-op");
    cpu.load_firmware(&dual_img(&code, &pool), 0x0808_0000);
    cpu.set_m0_strict2(true);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    let n = cpu.cpu2_step(10);
    assert_eq!(n, 0, "strict MOVW charged instructions instead of faulting: {n}");
    assert_eq!(cpu.read32(0x2000_0130), 0, "strict MOVW wrote the sentinel");
    cpu.set_m0_strict2(false);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    cpu.cpu2_step(10);
    assert_eq!(cpu.read32(0x2000_0130), 1, "MOVW did not run with strict2 off");
}

/// H745 phase-2 pin: CPU2 as Cortex-M4F (the `core2Kind:'m4f'` driver
/// path). Wide Thumb-2 runs (MOVW — a HardFault under M0-strict, see
/// the gate test above), `set_fp_dp2`/`get_fp_dp2` round-trip (pending
/// flag before creation, live value after), and `get_pc2` reports the
/// live CPU2 PC inside its bank. DP-FPU profile itself is CPU1's M4F
/// default (fp_dp2=false): a vadd.f64 faults with it off and computes
/// with it on — same encodings as `fpdp_arith_basic`.
#[test]
fn dualcore_cpu2_m4f_kind_fp_dp2_gate() {
    let _g = lock_boot();
    // movw r0,#1; ldr r1,=SENT; str r0,[r1]; b . (as the strict gate).
    let code: [u16; 6] = [0xF240, 0x0001, 0x4901, 0x6008, 0xE7FE, 0x0000];
    let pool: [(usize, u32); 1] = [(0x10C, 0x2000_0130)];
    let mut cpu = dual_wasmcpu();
    assert_eq!(cpu.get_pc2(), 0xFFFF_FFFF, "get_pc2 before creation must read uncreated");
    assert!(!cpu.get_fp_dp2(), "fp_dp2 default must be false (M4F SP profile)");
    cpu.set_fp_dp2(true);
    assert!(cpu.get_fp_dp2(), "pending fp_dp2 must read back before creation");
    cpu.set_fp_dp2(false);
    cpu.load_firmware(&dual_img(&code, &pool), 0x0810_0000);
    cpu.set_m0_strict2(false);
    cpu.cpu2_set_pc_sp(0x0810_0100, 0x2003_0000);
    assert!((0x0810_0000..0x0810_0400).contains(&cpu.get_pc2()),
        "get_pc2 must report the CM4 bank entry, got {:#x}", cpu.get_pc2());
    let n = cpu.cpu2_step(10);
    assert!(n > 0, "M4F-kind CPU2 MOVW charged nothing (still strict?)");
    assert_eq!(cpu.read32(0x2000_0130), 1, "wide MOVW must run on the M4F-kind CPU2");
    // Live fp_dp2 toggle after creation (mirrors set_m0_strict2).
    cpu.set_fp_dp2(true);
    assert!(cpu.get_fp_dp2(), "live fp_dp2 must read back after creation");
    cpu.set_fp_dp2(false);
    assert!(!cpu.get_fp_dp2(), "live fp_dp2 clear must read back");

    // DP gate on CPU2: vadd.f64 d0,d1,d2 (EE31 0B02) faults with
    // fp_dp2 off (M4F SP profile), computes 1.5+2.5=4.0 with it on.
    // d1/d2 seeded through read32/write32-sized RAM only — the D file
    // is core-side; seed via the DP result itself is circular, so
    // seed with vmov.f64 imm (EEF7 0B00 = d0,#1.0 after D-add encoding
    // per fpdp tests: d16,#1.0). Simpler anti-vacuous pin: with
    // fp_dp2 off the pair faults (n==0, loud halt); on, it retires.
    let dp_code: [u16; 4] = [0xEE31, 0x0B02, 0xE7FE, 0x0000];
    let mut cpu = dual_wasmcpu();
    cpu.load_firmware(&dual_img(&dp_code, &[]), 0x0810_0000);
    // CPACR CP10/CP11 enable on CPU2's SCB view (per-core CPACR:
    // bracket the host write with core 1, as cpu2_step does).
    crate::system::set_current_core(1);
    cpu.write32(0xE000_ED88, 0x00F0_0000);
    crate::system::set_current_core(0);
    cpu.set_m0_strict2(false);
    cpu.cpu2_set_pc_sp(0x0810_0100, 0x2003_0000);
    let n_off = cpu.cpu2_step(10);
    assert_eq!(n_off, 0, "vadd.f64 with fp_dp2 off must fault loudly, charged {n_off}");
    cpu.set_fp_dp2(true);
    cpu.cpu2_set_pc_sp(0x0810_0100, 0x2003_0000);
    let n_on = cpu.cpu2_step(10);
    assert!(n_on >= 2, "vadd.f64 with fp_dp2 on must retire, charged {n_on}");
}

/// STM32N6 HE pin: CPU2 as Cortex-M55 (v8m) with PRIVATE memory.
/// Guest (GAS armv8.1-m.main, objdump-transcribed above in the lane
/// scratch): DLS/LE loop fills 4 words at 0x20000100 with 42, writes
/// DONE=1 at 0x20000128, spins. Asserts: pending v8m2 readback, the
/// DLS/LE loop runs ONLY with v8m2 on (off: no DONE), CPU2's stores
/// land in its private copy (cpu2_read32==42/DONE==1) while CPU1's
/// memory at the same addresses stays 0 — the HP/HE private-TCM law.
#[test]
fn dualcore_cpu2_m55_v8m_private_mem() {
    let _g = lock_boot();
    let code: [u16; 13] = [
        0x2004, 0x212A, 0x4A05, 0xF040, 0xE001, 0x6011, 0x3204, 0xF00F,
        0xC005, 0x4B03, 0x2401, 0x601C, 0xE7FE,
    ];
    let pool: [(usize, u32); 2] = [(0x11C, 0x2000_0100), (0x120, 0x2000_0128)];

    // v8m2 OFF: the DLS/LE loop must not complete (loud fault path).
    let mut cpu = dual_wasmcpu();
    cpu.load_firmware(&dual_img(&code, &pool), 0x0808_0000);
    cpu.set_m0_strict2(false);
    cpu.set_cpu2_private_mem(true);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    assert!(!cpu.get_v8m2(), "v8m2 default must be false");
    cpu.cpu2_step(200);
    assert_eq!(cpu.cpu2_read32(0x2000_0128), 0,
        "DLS/LE loop completed with v8m2 off (gate missing)");

    // v8m2 ON + private mem: loop completes into the private copy only.
    let mut cpu = dual_wasmcpu();
    cpu.load_firmware(&dual_img(&code, &pool), 0x0808_0000);
    cpu.set_m0_strict2(false);
    cpu.set_v8m2(true);
    assert!(cpu.get_v8m2(), "pending v8m2 must read back before creation");
    cpu.set_cpu2_private_mem(true);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    let n = cpu.cpu2_step(200);
    assert!(n >= 16, "M55 CPU2 slice too short: {n}");
    assert_eq!(cpu.cpu2_read32(0x2000_0100), 42, "HE fill word 0 missing in private mem");
    assert_eq!(cpu.cpu2_read32(0x2000_010C), 42, "HE fill word 3 missing in private mem");
    assert_eq!(cpu.cpu2_read32(0x2000_0128), 1, "HE DONE missing in private mem");
    assert_eq!(cpu.read32(0x2000_0100), 0, "HE store leaked into CPU1 memory");
    assert_eq!(cpu.read32(0x2000_0128), 0, "HE DONE leaked into CPU1 memory");
    // Live toggle + reset survival (mirrors set_fp_dp2).
    cpu.set_v8m2(false);
    assert!(!cpu.get_v8m2(), "live v8m2 clear must read back");
    cpu.set_v8m2(true);
    cpu.cpu2_set_pc_sp(0x0808_0100, 0x2003_0000);
    assert!(cpu.get_v8m2(), "v8m2 must survive cpu2 reset");
}

// ---- Cortex-M33 (ARMv8-M) NS-subset pins (S0+S1) ----
//
// Adapted from rsemu-cpu-arm v8mtests (MIT, Karpeles Lab 2026; see
// .pw-scratch/rsemu_audit/REPORT.md): same GAS/objdump-verified encodings,
// transcribed into this tree's synthetic-image idiom (m0_img handlers:
// HardFault counter @0x20001000, SVC bump+return @0x20001004, BusFault
// @0x20001008, UsageFault @0x2000100c; SP=0x20002000, main @0x08000100).
// Tier modelled: ARMv8-M without the Security Extension (rsemu "Absent"):
// SG=NOP, BXNS/BLXNS + TTA* UNDEFINED, EXC_RETURN S/ES must be 0. TT
// answers against PMSAv8 regions (S2) — the pins below the S1 block
// program them; `v8m_tt_reports_region_and_permissions` was reprogrammed
// from its S1 PMSAv7-bridge shape, expectations unchanged.
fn v8_boot(main: &[u16], usg_en: bool) -> (Cpu, FlatMemory) {
    let img = m0_img(main, 0x0800_0101);
    let (mut cpu, mem) = boot(&img);
    cpu.deliver_irqs = true;
    cpu.v8m = true;
    let sys = crate::sys();
    let shcsr = sys.p.read(sys, 0xE000ED24, 4);
    let shcsr = if usg_en { shcsr | (1 << 18) } else { shcsr & !(1 << 18) };
    sys.p.write(sys, 0xE000ED24, 4, shcsr);
    (cpu, mem)
}

#[test]
fn v8m_sg_is_nop() {
    let _g = lock_boot();
    // SG (E97F E97F); movs r0,#1; b.n . — pre-fix SG decoded as an
    // LDRD-literal and clobbered r14/r9 with pool garbage.
    let main: [u16; 5] = [0xE97F, 0xE97F, 0x2001, 0xE7FE, 0];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 1, "SG did not retire as a NOP");
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFFD, "SG clobbered LR (LDRD-literal misdecode)");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0106);
}

#[test]
fn v8m_bxns_blxns_undefined() {
    let _g = lock_boot();
    for raw in [0x470Cu16, 0x478C] {
        // BXNS r1 / BLXNS r1: UNDEFINED without the Security Extension.
        let main: [u16; 2] = [raw, 0xE7FE];
        let (mut cpu, mut mem) = v8_boot(&main, true);
        cpu.regs.r[1] = 0x0800_0101;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 40);
        assert_eq!(mem.read32(M0_USG_CTR), 1, "BXNS/BLXNS {raw:#06x} did not take UsageFault");
        assert_eq!(mem.read32(M0_HF_CTR), 0, "BXNS/BLXNS {raw:#06x} escalated");
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        assert_ne!(cfsr & (1 << 16), 0, "UFSR.UNDEFINSTR not latched for {raw:#06x}");
        assert!(cpu.fault.is_none(), "BXNS loud-halted instead of UsageFault");
    }
}

#[test]
fn v8m_csel_family_and_ae3_cinc_shape() {
    let _g = lock_boot();
    // ARMv8.1-M conditional-select (T32: 1110101 0010 1 Rn | 10 op Rd
    // fcond Rm; op 0=CSEL 1=CSINC 2=CSINV 3=CSNEG; reg 15 reads as zero,
    // flags untouched). The EA5B/9B0B word pair is MicroPython mp_parse's
    // `cinc r11,r11,ne` (num_not_nil++ in the AND-rule finisher) in the
    // AE3 M55 firmware; pre-fix it decoded as ORR.W r11,r11,r11,lsl#4.
    let enc = |rn: u16, op: u16, rd: u16, fcond: u16, rm: u16| -> [u16; 2] {
        [0xEA50 | rn, 0x8000 | (op << 12) | (rd << 8) | (fcond << 4) | rm]
    };
    // Snippet: cmp r3,#cmp_r3val; <csel pair>; b . — r3 preset selects cond.
    let run = |pair: [u16; 2], cmp_r3: u32, preset: &[(usize, u32)]| -> (Cpu, FlatMemory) {
        let main: [u16; 4] = [0x2B00, pair[0], pair[1], 0xE7FE];
        let (mut cpu, mut mem) = v8_boot(&main, true);
        cpu.regs.r[3] = cmp_r3;
        for &(r, v) in preset {
            cpu.regs.r[r] = v;
        }
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 10);
        (cpu, mem)
    };
    // Exact AE3 shape: cmp r0,#0 (in run() regs) — see below via r3=cmpval
    // is replaced by a dedicated r0-cmp snippet for fidelity.
    {
        let main: [u16; 4] = [0x2800, 0xEA5B, 0x9B0B, 0xE7FE]; // cmp r0,#0; cinc r11,r11,ne; b .
        let (mut cpu, mut mem) = v8_boot(&main, true);
        cpu.regs.r[0] = 0x201A_668;
        cpu.regs.r[11] = 0;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 10);
        no_fault(&cpu, &mem);
        assert_eq!(cpu.regs.r[11], 1, "AE3 cinc (r0!=0, NE) must increment r11");
        assert_eq!((cpu.regs.xpsr >> 28) & 0xF, 0b0010, "CINC must not touch NZCV (cmp gave Z=0,C=1)");
        let (mut cpu, mut mem) = v8_boot(&main, true);
        cpu.regs.r[0] = 0;
        cpu.regs.r[11] = 7;
        cpu.run(sys, &mut mem, 10);
        no_fault(&cpu, &mem);
        assert_eq!(cpu.regs.r[11], 7, "AE3 cinc (r0==0, EQ) must leave r11");
    }
    // CSEL r0,r1,r2,NE (fcond=1)
    let (cpu, mem) = run(enc(1, 0, 0, 1, 2), 5, &[(0, 9), (1, 0x1111), (2, 0x2222)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0x1111, "CSEL NE must take Rn");
    let (cpu, mem) = run(enc(1, 0, 0, 1, 2), 0, &[(0, 9), (1, 0x1111), (2, 0x2222)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0x2222, "CSEL EQ must take Rm");
    // CSINC r0,r1,r2,EQ (fcond=0)
    let (cpu, mem) = run(enc(1, 1, 0, 0, 2), 0, &[(0, 9), (1, 0x1111), (2, 0x2222)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0x1111, "CSINC EQ must take Rn");
    let (cpu, mem) = run(enc(1, 1, 0, 0, 2), 5, &[(0, 9), (1, 0x1111), (2, 0x2222)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0x2223, "CSINC NE must take Rm+1");
    // CSINV r0,r1,r2,NE
    let (cpu, mem) = run(enc(1, 2, 0, 1, 2), 0, &[(0, 9), (1, 0x1111), (2, 0x2222)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], !0x2222u32, "CSINV EQ must take ~Rm");
    // CSNEG r0,r1,r2,NE
    let (cpu, mem) = run(enc(1, 3, 0, 1, 2), 0, &[(0, 9), (1, 0x1111), (2, 0x2222)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0u32.wrapping_sub(0x2222), "CSNEG EQ must take -Rm");
    // Rn=15 reads as zero: CSINC r0,r15,r2,EQ
    let (cpu, mem) = run(enc(15, 1, 0, 0, 2), 0, &[(0, 9), (2, 0x2222)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0, "CSINC Rn=15 EQ must take zero");
    // Rm=15 reads as zero: CSEL r0,r1,r15,NE
    let (cpu, mem) = run(enc(1, 0, 0, 1, 15), 0, &[(0, 9), (1, 0x1111)]);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0, "CSEL Rm=15 EQ must take zero");
    // fcond>=14 / Rd=15: UNDEFINED (v8m UsageFault ladder, spin handler).
    for pair in [enc(1, 1, 0, 14, 2), enc(1, 1, 15, 0, 2)] {
        let main: [u16; 4] = [0x2B00, pair[0], pair[1], 0xE7FE];
        let (mut cpu, mut mem) = v8_boot(&main, true);
        cpu.regs.r[3] = 5;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 40);
        assert_eq!(mem.read32(M0_USG_CTR), 1, "CSEL-family bad shape {pair:04x?} must UsageFault");
        assert_eq!(mem.read32(M0_HF_CTR), 0, "CSEL-family bad shape escalated");
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        assert_ne!(cfsr & (1 << 16), 0, "UFSR.UNDEFINSTR not latched");
        assert!(cpu.fault.is_none(), "CSEL-family bad shape loud-halted");
    }
}

// ---- INVSTATE pins (S6 class 12; .pw-scratch/s6oracle/REPORT2.md) ----
//
// BXWritePC branches to an even target fault INVSTATE at fetch
// (DDI 0403 FetchInstr; rsemu bx_write_pc): stacked PC = the even
// target, stacked xPSR.T = 0, UFSR.INVSTATE latched, UsageFault ladder
// (HardFault escalation without USGFAULTENA). ALUWritePC (16-bit
// hi-reg ADD/MOV to PC) and BranchWritePC (B.W/Bcc.W/BL — even by
// encoding; BLX-imm is UNDEFINED on v7-M) stay in Thumb state.
// Encodings GAS-verified
// (.pw-scratch/invstate/*.s, cortex-m4): bx r1=4708, blx r1=4788,
// mov pc,r1=468F, add pc,r1=448F, push{r1}=B402, pop{pc}=BD00.
// The USG handler @0x380 records stacked PC/xPSR to RAM, repairs
// PC|=1 + xPSR.T, and returns — proving handler-return resume.
const INV_HANDLER: [u16; 20] = [
    0x4808, 0x9906, 0x6001, 0x9907, 0x6041, 0x6881, 0x3101, 0x6081, 0x9906, 0x2201,
    0x4311, 0x9106, 0x9907, 0x2201, 0x0612, 0x4311, 0x9107, 0x4770, 0x1020, 0x2000,
];
const INV_REC_PC: u32 = 0x2000_1020;
const INV_REC_XPSR: u32 = 0x2000_1024;
const INV_REC_CTR: u32 = 0x2000_1028;

fn inv_boot(main: &[u16], usg_en: bool, deliver: bool) -> (Cpu, FlatMemory) {
    let mut img = m0_img(main, 0x0800_0101);
    img[6 * 4..6 * 4 + 4].copy_from_slice(&0x0800_0381u32.to_le_bytes());
    for (i, w) in INV_HANDLER.iter().enumerate() {
        img[0x380 + i * 2..0x382 + i * 2].copy_from_slice(&w.to_le_bytes());
    }
    let (mut cpu, mem) = boot(&img);
    cpu.deliver_irqs = deliver;
    let sys = crate::sys();
    let shcsr = sys.p.read(sys, 0xE000ED24, 4);
    let shcsr = if usg_en { shcsr | (1 << 18) } else { shcsr & !(1 << 18) };
    sys.p.write(sys, 0xE000ED24, 4, shcsr);
    (cpu, mem)
}

fn inv_rec(mem: &FlatMemory) -> (u32, u32, u32) {
    (
        mem.read32(INV_REC_PC),
        mem.read32(INV_REC_XPSR),
        mem.read32(INV_REC_CTR),
    )
}

#[test]
fn invstate_bx_even_v7_usagefault_and_resume() {
    let _g = lock_boot();
    // ldr r1,[pc,#24] (=0x08000120 even); bx r1; movs r0,#0xEE; b .
    // @0x120: movs r0,#42; b .
    let main: [u16; 18] = [
        0x4906, 0x4708, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800,
        0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&main, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 300);
    no_fault(&cpu, &mem);
    let (rpc, rxpsr, ctr) = inv_rec(&mem);
    assert_eq!(ctr, 1, "INVSTATE UsageFault handler did not run exactly once");
    assert_eq!(rpc, 0x0800_0120, "stacked PC is not the even BX target");
    assert_eq!(rxpsr & 0x0100_0000, 0, "stacked xPSR.T not clear on INVSTATE");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 17), 0, "UFSR.INVSTATE not latched");
    assert_eq!(cfsr & (1 << 16), 0, "UFSR.UNDEFINSTR latched for a defined fault");
    assert_eq!(cpu.regs.r[0], 42, "handler-repaired resume did not execute at target");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0122, "did not resume into the target spin");
}

#[test]
fn invstate_blx_reg_even_v7_lr() {
    let _g = lock_boot();
    // ldr r1,pool; blx r1 (LR=(0x102+2)|1 set before the fault); ...
    let main: [u16; 18] = [
        0x4906, 0x4788, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800,
        0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&main, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 300);
    no_fault(&cpu, &mem);
    let (rpc, _, ctr) = inv_rec(&mem);
    assert_eq!(ctr, 1, "BLX-reg even did not take INVSTATE");
    assert_eq!(rpc, 0x0800_0120, "stacked PC is not the even BLX target");
    assert_eq!(cpu.regs.r[14], 0x0800_0105, "BLX link register not set before the fault");
    assert_eq!(cpu.regs.r[0], 42, "resume at target did not run");
}

#[test]
fn invstate_ldrpc_and_pop_forms_v7() {
    let _g = lock_boot();
    // BXWritePC memory forms: LDR pc (literal/imm12/PUW/reg-offset)
    // and POP/LDM pc — each loads an even target word, targets land
    // on `movs r0,#N; b .` at 0x120 (lit/pop/popw) or 0x140 (others).
    let cases: [(&[u16], u32, u32, &str); 6] = [
        (
            &[0xF8DF, 0xF008, 0x20EE, 0xE7FE, 0, 0, 0x0120, 0x0800, 0, 0, 0, 0, 0, 0, 0, 0, 0x202A, 0xE7FE],
            0x0800_0120, 42, "LDR pc literal",
        ),
        (
            &[0x4802, 0xF8D0, 0xF008, 0x20EE, 0xE7FE, 0, 0x0110, 0x0800, 0, 0, 0, 0, 0x0140, 0x0800, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202B, 0xE7FE],
            0x0800_0140, 43, "LDR pc imm12",
        ),
        (
            &[0x4802, 0xF850, 0xFC04, 0x20EE, 0xE7FE, 0, 0x0124, 0x0800, 0, 0, 0, 0, 0, 0, 0, 0, 0x0140, 0x0800, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202C, 0xE7FE],
            0x0800_0140, 44, "LDR pc PUW",
        ),
        (
            &[0x4803, 0x4904, 0xF850, 0xF001, 0x20EE, 0xE7FE, 0, 0, 0x0118, 0x0800, 0, 0, 0x0140, 0x0800, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202D, 0xE7FE],
            0x0800_0140, 45, "LDR pc reg-offset",
        ),
        (
            &[0x4906, 0xB402, 0xBD00, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800, 0x202A, 0xE7FE],
            0x0800_0120, 42, "POP pc",
        ),
        (
            &[0x4906, 0xF84D, 0x1D04, 0xF85D, 0xFB04, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800, 0x202A, 0xE7FE],
            0x0800_0120, 42, "POP.W pc (LDR post-indexed)",
        ),
    ];
    for (main, tgt, val, tag) in cases {
        let (mut cpu, mut mem) = inv_boot(main, true, true);
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 300);
        no_fault(&cpu, &mem);
        let (rpc, rxpsr, ctr) = inv_rec(&mem);
        assert_eq!(ctr, 1, "{tag}: INVSTATE handler did not run exactly once");
        assert_eq!(rpc, tgt, "{tag}: stacked PC is not the even target");
        assert_eq!(rxpsr & 0x0100_0000, 0, "{tag}: stacked xPSR.T not clear");
        assert_eq!(cpu.regs.r[0], val, "{tag}: repaired resume did not run");
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        assert_ne!(cfsr & (1 << 17), 0, "{tag}: UFSR.INVSTATE not latched");
        assert_eq!(cfsr & (1 << 16), 0, "{tag}: UNDEFINSTR latched");
    }
}

#[test]
fn invstate_alu_pc_even_stays_thumb_v7() {
    let _g = lock_boot();
    // ALUWritePC (DDI 0403 A2.3.1): 16-bit hi-reg MOV/ADD to PC drop
    // bit 0 and stay in Thumb state — no INVSTATE (rsemu data_proc).
    let movpc: [u16; 18] = [
        0x4906, 0x468F, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800,
        0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&movpc, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(INV_REC_CTR), 0, "MOV pc even took a fault (ALUWritePC?)");
    assert_eq!(cpu.regs.r[0], 42, "MOV pc even did not execute at target&!1");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_eq!(cfsr & 0x0003_0000, 0, "INVSTATE/UNDEFINSTR latched for ALUWritePC");
    // ADD pc,r1: result = (0x104) + 0x1C = 0x120 even.
    let addpc: [u16; 18] = [
        0x211C, 0x448F, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&addpc, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(INV_REC_CTR), 0, "ADD pc even took a fault (ALUWritePC?)");
    assert_eq!(cpu.regs.r[0], 42, "ADD pc even did not execute at target&!1");
}

#[test]
fn invstate_it_block_bx_v7() {
    let _g = lock_boot();
    // Taken, last IT slot: ittee ne; movne; movne; moveq r2,#3; bxeq r1.
    let taken: [u16; 18] = [
        0x4906, 0x2001, 0x2801, 0xBF19, 0x2201, 0x2202, 0x2203, 0x4708, 0x204D, 0xE7FE,
        0, 0, 0, 0, 0x0120, 0x0800, 0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&taken, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 300);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[2], 3, "IT slot3 (moveq) did not execute");
    let (rpc, rxpsr, ctr) = inv_rec(&mem);
    assert_eq!(ctr, 1, "IT-block BX even did not take INVSTATE");
    assert_eq!(rpc, 0x0800_0120, "stacked PC is not the even target");
    assert_eq!(rxpsr & 0x0100_0000, 0, "stacked xPSR.T not clear");
    assert_eq!(cpu.regs.r[0], 42, "repaired resume did not run");
    // Predicated OFF: it ne; bxne r1 (Z=1) — never branches, no fault.
    let off: [u16; 18] = [
        0x4906, 0x2001, 0x2801, 0xBF18, 0x4708, 0x2058, 0xE7FE, 0, 0, 0, 0, 0, 0, 0,
        0x0120, 0x0800, 0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&off, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(INV_REC_CTR), 0, "predicated-off BX even faulted");
    assert_eq!(cpu.regs.r[0], 88, "predicated-off BX did not fall through");
}

#[test]
fn pld_pc_hints_execute_as_nop_v7() {
    let _g = lock_boot();
    // Non-word Rt=PC forms are preload hints, not loads (DDI 0403:
    // LDRB (immediate) T3 `Rt == '1111' && P && !U && !W SEE PLD`;
    // LDRB (register) `Rt == '1111' SEE PLD`; LDRSB PUW same pattern
    // SEE PLI; LDRH PUW same pattern unallocated hints). Hints touch
    // no memory, write nothing back, and never fault. Encodings
    // (GAS-verified, .pw-scratch/wbback/probes): pld [r4,#-4] =
    // F814 FC04, pld [r4,r1] = F814 F001, pli [r4,#-4] = F914 FC04,
    // ldrh-hint [r4,#-4] = F834 FC04. Main: ldr r4,[pc,#20]
    // (=0x20001040); <hint>; movs r0,#88; b .
    let cases: [(u16, u16, &str); 4] = [
        (0xF814, 0xFC04, "PLD imm8 [r4,-4]"),
        (0xF814, 0xF001, "PLD register [r4,r1]"),
        (0xF914, 0xFC04, "PLI imm8 [r4,-4]"),
        (0xF834, 0xFC04, "LDRH hint [r4,-4]"),
    ];
    for (o1, o2, tag) in cases {
        let main: [u16; 14] = [
            0x4C05, o1, o2, 0x2058, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0x1040, 0x2000,
        ];
        let (mut cpu, mut mem) = inv_boot(&main, true, true);
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 100);
        no_fault(&cpu, &mem);
        assert_eq!(mem.read32(INV_REC_CTR), 0, "{tag}: hint took a fault");
        assert_eq!(cpu.regs.r[0], 88, "{tag}: hint did not fall through");
        assert_eq!(cpu.regs.r[4], 0x2000_1040, "{tag}: hint wrote back Rn");
        let cfsr = sys.p.read(sys, 0xE000ED28, 4);
        assert_eq!(cfsr & 0x0003_0000, 0, "{tag}: UNDEFINSTR/INVSTATE latched");
    }
    // Negative control: the post-indexed pattern (P=0,U=1,W=1) is
    // UNPREDICTABLE per spec, not PLD — on the v7 profile it stays
    // the loud decoder halt at the faulting instruction (rsemu hints
    // it too; documented wbback divergence, no CFSR latch on v7).
    let bad: [u16; 14] = [
        0x4C05, 0xF814, 0xFB04, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0x1040, 0x2000,
    ];
    let (mut cpu, mut mem) = inv_boot(&bad, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 100);
    let f = cpu.fault.expect("post-indexed Rt=PC byte form did not fault");
    assert_eq!(f.pc, 0x0800_0102, "loud halt is not at the faulting instruction");
    assert_eq!(mem.read32(INV_REC_CTR), 0, "UsageFault handler ran for a decoder halt");
    assert_eq!(cpu.regs.r[4], 0x2000_1040, "faulting form wrote back Rn");
    assert_ne!(cpu.regs.r[0], 0xEE, "post-indexed Rt=PC byte form fell through");
    // Unmapped imm8 hint: hints touch no memory and never fault, so a
    // PLD [r4,-4] with r4 unmapped must fall through silently (the
    // imm8 arm must check the hint BEFORE loading). Pre-fix it read
    // the address first: bad-access latch + BusFault/HardFault.
    let unmapped: [u16; 14] = [
        0x4C05, 0xF814, 0xFC04, 0x2058, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0x0000, 0x3000,
    ];
    let (mut cpu, mut mem) = inv_boot(&unmapped, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 100);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(INV_REC_CTR), 0, "unmapped PLD imm8 hint took a fault");
    assert_eq!(cpu.regs.r[0], 88, "unmapped PLD imm8 hint did not fall through");
    assert_eq!(cpu.regs.r[4], 0x3000_0000, "unmapped PLD imm8 hint wrote back Rn");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_eq!(cfsr & 0x0003_0000, 0, "unmapped PLD imm8 hint latched UNDEFINSTR/INVSTATE");
}

#[test]
fn branchwritepc_even_encodings_execute_v7() {
    let _g = lock_boot();
    // BranchWritePC targets are even by encoding (B.W/Bcc.W/BL/
    // BLX-imm): they execute in Thumb state, never INVSTATE.
    let bw: [u16; 18] = [
        0xF000, 0xB80E, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202A, 0xE7FE,
    ];
    let bccw: [u16; 18] = [
        0x2001, 0x2801, 0xF000, 0x800C, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202A, 0xE7FE,
    ];
    // BL target returns via bx lr to the b.n . at 0x104.
    let blimm: [u16; 18] = [
        0xF000, 0xF80E, 0xE7FE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202A, 0x4770,
    ];
    for (main, tag, want_pc) in [
        (&bw, "B.W", 0x0800_0122),
        (&bccw, "Bcc.W", 0x0800_0122),
        (&blimm, "BL", 0x0800_0104),
    ] {
        let (mut cpu, mut mem) = inv_boot(main, true, true);
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 100);
        no_fault(&cpu, &mem);
        assert_eq!(mem.read32(INV_REC_CTR), 0, "{tag} to even encoding faulted INVSTATE");
        assert_eq!(cpu.regs.r[0], 42, "{tag} target did not run");
        assert_eq!(cpu.regs.r[15] & !1, want_pc, "{tag} did not land at target");
    }
    // BLX (immediate) is UNDEFINED on ARMv7-M (it targets ARM state;
    // rsemu isa.rs: "the encoding is undefined rather than an
    // interworking call") — the pre-existing decoder fault stands,
    // unchanged by the INVSTATE work (contrast BLX-reg above).
    let blximm: [u16; 18] = [
        0xF000, 0xE80E, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x202A, 0x4770,
    ];
    let (mut cpu, mut mem) = inv_boot(&blximm, true, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 100);
    assert!(cpu.fault.is_some(), "BLX-imm executed (must stay undefined on v7-M)");
    assert_eq!(mem.read32(INV_REC_CTR), 0, "BLX-imm took INVSTATE (must stay undefined)");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_eq!(cfsr & (1 << 17), 0, "BLX-imm latched INVSTATE (must stay undefined)");
}

#[test]
fn invstate_bx_even_v8m_and_hardfault_escalation() {
    let _g = lock_boot();
    let main: [u16; 18] = [
        0x4906, 0x4708, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800,
        0x202A, 0xE7FE,
    ];
    // USGFAULTENA set: UsageFault, INVSTATE (not UNDEFINSTR).
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "v8m BX even did not take UsageFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "v8m BX even escalated despite USGFAULTENA");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 17), 0, "v8m UFSR.INVSTATE not latched");
    assert_eq!(cfsr & (1 << 16), 0, "v8m UNDEFINSTR latched for INVSTATE");
    let (spc, sxpsr) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0120, "v8m stacked PC is not the even target");
    assert_eq!(sxpsr & 0x0100_0000, 0, "v8m stacked xPSR.T not clear");
    assert!(cpu.fault.is_none(), "v8m BX even loud-halted");
    // USGFAULTENA clear: HardFault escalation, INVSTATE still latched.
    let (mut cpu, mut mem) = v8_boot(&main, false);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "v8m BX even did not escalate to HardFault");
    assert_eq!(mem.read32(M0_USG_CTR), 0, "v8m BX even took UsageFault with USGFAULTENA clear");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 17), 0, "escalated INVSTATE not latched");
    let (spc, sxpsr) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0120, "escalated stacked PC wrong");
    assert_eq!(sxpsr & 0x0100_0000, 0, "escalated stacked xPSR.T not clear");
}

#[test]
fn invstate_bx_even_v7_hardfault_escalation() {
    let _g = lock_boot();
    // v7 profile, USGFAULTENA=0: defined INVSTATE escalates to
    // HardFault (the ladder), it does not loud-halt like a decoder gap.
    let main: [u16; 18] = [
        0x4906, 0x4708, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800,
        0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&main, false, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "v7 BX even did not escalate to HardFault");
    assert_eq!(mem.read32(INV_REC_CTR), 0, "UsageFault handler ran with USGFAULTENA clear");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 17), 0, "v7 UFSR.INVSTATE not latched");
    assert_eq!(cfsr & (1 << 16), 0, "v7 UNDEFINSTR latched for INVSTATE");
    let (spc, sxpsr) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0120, "stacked PC is not the even target");
    assert_eq!(sxpsr & 0x0100_0000, 0, "stacked xPSR.T not clear");
    assert!(cpu.fault.is_none(), "v7 BX even loud-halted instead of escalating");
}

#[test]
fn invstate_bx_even_delivery_off_loud_halt() {
    let _g = lock_boot();
    // Polling profile (delivery off): the ladder's loud-halt contract
    // stands, but the sticky is INVSTATE and the halt PC is the target.
    let main: [u16; 18] = [
        0x4906, 0x4708, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800,
        0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = inv_boot(&main, true, false);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    let f = cpu.fault.expect("delivery-off BX even did not loud-halt");
    assert_eq!(f.pc, 0x0800_0120, "loud-halt PC is not the even target");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 17), 0, "INVSTATE not latched before loud halt");
    assert_eq!(cfsr & (1 << 16), 0, "UNDEFINSTR latched for INVSTATE");
    assert_eq!(mem.read32(INV_REC_CTR), 0, "handler ran with delivery off");
}

#[test]
fn invstate_bx_even_m0_strict_hardfault() {
    let _g = lock_boot();
    // ARMv6-M strict: no UsageFault vector — INVSTATE escalates
    // straight to HardFault, no CFSR latch (v6-M has no UFSR).
    let main: [u16; 18] = [
        0x4906, 0x4708, 0x20EE, 0xE7FE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0120, 0x0800,
        0x202A, 0xE7FE,
    ];
    let (mut cpu, mut mem) = m0_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "v6-M BX even did not HardFault");
    assert_eq!(mem.read32(M0_USG_CTR), 0, "v6-M BX even took a UsageFault");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_eq!(cfsr & (1 << 17), 0, "v6-M latched INVSTATE (no UFSR on M0)");
}

#[test]
fn invstate_ns_bx_even_to_secure_is_invep() {
    let _g = lock_boot();
    // TZ residual (rsemu FetchInstr): NS BLX to an even Secure
    // (non-NSC) target is INVEP SecureFault before INVSTATE.
    let main: [u16; 2] = [0x4788, 0xE7FE]; // BLX r1; b.ns
    let (mut cpu, mut mem) = tz_boot(&main);
    cpu.regs.r[1] = 0x0800_0180; // even, regionless (= Secure)
    let sys = crate::sys();
    sau_region(sys, 1, 0x0800_0000, 0x0800_017F, false); // NS code
    sau_region(sys, 2, 0x2000_3000, 0x2000_3FFF, false); // NS stack window
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.other.msp = 0x2000_3800;
    cpu.switch_security(sys);
    assert!(!cpu.secure);
    cpu.run(sys, &mut mem, 20);
    assert_eq!(mem.read32(M0_SF_CTR), 1, "NS BX even to Secure did not take SecureFault");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0x01, "SFSR != INVEP");
    assert!(cpu.secure, "INVEP not taken to Secure state");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_eq!(cfsr & (1 << 17), 0, "INVSTATE latched instead of INVEP");
}

#[test]
fn v8m_tt_reports_region_and_permissions() {
    let _g = lock_boot();
    // TT r0,[r1] (E841 F000) and TTT r0,[r1] (E841 F040) share Rd=r0
    // (rsemu listing encodings), so they run as separate boots against
    // a privileged-only region: TT sees R/RW, TTT (queried unprivileged)
    // sees neither, but MRVALID still names the region (the running
    // code is privileged in both cases).
    for (op2, want, tag) in [(0xF000u16, 0x000D_0000u32, "TT"), (0xF040, 0x0001_0000, "TTT")] {
        let main: [u16; 3] = [0xE841, op2, 0xE7FE];
        let (mut cpu, mut mem) = v8_boot(&main, true);
        cpu.regs.r[1] = 0x2000_2004;
        let sys = crate::sys();
        crate::system::set_v8m_active(true);
        // PMSAv8 region 0 (S2 replaces the S1 bridge): [0x20002000,
        // 0x2000201F] AP 00 (privileged RW) — same TT expectations.
        sys.p.write(sys, 0xE000_ED94, 4, 0x5); // CTRL: ENABLE|PRIVDEFENA
        sys.p.write(sys, 0xE000_ED98, 4, 0); // RNR=0
        sys.p.write(sys, 0xE000_ED9C, 4, 0x2000_2000); // RBAR (AP00)
        sys.p.write(sys, 0xE000_EDA0, 4, 0x2000_2001); // RLAR: limit|ENABLE
        cpu.run(sys, &mut mem, 10);
        no_fault(&cpu, &mem);
        assert_eq!(cpu.regs.r[0], want, "{tag} response wrong");
    }
}

#[test]
fn v8m_tta_undefined_without_security_extension() {
    let _g = lock_boot();
    // TTA r0,[r1] (E841 F080): alt-domain query, UNDEFINED in this tier.
    let main: [u16; 3] = [0xE841, 0xF080, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[1] = 0x2000_2004;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "TTA did not take UsageFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "TTA escalated despite USGFAULTENA");
}

#[test]
fn v8m_acqrel_move_data_every_size() {
    let _g = lock_boot();
    // STL r0,[r1]; LDA r2,[r1]; STLB r0,[r3]; LDAB r4,[r3];
    // STLH r0,[r5]; LDAH r6,[r5]; b.n . (rsemu encodings verbatim).
    let main: [u16; 13] = [
        0xE8C1, 0x0FAF, 0xE8D1, 0x2FAF, 0xE8C3, 0x0F8F, 0xE8D3, 0x4F8F, 0xE8C5, 0x0F9F,
        0xE8D5, 0x6F9F, 0xE7FE,
    ];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[0] = 0x8765_4321;
    cpu.regs.r[1] = 0x2000_1000;
    cpu.regs.r[3] = 0x2000_1010;
    cpu.regs.r[5] = 0x2000_1020;
    mem.write32(0x2000_1010, 0xFFFF_FFFF);
    mem.write32(0x2000_1020, 0xFFFF_FFFF);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x2000_1000), 0x8765_4321, "STL did not store");
    assert_eq!(cpu.regs.r[2], 0x8765_4321, "LDA did not load");
    assert_eq!(mem.read32(0x2000_1010), 0xFFFF_FF21, "STLB did not store");
    assert_eq!(cpu.regs.r[4], 0x21, "LDAB did not zero-extend");
    assert_eq!(mem.read32(0x2000_1020) & 0xFFFF, 0x4321, "STLH did not store");
    assert_eq!(cpu.regs.r[6], 0x4321, "LDAH did not load");
}

#[test]
fn v8m_acqrel_exclusive_monitor() {
    let _g = lock_boot();
    // LDAEX r0,[r1]; STLEX r2,r3,[r1]; STLEX r4,r3,[r1]; b.n .
    let main: [u16; 7] = [0xE8D1, 0x0FEF, 0xE8C1, 0x3FE2, 0xE8C1, 0x3FE4, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[1] = 0x2000_1000;
    cpu.regs.r[3] = 9;
    mem.write32(0x2000_1000, 7);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 7, "LDAEX did not load");
    assert_eq!(cpu.regs.r[2], 0, "first STLEX must succeed");
    assert_eq!(cpu.regs.r[4], 1, "second STLEX must fail (monitor clear)");
    assert_eq!(mem.read32(0x2000_1000), 9, "STLEX did not store");
}

#[test]
fn v8m_acqrel_unaligned_faults() {
    let _g = lock_boot();
    // LDA r0,[r1] with r1 2-aligned: alignment is mandatory whatever
    // CCR.UNALIGN_TRP says (rsemu pin shape).
    let main: [u16; 3] = [0xE8D1, 0x0FAF, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[1] = 0x2000_1002;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "unaligned LDA did not take UsageFault");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 24), 0, "UFSR.UNALIGNED not latched");
}

#[test]
fn v8m_msplim_psplim_round_trip() {
    let _g = lock_boot();
    // MSR MSPLIM,r0; MSR PSPLIM,r1; MRS r2,MSPLIM; MRS r3,PSPLIM; b.n .
    let main: [u16; 9] = [0xF380, 0x880A, 0xF381, 0x880B, 0xF3EF, 0x820A, 0xF3EF, 0x830B, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[0] = 0x0000_0807;
    cpu.regs.r[1] = 0x0000_0C0F;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[2], 0x800, "MSPLIM bits [2:0] are RES0");
    assert_eq!(cpu.regs.r[3], 0xC08, "PSPLIM bits [2:0] are RES0");
    assert_eq!((cpu.regs.msplim, cpu.regs.psplim), (0x800, 0xC08));
}

#[test]
fn v8m_limits_unprivileged_inert_and_ns_aliases_read_zero() {
    let _g = lock_boot();
    // MSR MSPLIM,r0; MRS r2,MSPLIM; MRS r3,MSP_NS; MSR MSP_NS,r0; b.n .
    let main: [u16; 9] = [0xF380, 0x880A, 0xF3EF, 0x820A, 0xF3EF, 0x8388, 0xF380, 0x8888, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.msplim = 0x400;
    cpu.regs.control |= 1; // unprivileged Thread
    cpu.regs.r[0] = 0x800;
    cpu.regs.r[3] = 0xDEAD;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.msplim, 0x400, "unprivileged MSR MSPLIM wrote");
    assert_eq!(cpu.regs.r[2], 0, "unprivileged MRS MSPLIM must read 0");
    assert_eq!(cpu.regs.r[3], 0, "MSP_NS must read 0 without the SE");
    assert_eq!(cpu.regs.msp, 0x2000_2000, "MSR MSP_NS moved MSP");
}

#[test]
fn v8m_stkof_sub_sp_faults_and_leaves_sp() {
    let _g = lock_boot();
    // SUB SP,#0x80 (B0A0) with MSPLIM 0x40 below SP.
    let main: [u16; 2] = [0xB0A0, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.msplim = 0x2000_2000 - 0x40;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "SP write below limit did not take UsageFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "STKOF escalated despite USGFAULTENA");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 20), 0, "UFSR.STKOF (CFSR bit 20) not latched");
    // The fault frame went where the OLD SP said, at the faulting PC.
    let (spc, _) = m0_stacked(&mem);
    assert_eq!(spc, 0x0800_0100, "STKOF not precise at the SUB");
    // SP itself was not written below the limit: the handler runs on the
    // fault frame below the old SP, and the SUB never landed.
    assert_eq!(cpu.regs.r[13], 0x2000_2000 - 32, "handler SP is not the fault frame");
}

#[test]
fn v8m_stkof_push_writes_nothing() {
    let _g = lock_boot();
    // PUSH {r0-r7,lr} (B5FF): 36 bytes, only 32 above the limit.
    let main: [u16; 2] = [0xB5FF, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.msplim = 0x2000_2000 - 0x20;
    for k in 0..10u32 {
        mem.write32(0x2000_2000 - 40 + k * 4, 0x5E5E_0000 + k);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "overflowing PUSH did not take UsageFault");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 20), 0, "UFSR.STKOF not latched for PUSH");
    // The word below the limit the PUSH would have written is untouched;
    // the fault frame itself sits at/above the limit.
    assert_eq!(mem.read32(0x2000_2000 - 36), 0x5E5E_0001, "PUSH wrote below the limit");
}

#[test]
fn v8m_entry_overflow_clamps_and_pends_stkof() {
    let _g = lock_boot();
    // SVC with MSPLIM 0x10 below SP: entry writes only the frame words
    // at/above the limit, stops SP there, and pends STKOF.
    let main: [u16; 2] = [0xDF00, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.msplim = 0x2000_2000 - 0x10;
    for k in 0..8u32 {
        mem.write32(0x2000_2000 - 0x20 + k * 4, 0x5E5E_0000 + k);
    }
    cpu.regs.r[12] = 0xC12;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 60);
    // SVC handler ran (bump+return), then the pended STKOF UsageFault
    // preempted on the way back and its handler spun.
    assert_eq!(mem.read32(M0_SVC_CTR), 1, "SVC handler did not run");
    assert_eq!(mem.read32(M0_USG_CTR), 1, "entry STKOF did not pend UsageFault");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 20), 0, "UFSR.STKOF not latched on entry");
    // Below the limit untouched; at the limit sits stacked R12.
    assert_eq!(mem.read32(0x2000_2000 - 0x20), 0x5E5E_0000, "entry wrote below the limit");
    assert_eq!(mem.read32(0x2000_2000 - 0x10), 0xC12, "R12 not at the limit slot");
}

#[test]
fn v8m_exc_return_encode_legality() {
    use super::{decode_exc_return_v8, encode_exc_return_v8};
    // Absent-tier legal values (S/ES=0, DCRS=1): handler/thread-MSP/
    // thread-PSP, each with and without the FP frame (bit4 clear).
    for (h, p, f, want) in [
        (true, false, false, 0xFFFF_FFB0u32),
        (false, false, false, 0xFFFF_FFB8),
        (false, true, false, 0xFFFF_FFBC),
        (true, false, true, 0xFFFF_FFA0),
        (false, false, true, 0xFFFF_FFA8),
        (false, true, true, 0xFFFF_FFAC),
    ] {
        assert_eq!(encode_exc_return_v8(h, p, f, false), want);
        assert_eq!(decode_exc_return_v8(want, false), Some((h, p, f)));
    }
    // Handler-on-PSP does not exist; DCRS clear, S/ES set (v7-M values
    // F1/F9/FD), and reserved-bit violations are all illegal.
    for bad in [
        0xFFFF_FFB4u32, // Mode=0 + SPSEL=1
        0xFFFF_FF98,    // DCRS=0
        0xFFFF_FFF9,    // v7-M thread MSP (S=ES=1)
        0xFFFF_FFFD,    // v7-M thread PSP
        0xFFFF_FFF1,    // v7-M handler
        0xFFFF_FFB9,    // ES=1 only
        0xFFFF_FBF8,    // bit 7 clear (prefix broken)
    ] {
        assert_eq!(decode_exc_return_v8(bad, false), None, "{bad:#010x} must not decode");
    }
}

#[test]
fn v8m_svc_lr_is_v8_format_and_round_trips() {
    let _g = lock_boot();
    let main: [u16; 2] = [0xDF00, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    // Thread-MSP take: LR = 0xFFFFFFB8.
    cpu.take_exception(sys, &mut mem, -5);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFB8, "v8 thread-MSP EXC_RETURN wrong");
    assert_eq!(cpu.ipsr, 11);
    // Return through it: back to Thread on MSP.
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, 0x0800_0240));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "v8 return did not reach Thread mode");
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "v8 return did not restore MSP");
    // Thread-PSP take: LR = 0xFFFFFFBC, FreeRTOS ARM_CM33_NTZ's seed.
    cpu.regs.control |= 2;
    cpu.regs.psp = 0x2000_1800;
    cpu.regs.r[13] = 0x2000_1800;
    cpu.take_exception(sys, &mut mem, -5);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFBC, "v8 thread-PSP EXC_RETURN wrong");
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, 0x0800_0240));
    assert_eq!(cpu.ipsr, 0);
    assert_ne!(cpu.regs.control & 2, 0, "SPSEL not restored to PSP");
    assert_eq!(cpu.regs.r[13], 0x2000_1800, "PSP not restored after return");
}

#[test]
fn v8m_v7_exc_return_is_invpc() {
    let _g = lock_boot();
    // SVC handler replaced with `bx r0`, r0 = 0xFFFFFFFD (v7-M format):
    // S and ES set, which an S-less v8-M core must reject as INVPC.
    let main: [u16; 2] = [0xDF00, 0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    let handler: [u16; 5] = [0x4801, 0x4700, 0xBF00, 0x0000, 0];
    for (i, w) in handler.iter().enumerate() {
        img[0x240 + i * 2..0x242 + i * 2].copy_from_slice(&w.to_le_bytes());
    }
    img[0x248..0x24C].copy_from_slice(&0xFFFF_FFFDu32.to_le_bytes());
    let (mut cpu, mut mem) = boot(&img);
    cpu.deliver_irqs = true;
    cpu.v8m = true;
    let sys = crate::sys();
    let shcsr = sys.p.read(sys, 0xE000ED24, 4);
    sys.p.write(sys, 0xE000ED24, 4, shcsr | (1 << 18));
    // The INVPC UsageFault must preempt the SVCall handler it was
    // raised from: UsageFault priority byte 0x00 (SHPR1[23:16]),
    // SVCall deprioritised to 0xF0 (SHPR2[31:24] = PRI_11).
    let shpr1 = sys.p.read(sys, 0xE000ED18, 4);
    sys.p.write(sys, 0xE000ED18, 4, shpr1 & !0x00FF_0000);
    let shpr2 = sys.p.read(sys, 0xE000ED1C, 4);
    sys.p.write(sys, 0xE000ED1C, 4, (shpr2 & !0xFF00_0000) | 0xF000_0000);
    cpu.run(sys, &mut mem, 60);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "v7 EXC_RETURN did not take INVPC UsageFault");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    assert_ne!(cfsr & (1 << 18), 0, "UFSR.INVPC not latched");
}

#[test]
fn v8m_udf_takes_usagefault_not_loud_halt() {
    let _g = lock_boot();
    // udf #254 under v8m: decoder faults ride the UsageFault ladder
    // (v8-M has UFSR.UNDEFINSTR), never the v7-M loud halt.
    let main: [u16; 2] = [0xDEFE, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "UDF did not take UsageFault under v8m");
    assert!(cpu.fault.is_none(), "UDF loud-halted under v8m");
}

// ---- S2 PMSAv8 + S3 SecureOnly pins ----
//
// Transcribed from rsemu-cpu-arm v8mtests (MIT, Karpeles Lab 2026):
// the_pmsav8_permission_matrix / an_overlap_is_a_memmanage_fault_with_mmfar
// / tt_reports_the_mpu_region_and_the_permissions (S2) and
// the_stm32u5_idau_holds_back_bit_28_below_the_external_memories /
// the_sau_and_idau_combine_as_security_check_says (S3, RP2350 numbers
// replaced by the STM32U5 IDAU this tree models). Tier note: rsemu's
// SecureOnly enforces NOTHING (no SecureFault — that is the S4
// TrustZone tier); `v8m_secure_only_enforces_nothing` pins exactly
// that instead of inventing an escalation.
fn v8_secure_boot(main: &[u16], usg_en: bool) -> (Cpu, FlatMemory) {
    let (mut cpu, mem) = v8_boot(main, usg_en);
    cpu.secure_only = true;
    crate::system::set_v8m_active(true);
    crate::system::set_secure_only_active(true);
    (cpu, mem)
}

#[test]
fn v8m_tt_against_pmsav8_regions() {
    let _g = lock_boot();
    // TT r0,[r1]; TTT r2,[r1]; TT r3,[r4] (rsemu encodings).
    let main: [u16; 7] = [0xE841, 0xF000, 0xE841, 0xF240, 0xE844, 0xF300, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[1] = 0x840;
    cpu.regs.r[4] = 0x2000;
    crate::system::set_v8m_active(true);
    let sys = crate::sys();
    // PMSAv8 region 2: [0x800,0x8FF] AP10 (privileged read-only).
    sys.p.write(sys, 0xE000_ED98, 4, 2); // RNR=2
    sys.p.write(sys, 0xE000_ED9C, 4, 0x800 | (0b10 << 1)); // RBAR
    sys.p.write(sys, 0xE000_EDA0, 4, 0x8E0 | 1); // RLAR
    sys.p.write(sys, 0xE000_ED94, 4, 0b101); // CTRL ENABLE|PRIVDEFENA
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    let mrvalid = 1 << 16;
    let r = 1 << 18;
    let rw = 1 << 19;
    assert_eq!(cpu.regs.r[0], 2 | mrvalid | r, "TT vs PMSAv8 region 2");
    assert_eq!(cpu.regs.r[2], 2 | mrvalid, "TTT asks as unprivileged");
    assert_eq!(cpu.regs.r[3], r | rw, "background: no MREGION");
    // MPU off: no region named, everything accessible. (Re-fetch sys:
    // v8_boot installed a fresh system instance.)
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    cpu.regs.r[1] = 0x840;
    crate::system::set_v8m_active(true);
    cpu.run(sys, &mut mem, 10);
    assert_eq!(cpu.regs.r[0], r | rw, "MPU off TT");
}

#[test]
fn v8m_overlap_is_memmanage() {
    let _g = lock_boot();
    const MM_CTR: u32 = 0x2000_1010;
    // LDR r0,[r1]; b.n .-4 (loop) — with a MemManage bump handler
    // installed (vector 4 @0x220, the m0_img idiom; m0_img leaves it
    // zero). The loop lets phase 2 re-execute the load at the new r1.
    let main: [u16; 2] = [0x6808, 0xE7FC];
    let mut img = m0_img(&main, 0x0800_0101);
    img[4 * 4..4 * 4 + 4].copy_from_slice(&0x0800_0221u32.to_le_bytes());
    img[0x220..0x230].copy_from_slice(&m0_bump_handler(MM_CTR, false));
    let (mut cpu, mut mem) = boot(&img);
    cpu.deliver_irqs = true;
    cpu.v8m = true;
    crate::system::set_v8m_active(true);
    // RAM addresses (rsemu's 0x800 would land in this tree's boot-flash
    // alias window, where the seed store would not stick).
    mem.write32(0x2000_0800, 0x0BAD_F00D);
    let sys = crate::sys();
    let shcsr = sys.p.read(sys, 0xE000ED24, 4);
    sys.p.write(sys, 0xE000ED24, 4, shcsr | (1 << 18) | (1 << 16)); // USG+MEM enables
    // Two AP01 PMSAv8 regions overlapping at [0x20000880,0x200008FF].
    sys.p.write(sys, 0xE000_ED98, 4, 0);
    sys.p.write(sys, 0xE000_ED9C, 4, 0x2000_0800 | (0b01 << 1));
    sys.p.write(sys, 0xE000_EDA0, 4, 0x2000_08E1);
    sys.p.write(sys, 0xE000_ED98, 4, 1);
    sys.p.write(sys, 0xE000_ED9C, 4, 0x2000_0880 | (0b01 << 1));
    sys.p.write(sys, 0xE000_EDA0, 4, 0x2000_09E1);
    sys.p.write(sys, 0xE000_ED94, 4, 0b101);
    // Phase 1: region 0 alone permits the load (discriminates the v7
    // reading, where the RLAR word decodes as an AP=0 RASR and denies).
    cpu.regs.r[1] = 0x2000_0800;
    cpu.run(sys, &mut mem, 2);
    assert_eq!(mem.read32(MM_CTR), 0, "single-region load faulted");
    assert_eq!(cpu.regs.r[0], 0x0BAD_F00D, "single-region load wrong");
    // Phase 2: the overlapped address is a MemManage-DACCVIOL fault.
    cpu.regs.r[1] = 0x2000_08A0;
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(MM_CTR), 1, "overlap did not take MemManage");
    let cfsr = sys.p.read(sys, 0xE000ED28, 4);
    // MMFSR: DACCVIOL is bit 1 (bit 0 is IACCVIOL), MMARVALID bit 7.
    assert_eq!(cfsr & 0xFF, 0x82, "MMFSR != DACCVIOL|MMARVALID");
    assert_eq!(sys.p.read(sys, 0xE000ED34, 4), 0x2000_08A0, "MMFAR wrong");
}

#[test]
fn secure_only_sau_window_mmio() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut _cpu, _mem) = v8_secure_boot(&main, true);
    let sys = crate::sys();
    // The SAU window (0xE000EDD0..) must be claimed on the F407 SVD
    // map (the SVD MPU block ends at +0x14; the model claims +0x58).
    sys.p.write(sys, 0xE000_EDD8, 4, 0); // SAU_RNR=0
    sys.p.write(sys, 0xE000_EDDC, 4, 0x2000_0000); // SAU_RBAR
    sys.p.write(sys, 0xE000_EDE0, 4, 0x2000_FFE1); // SAU_RLAR
    sys.p.write(sys, 0xE000_EDD0, 4, 1); // SAU_CTRL ENABLE
    assert_eq!(sys.p.read(sys, 0xE000_EDD4, 4), 8, "SAU_TYPE");
    assert_eq!(sys.p.read(sys, 0xE000_EDD0, 4), 1, "SAU_CTRL readback");
    assert_eq!(sys.p.read(sys, 0xE000_EDDC, 4), 0x2000_0000, "SAU_RBAR readback");
    assert_eq!(sys.p.read(sys, 0xE000_EDE0, 4), 0x2000_FFE1, "SAU_RLAR readback");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0, "SFSR reads 0 in SecureOnly");
}

#[test]
fn secure_only_tt_security_half() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (cpu, _mem) = v8_secure_boot(&main, true);
    let sys = crate::sys();
    let tt = |a: u32| cpu.tt_response(sys, a, false, false);
    let s = 1 << 22;
    let ns_rw = (1 << 20) | (1 << 21);
    let r_rw = (1 << 18) | (1 << 19);
    // SAU off, ALLNS clear: everything Secure (MPU off -> R|RW).
    for a in [0x0800_0000u32, 0x2000_0000, 0x4000_0000, 0x6000_0000] {
        assert_eq!(tt(a), s | r_rw, "{a:#010x} secure by default");
    }
    // ALLNS: the STM32U5 IDAU holds back its three Secure aliases.
    sys.p.write(sys, 0xE000_EDD0, 4, 2);
    for a in [0x0C00_0000u32, 0x0FFF_FFE0, 0x3000_0000, 0x3803_0000, 0x5000_0000] {
        assert_eq!(tt(a) & s, s, "{a:#010x} held back by the IDAU");
    }
    for a in [0x0000_0000u32, 0x0800_0000, 0x2000_0000, 0x6000_0000] {
        assert_eq!(tt(a), r_rw | ns_rw, "{a:#010x} non-secure under ALLNS");
    }
    // SAU on, region 0 Non-secure over SRAM.
    sys.p.write(sys, 0xE000_EDD8, 4, 0);
    sys.p.write(sys, 0xE000_EDDC, 4, 0x2000_0000);
    sys.p.write(sys, 0xE000_EDE0, 4, 0x2001_FFE1);
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    assert_eq!(tt(0x2000_1234), (1 << 17) | r_rw | ns_rw, "SREGION 0 valid, NS");
    assert_eq!(tt(0x2002_0000), s | r_rw, "outside the region: Secure");
    // NSC variant (RLAR bit1): Secure and callable, region named.
    sys.p.write(sys, 0xE000_EDE0, 4, 0x2001_FFE3);
    assert_eq!(tt(0x2000_1234), (1 << 17) | s | r_rw, "NSC region");
    // Two regions over one address: Secure, neither named.
    sys.p.write(sys, 0xE000_EDE0, 4, 0x2001_FFE1);
    sys.p.write(sys, 0xE000_EDD8, 4, 1);
    sys.p.write(sys, 0xE000_EDDC, 4, 0x2000_1000);
    sys.p.write(sys, 0xE000_EDE0, 4, 0x2000_1FE1);
    assert_eq!(tt(0x2000_1234), s | r_rw, "SAU overlap: unnamed Secure");
    // Exempt ranges keep the PE's security with no region of either unit.
    assert_eq!(tt(0xE000_ED00), s | r_rw, "SCS exempt");
}

#[test]
fn tz_tt_from_ns_hides_attribution_and_unprivileged_skips_mpu_half() {
    let _g = lock_boot();
    // S6 re-run (rand130): TT executed from Non-secure state must not
    // report SREGION/SRVALID/IREGION/IRVALID (DDI 0553 TT_RESP;
    // rsemu `tt_response_tz` gates the whole attribution half on
    // Secure execution) — ours leaked SRVALID|SREGION=1 to NS while
    // rsemu reported background R|RW only. From Secure the same
    // query names the region. An unprivileged TT returns the
    // security half only: the MPU half is gated on
    // privileged-or-alt (rsemu tz.rs `if privileged || alt`) — the
    // class-5 resolution pin (the original rand057 r2 diff was an
    // LDAB-to-peripheral-hole load, not TT at all).
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    sau_region(sys, 1, 0x2000_3000, 0x2000_3FFF, false); // NS window
    sys.p.write(sys, 0xE000_EDD0, 4, 1); // SAU ENABLE
    // Secure view: region 1 named in the security half.
    let s_resp = cpu.tt_response(sys, 0x2000_3804, false, false);
    assert_ne!(s_resp & (1 << 17), 0, "Secure TT lost SRVALID");
    assert_eq!(s_resp & (0xFF << 8), 1 << 8, "Secure TT SREGION != 1");
    // Non-secure view: security half zero, background R|RW present
    // (MPU off -> default-map data permits, permits_v8 ctrl&1==0).
    cpu.switch_security(sys);
    assert!(!cpu.secure);
    let ns_resp = cpu.tt_response(sys, 0x2000_3804, false, false);
    assert_eq!(ns_resp & ((1 << 17) | (1 << 22) | (1 << 23)), 0, "NS TT leaked attribution: {ns_resp:#x}");
    assert_eq!(ns_resp & (0xFF << 8), 0, "NS TT leaked SREGION: {ns_resp:#x}");
    assert_ne!(ns_resp & (1 << 18), 0, "NS TT lost background R");
    // Unprivileged NS thread: both halves suppressed -> exactly 0.
    cpu.regs.control |= 1; // nPRIV (NS bank)
    assert_eq!(cpu.tt_response(sys, 0x2000_3804, false, false), 0, "unprivileged NS TT not zero");
    // Unprivileged Secure thread: security half still names the
    // region, MPU half (R/RW) suppressed.
    cpu.switch_security(sys);
    assert!(cpu.secure);
    cpu.regs.control |= 1; // nPRIV (Secure bank; CONTROL is banked)
    let su = cpu.tt_response(sys, 0x2000_3804, false, false);
    assert_ne!(su & (1 << 17), 0, "unprivileged Secure TT lost SRVALID");
    assert_eq!(su & ((1 << 18) | (1 << 19)), 0, "unprivileged Secure TT leaked R/RW");
}

#[test]
fn secure_only_exc_return_tier() {
    use super::{decode_exc_return_v8, encode_exc_return_v8};
    // SecureOnly: S|ES set on every entry value (rsemu encode with
    // secure=true) — numerically the ARMv7-M F1/F9/FD (+FP E1/E9/ED).
    for (h, p, f, want) in [
        (true, false, false, 0xFFFF_FFF1u32),
        (false, false, false, 0xFFFF_FFF9),
        (false, true, false, 0xFFFF_FFFD),
        (true, false, true, 0xFFFF_FFE1),
        (false, false, true, 0xFFFF_FFE9),
        (false, true, true, 0xFFFF_FFED),
    ] {
        assert_eq!(encode_exc_return_v8(h, p, f, true), want);
        assert_eq!(decode_exc_return_v8(want, true), Some((h, p, f)));
        assert_eq!(decode_exc_return_v8(want, false), None, "secure value in Absent tier");
    }
    // Absent-tier values are illegal under SecureOnly; mixed S/ES are
    // illegal in both tiers.
    for bad in [0xFFFF_FFB8u32, 0xFFFF_FFF8, 0xFFFF_FFB9] {
        assert_eq!(decode_exc_return_v8(bad, true), None, "{bad:#010x} under SecureOnly");
    }
    assert_eq!(decode_exc_return_v8(0xFFFF_FFF8, false), None, "S-only in Absent tier");
    assert_eq!(decode_exc_return_v8(0xFFFF_FFB9, false), None, "ES-only in Absent tier");
    // The take/return round-trip at CPU level.
    let _g = lock_boot();
    let main: [u16; 2] = [0xDF00, 0xE7FE];
    let (mut cpu, mut mem) = v8_secure_boot(&main, true);
    let sys = crate::sys();
    cpu.take_exception(sys, &mut mem, -5);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFF9, "SecureOnly thread-MSP LR");
    let lr = cpu.regs.r[14];
    assert!(cpu.exception_return(sys, &mut mem, lr, 0x0800_0240));
    assert_eq!(cpu.ipsr, 0, "SecureOnly return did not reach Thread");
}

#[test]
fn v8m_secure_only_enforces_nothing() {
    let _g = lock_boot();
    // LDR r0,[r1]; b.n . with r1 in ALLNS-Non-secure SRAM: the load
    // succeeds, no SecureFault exists in this tier (SFSR reads 0).
    // Regression guard against enforcing attribution early (S4 owns
    // SecureFault); passes pre-S2 by construction.
    let main: [u16; 2] = [0x6808, 0xE7FE];
    let (mut cpu, mut mem) = v8_secure_boot(&main, true);
    cpu.regs.r[1] = 0x2000_1000;
    mem.write32(0x2000_1000, 0xCAFE_F00D);
    let sys = crate::sys();
    sys.p.write(sys, 0xE000_EDD0, 4, 2); // SAU ALLNS: 0x20000000 is NS
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 0xCAFE_F00D, "NS-attributed load was refused");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0, "SFSR nonzero in SecureOnly");
}

// ---- ARMv8.1-M scalar loop instructions (S7a: DLS/LE/WLS + tail half) ----
//
// Encodings clang-verified (-mcpu=cortex-m55, probes in
// .pw-scratch/heliumspike_s7a/pins.s): dls lr,r2 = F042 E001,
// dlstp.32 lr,r2 = F022 E001, le/ltp-to-3-insns-back = F00F/F01F C803,
// wls lr,r3 = F043 C803, wlstp.8 lr,r3 = F003 C803. Semantics per
// DDI0553 (spec only, rsemu has none): DLS LR:=R[Rn]; LE LR-=1 then
// branch while LR!=0; DLSTP/WLSTP record the tail datatype, LETP
// decrements by VLMAX and branches while LR>0 (signed); WLS/WLSTP
// branch to the label on a zero count before touching LR. The
// memset word/byte loop shapes from the AE3 HP image are the
// reference programs (P1/P2 below mirror 0x801b4f5e-0x801b4f6a).

#[test]
fn v8m_dls_le_scalar_loop_counts_and_exits() {
    let _g = lock_boot();
    // movs r2,#5; dls lr,r2; .: adds r0,#1; le lr,. ; b.n .
    let main: [u16; 7] = [0x2205, 0xF042, 0xE001, 0x3001, 0xF00F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 5, "DLS/LE loop did not run the body 5 times");
    assert_eq!(cpu.regs.r[14], 0, "LE exit must leave LR==0");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_010C, "loop exit did not fall through to b.n");
}

#[test]
fn v8m_dls_lr_self_memset_word_shape() {
    let _g = lock_boot();
    // dls lr,lr; .: adds r0,#1; le lr,. ; b.n .
    // (the AE3 memset word-fill shape: LR precomputed = word count,
    // here preset register-directly as the guest computation would)
    let main: [u16; 6] = [0xF04E, 0xE001, 0x3001, 0xF00F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[14] = 3;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 3, "word-fill loop did not run 3 times");
    assert_eq!(cpu.regs.r[14], 0);
}

#[test]
fn v8m_dls_le_one_and_zero_count() {
    let _g = lock_boot();
    // count=1: body once, LE decrements to 0 and falls through.
    let main1: [u16; 7] = [0x2201, 0xF042, 0xE001, 0x3001, 0xF00F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main1, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 1);
    assert_eq!(cpu.regs.r[14], 0);
    // count=0: DLS sets LR=0 (no zero guard — memset guards before
    // DLS); body runs once and LE wraps LR to 0xFFFFFFFF and
    // branches, exactly per the decrement-then-test pseudocode.
    let main0: [u16; 7] = [0x2200, 0xF042, 0xE001, 0x3001, 0xF00F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main0, true);
    cpu.run(sys, &mut mem, 3); // movs, dls, adds
    assert_eq!(cpu.regs.r[0], 1);
    assert_eq!(cpu.regs.r[14], 0, "DLS must copy the zero count verbatim");
    cpu.run(sys, &mut mem, 1); // le: wraps and branches back
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFFF, "LE must decrement before testing");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0106, "LE must branch to the loop body");
    cpu.run(sys, &mut mem, 2); // adds, le
    assert_eq!(cpu.regs.r[0], 2);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFFE);
}

#[test]
fn v8m_dls_le_preserve_flags() {
    let _g = lock_boot();
    // movs r2,#3; cmp r2,#2 (C=1 only); dls lr,r2; .: nop; le lr,. ; b.n .
    let main: [u16; 8] = [0x2203, 0x2A02, 0xF042, 0xE001, 0xBF00, 0xF00F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(
        cpu.regs.xpsr & 0xF000_0000,
        0x2000_0000,
        "DLS/LE/NOP loop clobbered NZCV (cmp left C=1)"
    );
}

#[test]
fn v8m_wls_zero_skip_and_count() {
    let _g = lock_boot();
    // movs r3,#0; wls lr,r3,Lend; .: adds r0,#1; le lr,. ; Lend: movs r0,#7; b.n .
    let main0: [u16; 8] = [0x2300, 0xF043, 0xC803, 0x3001, 0xF00F, 0xC803, 0x2007, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main0, true);
    cpu.regs.r[14] = 0x1234_5678;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 7, "WLS zero count did not skip the body");
    assert_eq!(cpu.regs.r[14], 0x1234_5678, "WLS zero path must not touch LR");
    // movs r3,#2; wls lr,r3,Lend; .: adds r0,#1; le lr,. ; Lend: b.n .
    let main2: [u16; 7] = [0x2302, 0xF043, 0xC803, 0x3001, 0xF00F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main2, true);
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 2, "WLS loop did not run the body twice");
    assert_eq!(cpu.regs.r[14], 0);
}

#[test]
fn v8m_dlstp_letp_tail_counts() {
    let _g = lock_boot();
    // movs r2,#10; dlstp.32 lr,r2; .: nop; letp lr,. ; b.n .
    // VLMAX(.32)=4: 10 -> 6 -> 2 -> -2 (3 iterations, signed exit)
    let main32: [u16; 7] = [0x220A, 0xF022, 0xE001, 0xBF00, 0xF01F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main32, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFFE, "LETP VLMAX(.32) decrement wrong");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_010C, "LETP did not exit the loop");
    // S7b: LETP exit resets LTPSIZE (tail_dt=None), silicon law;
    // the datatype is observable mid-loop only.
    assert_eq!(cpu.tail_dt, None, "LETP exit must reset the tail datatype");
    // dlstp.8 (VLMAX=16): 10 -> -6 (1 iteration)
    let main8: [u16; 7] = [0x220A, 0xF002, 0xE001, 0xBF00, 0xF01F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main8, true);
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFFA, "LETP VLMAX(.8) decrement wrong");
    assert_eq!(cpu.tail_dt, None, "LETP exit must reset the tail datatype");
    // exact multiple: 8 -> 4 -> 0 (2 iterations, LR lands on 0)
    let mainm: [u16; 7] = [0x2208, 0xF022, 0xE001, 0xBF00, 0xF01F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&mainm, true);
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[14], 0, "LETP exact-multiple exit wrong");
}

#[test]
fn v8m_letp_without_dlstp_faults() {
    let _g = lock_boot();
    // .: nop; letp lr,. ; b.n .  — no recorded datatype: UNDEFINED
    // ladder (UsageFault), never a guessed decrement.
    let main: [u16; 4] = [0xBF00, 0xF01F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    cpu.regs.r[14] = 20;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "LETP without DLSTP did not take UsageFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "LETP escalated to HardFault");
    assert!(cpu.fault.is_none(), "LETP loud-halted instead of UsageFault");
    // (LR holds EXC_RETURN after the take — entry overwrites it
    // legitimately; the counter above is the fault proof.)
}

#[test]
fn v8m_wlstp_zero_skip_and_tail() {
    let _g = lock_boot();
    // movs r3,#0; wlstp.8 lr,r3,Lend; .: adds r0,#1; letp lr,. ;
    // Lend: movs r0,#9; b.n .
    let main0: [u16; 8] = [0x2300, 0xF003, 0xC803, 0x3001, 0xF01F, 0xC803, 0x2009, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main0, true);
    cpu.regs.r[14] = 0x1234_5678;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 9, "WLSTP zero count did not skip the body");
    assert_eq!(cpu.regs.r[14], 0x1234_5678, "WLSTP zero path must not touch LR");
    assert_eq!(cpu.tail_dt, None, "WLSTP zero path must not record a datatype");
    // movs r3,#20; wlstp.8 lr,r3,Lend; .: adds r0,#1; letp lr,. ; Lend: b.n .
    // VLMAX(.8)=16: 20 -> 4 -> -12 (2 iterations)
    let main20: [u16; 7] = [0x2314, 0xF003, 0xC803, 0x3001, 0xF01F, 0xC803, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main20, true);
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 2, "WLSTP tail loop iteration count wrong");
    assert_eq!(cpu.regs.r[14], 0xFFFF_FFF4, "WLSTP/LETP LR end-state wrong");
    assert_eq!(cpu.tail_dt, None, "LETP exit must reset the tail datatype");
}

#[test]
fn v8m_dls_le_off_path_loud_faults() {
    let _g = lock_boot();
    // v8m off: DLS keeps its pre-S7a fate (BLX-space fault()).
    let main: [u16; 7] = [0x2205, 0xF042, 0xE001, 0x3001, 0xF00F, 0xC803, 0xE7FE];
    let img = m0_img(&main, 0x0800_0101);
    let (mut cpu, mut mem) = boot(&img);
    assert!(!cpu.v8m);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    assert!(cpu.fault.is_some(), "DLS executed with v8m off");
    assert_eq!(cpu.fault.map(|f| f.pc), Some(0x0800_0102), "fault must be at the DLS");
    assert_eq!(cpu.regs.r[0], 0, "loop body ran with v8m off");
    assert_eq!(cpu.regs.r[2], 5, "movs before the fault must still retire");
}

#[test]
fn v8m_loop_insn_encoding_gates() {
    let _g = lock_boot();
    // DLS with Rn=15 (F04F E001): UNPREDICTABLE source-PC form —
    // excluded, keeps the branch-space fault (UsageFault ladder).
    let main_pc: [u16; 3] = [0xF04F, 0xE001, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main_pc, true);
    cpu.regs.r[14] = 0x1234_5678;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "DLS Rn=15 did not take UsageFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "DLS Rn=15 escalated to HardFault");
    // (LR holds EXC_RETURN after the take; the counter is the proof
    // the encoding faulted instead of executing as DLS.)
    // LE with even imm11 (F00F C002): not a loop encoding (LLVM
    // <unknown>; assemblers never emit) — fault before decrement.
    // Body uses r5 (the fault handler clobbers r0/r1 only).
    let main_ev: [u16; 7] = [0x2202, 0xF042, 0xE001, 0x3501, 0xF00F, 0xC002, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main_ev, true);
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "even-imm11 LE did not take UsageFault");
    assert_eq!(cpu.regs.r[5], 1, "body before the faulted LE must run once");
}

#[test]
fn v8m_le_in_it_block_skipped_when_false() {
    let _g = lock_boot();
    // Hand-encoded (assemblers reject LE in IT — UNPREDICTABLE on
    // silicon; the engine IT model skips false-predicate insns):
    // movs r2,#2; cmp r2,#3 (Z=0); dls lr,r2; ite eq; le lr,next; .: b.n .
    let main: [u16; 8] = [0x2202, 0x2A03, 0xF042, 0xE001, 0xBF0C, 0xF00F, 0xC001, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 40);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[14], 2, "false-predicate LE in IT executed");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_010E, "IT else-slot did not run");
}

// ---- Cortex-M33 TrustZone pins (S4) ----
//
// Transcribed/adapted from rsemu-cpu-arm tztests (MIT, Karpeles Lab
// 2026; see .pw-scratch/rsemu_audit/REPORT.md): bank swap on BXNS,
// AUVIOL/INVEP/INVTRAN/INVER/INVIS SecureFaults with exact SFSR/SFAR,
// SG veneer + BLXNS/FNC_RETURN pair, callee-saved frame signature,
// TTA other-MPU, ITNS hiding/routing, BFHFNMINS routing, PRIS boost,
// per-state SysTick. Tier: v8m + tz latches (SecureOnly off).
const M0_SF_CTR: u32 = 0x2000_1010;

fn tz_boot_img(img: &[u8]) -> (Cpu, FlatMemory) {
    let (mut cpu, mem) = boot(img);
    cpu.deliver_irqs = true;
    cpu.v8m = true;
    cpu.tz = true;
    crate::system::set_v8m_active(true);
    crate::system::set_tz_active(true);
    crate::system::set_current_secure(true);
    let sys = crate::sys();
    let shcsr = sys.p.read(sys, 0xE000ED24, 4);
    // USG|MEM|BUSFAULT|SECUREFAULT enables.
    sys.p.write(sys, 0xE000ED24, 4, shcsr | (1 << 18) | (1 << 16) | (1 << 17) | (1 << 19));
    (cpu, mem)
}

fn tz_boot(main: &[u16]) -> (Cpu, FlatMemory) {
    let mut img = m0_img(main, 0x0800_0101);
    img[7 * 4..7 * 4 + 4].copy_from_slice(&0x0800_0301u32.to_le_bytes());
    img[0x300..0x310].copy_from_slice(&m0_bump_handler(M0_SF_CTR, false));
    tz_boot_img(&img)
}

fn sau_region(sys: &crate::system::WasmSystem, n: u32, base: u32, limit: u32, nsc: bool) {
    // RLAR = limit[31:5] | NSC(bit1) | ENABLE(bit0); the limit's low
    // bits come from the |0x1F in the match, never from the value.
    sys.p.write(sys, 0xE000_EDD8, 4, n);
    sys.p.write(sys, 0xE000_EDDC, 4, base);
    sys.p.write(sys, 0xE000_EDE0, 4, (limit & !0x1F) | 1 | if nsc { 2 } else { 0 });
}

#[test]
fn tz_exc_return_encode_decode() {
    use super::{decode_exc_return_tz, encode_exc_return_tz, FNC_RETURN, INTEGRITY_SIGNATURE};
    assert_eq!(FNC_RETURN, 0xFEFF_FFFF);
    assert_eq!(INTEGRITY_SIGNATURE, 0xFEFA_125B);
    // (from_handler, from_psp, fp, from_secure, to_secure)
    for (h, p, f, fs, ts) in [
        (false, false, false, true, true),
        (false, true, false, true, false),
        (true, false, false, false, false),
        (false, false, true, true, false),
        (true, false, true, false, true),
    ] {
        let v = encode_exc_return_tz(h, p, f, fs, ts);
        assert_eq!(v >> 7, 0x1FF_FFFF, "prefix {v:#010x}");
        assert_eq!(decode_exc_return_tz(v), Some((h, p, f, fs, ts, true)), "roundtrip {v:#010x}");
    }
    // Secure thread value: S|ES|DCRS set (0xFFFFFFF9-class with FType
    // for FP); NS->NS: neither. Handler-on-PSP and bit1 are illegal.
    assert_eq!(encode_exc_return_tz(false, false, false, true, true), 0xFFFF_FFF9);
    assert_eq!(encode_exc_return_tz(false, false, false, false, false), 0xFFFF_FFB8);
    assert_eq!(decode_exc_return_tz(0xFFFF_FFB4), None, "handler+PSP illegal");
    assert_eq!(decode_exc_return_tz(0xFFFF_FFBA), None, "RES0 bit1 illegal");
    assert_eq!(decode_exc_return_tz(0x0FFF_FFB8), None, "prefix illegal");
}

#[test]
fn tz_bank_swap_msp_ns_roundtrip() {
    let _g = lock_boot();
    // MSR MSP_NS,r0 (F380 8888); BXNS r1 (470C); b.ns
    let main: [u16; 4] = [0xF380, 0x8888, 0x470C, 0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[0x140..0x142].copy_from_slice(&0xE7FEu16.to_le_bytes()); // NS spin
    // BXNS lands at 0x140 (main is only 3 insns: 0x100,0x104,0x108).
    let (mut cpu, mut mem) = tz_boot_img(&img);
    cpu.regs.r[0] = 0x2000_3000;
    cpu.regs.r[1] = 0x0800_0140; // even: BranchToNS leaves Secure
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0140, 0x0800_017F, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 1); // SAU ENABLE
    cpu.run(sys, &mut mem, 12);
    no_fault(&cpu, &mem);
    assert!(!cpu.secure, "BXNS did not enter Non-secure state");
    assert!(!crate::system::current_secure(), "CURRENT_SECURE stale after swap");
    assert_eq!(cpu.regs.msp, 0x2000_3000, "live MSP is not the MSP_NS bank");
    assert_eq!(cpu.other.msp, 0x2000_2000, "Secure MSP bank not preserved");
}

#[test]
fn tz_auviol_securefault_exact() {
    let _g = lock_boot();
    // LDR r0,[r1]; b.ns
    let main: [u16; 2] = [0x6808, 0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    cpu.regs.r[1] = 0x2000_1800;
    mem.write32(0x2000_1800, 0x1234_5678);
    let sys = crate::sys();
    // SRAM window regionless (= Secure); main flash carved NS so the
    // NS thread itself can fetch (SAU regions are NS/NSC carve-outs,
    // never Secure carve-ins — rsemu attribution law).
    sau_region(sys, 0, 0x0800_0100, 0x0800_017F, false);
    sau_region(sys, 1, 0x2000_3000, 0x2000_3FFF, false); // NS stack window
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.other.msp = 0x2000_3800;
    cpu.switch_security(sys);
    assert!(!cpu.secure);
    cpu.run(sys, &mut mem, 30);
    assert_eq!(mem.read32(M0_SF_CTR), 1, "AUVIOL did not take SecureFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "SecureFault escalated despite SECUREFAULTENA");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0x48, "SFSR != AUVIOL|SFARVALID");
    assert_eq!(sys.p.read(sys, 0xE000_EDE8, 4), 0x2000_1800, "SFAR wrong");
    assert!(cpu.secure, "SecureFault not taken to Secure state");
    assert_eq!(cpu.ipsr, 7, "not in the SecureFault handler");
}

#[test]
fn tz_invep_and_invtran_fetches() {
    let _g = lock_boot();
    // INVEP: NS BLX into Secure (non-NSC) flash.
    {
        let main: [u16; 2] = [0x4788, 0xE7FE]; // BLX r1; b.ns
        let (mut cpu, mut mem) = tz_boot(&main);
        cpu.regs.r[1] = 0x0800_0181;
        let sys = crate::sys();
        // 0x180 window deliberately regionless: unmatched = Secure.
        sau_region(sys, 1, 0x0800_0000, 0x0800_017F, false); // NS
        sau_region(sys, 2, 0x2000_3000, 0x2000_3FFF, false); // NS stack window
        sys.p.write(sys, 0xE000_EDD0, 4, 1);
        cpu.other.msp = 0x2000_3800;
        cpu.switch_security(sys);
        cpu.run(sys, &mut mem, 20);
        assert_eq!(mem.read32(M0_SF_CTR), 1, "INVEP fetch did not fault");
        assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0x01, "SFSR != INVEP");
        assert!(cpu.secure, "INVEP not taken to Secure");
    }
    // INVTRAN: Secure plain branch into NS flash.
    {
        let main: [u16; 2] = [0x4788, 0xE7FE];
        let (mut cpu, mut mem) = tz_boot(&main);
        cpu.regs.r[1] = 0x0800_0141;
        let sys = crate::sys();
        sau_region(sys, 0, 0x0800_0140, 0x0800_017F, false); // NS
        sys.p.write(sys, 0xE000_EDD0, 4, 1);
        cpu.run(sys, &mut mem, 20);
        assert_eq!(mem.read32(M0_SF_CTR), 1, "INVTRAN fetch did not fault");
        assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0x10, "SFSR != INVTRAN");
        assert!(cpu.secure, "INVTRAN not taken to Secure");
    }
}

#[test]
fn tz_sg_veneer_and_bxns_return() {
    let _g = lock_boot();
    // Main (NS): BLX r1; b.ns. Veneer @0x180: SG; movs r0,#7; BXNS lr.
    let main: [u16; 2] = [0x4788, 0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[0x180..0x182].copy_from_slice(&0xE97Fu16.to_le_bytes());
    img[0x182..0x184].copy_from_slice(&0xE97Fu16.to_le_bytes());
    img[0x184..0x186].copy_from_slice(&0x2007u16.to_le_bytes());
    img[0x186..0x188].copy_from_slice(&0x4774u16.to_le_bytes()); // BXNS lr
    let (mut cpu, mut mem) = tz_boot_img(&img);
    cpu.regs.r[1] = 0x0800_0181;
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0180, 0x0800_01BF, true); // NSC veneer window
    sau_region(sys, 1, 0x0800_0000, 0x0800_017F, false); // NS code
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.other.msp = 0x2000_2000;
    cpu.switch_security(sys);
    cpu.run(sys, &mut mem, 12);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 7, "Secure veneer body did not run");
    assert!(!cpu.secure, "BXNS lr did not return to Non-secure");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0102, "did not land back after the BLX");
}

#[test]
fn tz_blxns_fnc_return_pair() {
    let _g = lock_boot();
    // Main (Secure): BLXNS r1; b.ns. NS code @0x140: movs r0,#9; bx lr.
    let main: [u16; 2] = [0x478C, 0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[0x140..0x142].copy_from_slice(&0x2009u16.to_le_bytes());
    img[0x142..0x144].copy_from_slice(&0x4770u16.to_le_bytes()); // bx lr -> FNC_RETURN
    let (mut cpu, mut mem) = tz_boot_img(&img);
    cpu.regs.r[1] = 0x0800_0140; // even: call out of Secure state
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0140, 0x0800_017F, false); // NS callee
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.run(sys, &mut mem, 12);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 9, "NS callee did not run");
    assert!(cpu.secure, "FNC_RETURN did not re-enter Secure state");
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "stack pair not consumed");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0102, "did not return after the BLXNS");
    assert_eq!(mem.read32(0x2000_1FF8), 0x0800_0103, "pushed return address wrong");
}

#[test]
fn tz_callee_signature_pass() {
    let _g = lock_boot();
    // NS-targeted IRQ0 (ITNS bit0): taking it from Secure thread pushes
    // the callee frame; the NS handler's return must restore R4-R11.
    let main: [u16; 1] = [0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[16 * 4..16 * 4 + 4].copy_from_slice(&0x0800_0341u32.to_le_bytes());
    img[0x340..0x350].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    // SAU: main flash regionless (= Secure); NS flash handlers and NS
    // SRAM counters carved out (SAU regions are NS/NSC only).
    sau_region(sys, 1, 0x0800_0200, 0x0800_03FF, false);
    sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    sys.p.write(sys, 0xE000_E380, 4, 1); // ITNS0: IRQ0 -> NS
    sys.p.write(sys, 0xE000_E100, 4, 1); // ISER0: enable IRQ0
    for i in 0..8u32 {
        cpu.regs.r[4 + i as usize] = 0xC000_0000 + i;
    }
    cpu.nvic_cell(sys).borrow_mut().set_intr_pending(0);
    cpu.run(sys, &mut mem, 60);
    assert_eq!(mem.read32(M0_SVC_CTR), 1, "NS handler did not run");
    assert!(cpu.secure, "return did not re-enter Secure state");
    assert_eq!(cpu.ipsr, 0, "not back in Thread mode");
    for i in 0..8u32 {
        assert_eq!(cpu.regs.r[4 + i as usize], 0xC000_0000 + i, "R{} clobbered across the NS take", 4 + i);
    }
    assert!(cpu.fault.is_none(), "callee return faulted: {:?}", cpu.fault);
}

#[test]
fn tz_callee_signature_invis() {
    let _g = lock_boot();
    // Same take driven by hand; corrupt the integrity signature on the
    // Secure stack, then return: INVIS SecureFault, frame untouched.
    let main: [u16; 1] = [0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[16 * 4..16 * 4 + 4].copy_from_slice(&0x0800_0341u32.to_le_bytes());
    img[0x340..0x350].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    // SecureFault handler in the Secure flash window @0x1C0.
    img[7 * 4..7 * 4 + 4].copy_from_slice(&0x0800_01C1u32.to_le_bytes());
    img[0x1C0..0x1D0].copy_from_slice(&m0_bump_handler(M0_SF_CTR, false));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sau_region(sys, 1, 0x0800_0200, 0x0800_03FF, false);
    sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    sys.p.write(sys, 0xE000_E380, 4, 1);
    sys.p.write(sys, 0xE000_E100, 4, 1);
    cpu.regs.r[4] = 0xABCD_1234;
    cpu.other.msp = 0x2000_1800; // NS bank MSP in the NS SRAM window (SF frame lands here)
    cpu.take_exception(sys, &mut mem, 0);
    assert!(!cpu.secure, "IRQ0 take did not switch to Non-secure");
    assert_eq!(cpu.regs.r[4], 0, "Secure R4 leaked into the NS handler");
    let frame = cpu.other.msp;
    assert_eq!(mem.read32(frame), 0xFEFA_125B, "integrity signature missing/wrong");
    assert_eq!(mem.read32(frame.wrapping_add(8)), 0xABCD_1234, "R4 not in callee frame");
    assert_eq!(mem.read32(frame.wrapping_add(12)), 0, "R5 slot wrong");
    let lr = cpu.regs.r[14];
    mem.write32(frame, 0xDEAD_BEEF); // damage the signature
    assert!(cpu.exception_return(sys, &mut mem, lr, 0x0800_0340), "INVIS return path failed");
    cpu.run(sys, &mut mem, 10);
    assert_eq!(mem.read32(M0_SF_CTR), 1, "INVIS did not take SecureFault");
    assert_ne!(sys.p.read(sys, 0xE000_EDE4, 4) & (1 << 1), 0, "SFSR.INVIS not latched");
}

#[test]
fn tz_inver_forged_exc_return() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    sau_region(sys, 0, 0x2000_3000, 0x2000_3FFF, false); // NS stack window
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.other.msp = 0x2000_3800;
    cpu.switch_security(sys); // NS thread
    cpu.take_exception(sys, &mut mem, -5); // SVC in NS state
    assert!(!cpu.secure);
    let forged = super::encode_exc_return_tz(false, false, false, false, true);
    assert!(cpu.exception_return(sys, &mut mem, forged, 0x0800_0100), "INVER path failed");
    cpu.run(sys, &mut mem, 10);
    assert_eq!(mem.read32(M0_SF_CTR), 1, "INVER did not take SecureFault");
    assert_ne!(sys.p.read(sys, 0xE000_EDE4, 4) & (1 << 2), 0, "SFSR.INVER not latched");
    assert!(cpu.secure, "INVER handler not in Secure state");
}

#[test]
fn tz_sf_escalates_to_hf_from_svc_handler_priority() {
    // S6 class 9 (rand053 family): NS `svc` takes the NS-banked SVC
    // handler @0x240, which sits OUTSIDE the NS SAU window, so the
    // handler's first fetch is INVEP -- the handler body never runs
    // (SVC_CTR stays 0 in the oracle traces). Rsemu `resolve`
    // (exec/tz.rs:863-869) escalates a SecureFault whose priority is
    // >= the execution priority to HardFault: SecureFault's priority
    // is the programmable SHPR1 byte (default 0), NOT a fixed -1, and
    // the SVC handler executes at priority 0 (default), so the INVEP
    // SecureFault escalates to the Secure HardFault. Pre-fix this
    // landed in the SecureFault handler (SF_CTR=1, HF_CTR=0).
    let _g = lock_boot();
    let main: [u16; 4] = [0xF380, 0x8888, 0x470C, 0xE7FE]; // MSR MSP_NS,r0; BXNS r1; park
    let mut img = m0_img(&main, 0x0800_0101);
    img[7 * 4..7 * 4 + 4].copy_from_slice(&0x0800_0301u32.to_le_bytes()); // SF vec -> @0x300
    img[0x300..0x310].copy_from_slice(&m0_bump_handler(M0_SF_CTR, false));
    // NS stub @0x140: svc #0; park
    img[0x140..0x142].copy_from_slice(&0xDF00u16.to_le_bytes());
    img[0x142..0x144].copy_from_slice(&0xE7FEu16.to_le_bytes());
    let (mut cpu, mut mem) = tz_boot_img(&img);
    cpu.regs.r[0] = 0x2000_3800;
    cpu.regs.r[1] = 0x0800_0140;
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0140, 0x0800_017F, false); // NS code window (stub only)
    sau_region(sys, 1, 0x2000_3000, 0x2000_3FFF, false); // NS stack window
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.run(sys, &mut mem, 80);
    assert_eq!(mem.read32(M0_SVC_CTR), 0, "SVC handler body ran (fetch INVEP expected)");
    assert_eq!(mem.read32(M0_SF_CTR), 0, "SecureFault taken directly instead of escalating to HardFault");
    assert_eq!(mem.read32(M0_HF_CTR), 1, "INVEP SecureFault did not escalate to HardFault");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4) & 1, 1, "SFSR.INVER/INVEP not latched (INVEP bit)");
    assert!(cpu.secure, "escalated HardFault not in Secure state");
    assert_eq!(cpu.ipsr, 3, "not in the HardFault handler");
}

#[test]
fn tz_invpc_decode_fail_takes_usagefault_after_deactivate() {
    // Return-fault escalation kind INVPC (rsemu `resolve`, Auto target):
    // an illegal EXC_RETURN value (0xFFFFFFFB: RES0 bit1 set) latches
    // UFSR.INVPC and takes UsageFault when
    // enabled and its priority (default 0) beats the POST-deactivate
    // execution priority (thread = 256 here, because rsemu deactivates
    // the returning exception before `return_fault`). Pre-fix ours
    // raised with the SVC entry still active at priority 0, so
    // UsageFault (group 0 >= 0) wrongly escalated to HardFault.
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    cpu.take_exception(sys, &mut mem, -5); // SVC in Secure state
    assert!(cpu.secure);
    assert!(cpu.exception_return(sys, &mut mem, 0xFFFF_FFFB, 0x0800_0240), "INVPC path failed");
    cpu.run(sys, &mut mem, 10);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "INVPC did not take UsageFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "INVPC wrongly escalated to HardFault");
    assert_ne!(sys.p.read(sys, 0xE000_ED28, 4) & (1 << 18), 0, "UFSR.INVPC not latched");
    assert_eq!(cpu.ipsr, 6, "not in the UsageFault handler");
}

#[test]
fn tz_invpc_es_mismatch_not_active() {
    // S6 class 9, ValidateExceptionReturn second arm (rsemu exec/tz.rs:1168:
    // `!is_active_for(returning, es)` -> Trap::INVPC): a Secure SVC handler
    // returns with a forged EXC_RETURN claiming ES=Non-secure (DCRS=1, so
    // the INVER gate does not fire). The Secure SVC instance is active, the
    // Non-secure one is not, so the return is INVPC -- a UsageFault once
    // deactivated (exec prio back to thread 256), NOT the INVIS SecureFault
    // the callee-shield pre-check would otherwise produce from the frame's
    // stacked R0. Pre-fix (no is_active check) this took SecureFault.
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    cpu.take_exception(sys, &mut mem, -5); // SVC in Secure state
    assert!(cpu.secure);
    let forged = super::encode_exc_return_tz_d(false, false, false, true, false, true);
    assert!(cpu.exception_return(sys, &mut mem, forged, 0x0800_0240), "INVPC path failed");
    cpu.run(sys, &mut mem, 10);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "ES-mismatch return did not take UsageFault (INVPC)");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "INVPC wrongly escalated to HardFault");
    assert_eq!(mem.read32(M0_SF_CTR), 0, "ES-mismatch return took SecureFault instead of INVPC");
    assert_ne!(sys.p.read(sys, 0xE000_ED28, 4) & (1 << 18), 0, "UFSR.INVPC not latched");
    assert_eq!(cpu.ipsr, 6, "not in the UsageFault handler");
}

#[test]
fn tz_invpc_stacked_ipsr_contradicts_thread() {
    // S6 class 9, PopStack IPSR contradiction (rsemu exec/tz.rs:1245:
    // `thread != (psr & EXCEPTION == 0)` -> Trap::INVPC): a THREAD return
    // magic over a frame whose stacked xPSR claims to be in handler mode
    // (IPSR=SVCall). Deactivated first, so with USGFAULTENA set the INVPC
    // takes UsageFault. Pre-fix the return silently entered thread mode.
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    cpu.take_exception(sys, &mut mem, -5); // SVC in Secure state
    let sp = cpu.regs.r[13];
    let xpsr = mem.read32(sp.wrapping_add(28));
    mem.write32(sp.wrapping_add(28), xpsr | 11); // stacked IPSR := SVCall
    let lr = cpu.regs.r[14]; // hardware thread-return magic
    assert!(cpu.exception_return(sys, &mut mem, lr, 0x0800_0240), "INVPC path failed");
    cpu.run(sys, &mut mem, 10);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "IPSR-contradiction return did not take UsageFault (INVPC)");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "INVPC wrongly escalated to HardFault");
    assert_ne!(sys.p.read(sys, 0xE000_ED28, 4) & (1 << 18), 0, "UFSR.INVPC not latched");
    assert_eq!(cpu.ipsr, 6, "not in the UsageFault handler");
}

#[test]
fn tz_invpc_stacked_ipsr_contradicts_handler_escalates() {
    // Same PopStack contradiction on a HANDLER return (stacked IPSR=0,
    // magic says handler), nested under a priority-0 outer SVC: after
    // deactivating the inner entry the execution priority is the outer
    // handler's 0, so the INVPC UsageFault (group 0 >= 0) escalates to
    // HardFault per rsemu `resolve` (exec/tz.rs:863-869). Pre-fix the
    // forged return silently resumed the outer handler.
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    cpu.take_exception(sys, &mut mem, -5); // outer SVC (priority 0)
    cpu.take_exception(sys, &mut mem, -5); // inner SVC
    let sp = cpu.regs.r[13];
    let xpsr = mem.read32(sp.wrapping_add(28));
    mem.write32(sp.wrapping_add(28), xpsr & !0x1FF); // stacked IPSR := 0 (thread)
    let inner_lr = super::encode_exc_return_tz(true, false, false, true, true);
    assert!(cpu.exception_return(sys, &mut mem, inner_lr, 0x0800_0240), "INVPC path failed");
    cpu.run(sys, &mut mem, 10);
    assert_eq!(mem.read32(M0_HF_CTR), 1, "nested INVPC did not escalate to HardFault");
    assert_eq!(mem.read32(M0_USG_CTR), 0, "INVPC wrongly taken as UsageFault under outer prio 0");
    assert_ne!(sys.p.read(sys, 0xE000_ED28, 4) & (1 << 18), 0, "UFSR.INVPC not latched");
    assert_eq!(cpu.ipsr, 3, "not in the HardFault handler");
}

#[test]
fn tz_tta_from_ns_is_undefined() {
    // S6 class-9 sibling (rand054 family): TTA from Non-secure state is
    // UNDEFINED (rsemu `test_target`, exec/tz.rs:761 `alt && ns`), even
    // on a TrustZone part -- only Secure-state TTA may query the other
    // state's MPU. With the NS USGFAULTENA clear (default NS bank) the
    // UNDEFINED escalates to the Secure HardFault and SFSR stays 0.
    // Pre-fix the TTA executed and returned a response, faulting later
    // at a wild store as AUVIOL instead.
    let _g = lock_boot();
    let main: [u16; 3] = [0xE842, 0xF0C0, 0xE7FE]; // TTA r0,[r2]; park
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0100, 0x0800_017F, false); // NS code window (main)
    sau_region(sys, 1, 0x2000_3000, 0x2000_3FFF, false); // NS stack window
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.other.msp = 0x2000_3800;
    cpu.switch_security(sys); // NS thread
    assert!(!cpu.secure);
    cpu.regs.r[0] = 0xDEAD_BEEF;
    cpu.regs.r[2] = 0x2000_2004;
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 0, "NS TTA took UsageFault despite NS USGFAULTENA clear");
    assert_eq!(mem.read32(M0_HF_CTR), 1, "NS TTA did not escalate to HardFault");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0, "SFSR latched for an UNDEFINED fault");
    assert!(cpu.secure, "escalated HardFault not in Secure state");
    assert_eq!(cpu.ipsr, 3, "not in the HardFault handler");
}

#[test]
fn tz_tta_reports_other_mpu() {
    let _g = lock_boot();
    for (op2, tag) in [(0xF000u16, "TT"), (0xF080, "TTA")] {
        let main: [u16; 3] = [0xE841, op2, 0xE7FE];
        let (mut cpu, mut mem) = tz_boot(&main);
        cpu.regs.r[1] = 0x2000_2004;
        let sys = crate::sys();
        // Secure MPU region0 AP00 (priv RW) over [0x20002000,0x2000201F].
        sys.p.write(sys, 0xE000_ED98, 4, 0);
        sys.p.write(sys, 0xE000_ED9C, 4, 0x2000_2000);
        sys.p.write(sys, 0xE000_EDA0, 4, 0x2000_2001);
        sys.p.write(sys, 0xE000_ED94, 4, 0b101); // ENABLE|PRIVDEFENA (stack fetch survives)
        // NS bank region0 AP10 (priv RO) — programmed through the swap.
        cpu.other.msp = 0x2000_2000;
        cpu.switch_security(sys);
        sys.p.write(sys, 0xE000_ED98, 4, 0);
        sys.p.write(sys, 0xE000_ED9C, 4, 0x2000_2000 | (0b10 << 1));
        sys.p.write(sys, 0xE000_EDA0, 4, 0x2000_2001);
        sys.p.write(sys, 0xE000_ED94, 4, 0b101);
        cpu.switch_security(sys);
        crate::system::set_mpu_enabled(true);
        cpu.run(sys, &mut mem, 10);
        no_fault(&cpu, &mem);
        let want = if tag == "TT" {
            (1 << 16) | (1 << 18) | (1 << 19) | (1 << 22) // MRVALID|R|RW|S
        } else {
            (1 << 16) | (1 << 18) | (1 << 22) // MRVALID|R|S (banked RO)
        };
        assert_eq!(cpu.regs.r[0], want, "{tag} response wrong");
    }
}

#[test]
fn tz_tta_movs_leave_apsr_q_unchanged_rand071() {
    // S6 rand071 discrimination pin (§229 candidate NEW class RESOLVED
    // as harness artefact — see .pw-scratch/rand071/REPORT.md):
    // ARM ARM DDI 0553 C2.4 TT Operation is only `R[d] = TTResp(...)`
    // — no flag update of any kind; APSR.Q is set only by saturating
    // arithmetic / certain multiplies (sticky, MSR-cleared). rsemu
    // `test_target` (exec/tz.rs:760) likewise sets no Q: its only Q
    // setters are the DSP saturating ops (exec.rs:5109/5123/5139/5155).
    // Minimal probes on rsemu (Interp) confirm: TTA alone (unmatched
    // 0x5c7d, RAM and flash addrs), TTA+MOVS, MOVS+TTA, TTA+NOP+MOVS
    // all leave Q=0 with r6=0x17 from the MOVS. The rand071 Q+r6
    // divergence came from the preceding `STR r2,[r1=0x08000100]`
    // self-modifying store landing in rsemu's RAM-backed flash alias
    // (rewriting the stream to decode F780 2617 = USAT r6,#23,r0,LSL#8
    // at 0x104), while our flash stores drop (mem.rs:393 NOR law).
    // These pins lock the silicon law on OUR decoder: TT-family and
    // MOVS never touch Q (either seed), and a guest store to flash
    // does not self-modify the fetched stream.
    const Q: u32 = 1 << 27;
    let _g = lock_boot();
    // Case A: Q seeded 0, unmatched target (rand071's 0x5c7d).
    {
        let main: [u16; 4] = [0xE842, 0xF780, 0x2617, 0xE7FE]; // TTA r7,[r2]; MOVS r6,#0x17; park
        let (mut cpu, mut mem) = tz_boot(&main);
        cpu.regs.r[2] = 0x0000_5C7D;
        cpu.regs.r[6] = 0xDEAD_BEEF;
        cpu.regs.r[7] = 0xDEAD_BEEF;
        cpu.regs.xpsr &= !Q;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 12);
        no_fault(&cpu, &mem);
        assert_ne!(cpu.regs.r[7], 0xDEAD_BEEF, "TTA wrote no response");
        assert_eq!(cpu.regs.r[6], 0x17, "MOVS after TTA wrong");
        assert_eq!(cpu.regs.xpsr & Q, 0, "TTA/MOVS set APSR.Q from 0");
    }
    // Case B: Q seeded 1 (sticky) — TT/MOVS must not clear it either.
    {
        let main: [u16; 4] = [0xE842, 0xF780, 0x2617, 0xE7FE];
        let (mut cpu, mut mem) = tz_boot(&main);
        cpu.regs.r[2] = 0x0000_5C7D;
        cpu.regs.r[6] = 0xDEAD_BEEF;
        cpu.regs.xpsr |= Q;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 12);
        no_fault(&cpu, &mem);
        assert_eq!(cpu.regs.r[6], 0x17, "MOVS after TTA wrong (Q seeded)");
        assert_ne!(cpu.regs.xpsr & Q, 0, "TTA/MOVS cleared sticky APSR.Q");
    }
    // Case C: rand071 exact shape — the STR to the flash code address
    // must NOT self-modify the stream (silicon NOR flash: guest stores
    // are ignored absent the FLASH_CR program sequence).
    {
        let main: [u16; 6] = [0x600A, 0xE842, 0xF780, 0x2617, 0xE7FE, 0xE7FE];
        // STR r2,[r1]; TTA r7,[r2]; MOVS r6,#0x17; park
        let (mut cpu, mut mem) = tz_boot(&main);
        cpu.regs.r[1] = 0x0800_0100; // this STR's own address (main base)
        cpu.regs.r[2] = 0x0000_5C7D;
        cpu.regs.r[6] = 0xDEAD_BEEF;
        cpu.regs.r[7] = 0xDEAD_BEEF;
        cpu.regs.xpsr &= !Q;
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 14);
        no_fault(&cpu, &mem);
        assert_eq!(mem.read32(0x0800_0100), 0xE842_600A, "flash store landed (self-modifies)");
        assert_ne!(cpu.regs.r[7], 0xDEAD_BEEF, "TTA response lost to self-modifying STR");
        assert_eq!(cpu.regs.r[6], 0x17, "MOVS decoded as USAT (self-modifying STR landed)");
        assert_eq!(cpu.regs.xpsr & Q, 0, "APSR.Q set by self-modifying shape");
    }
}

#[test]
fn tz_tta_match_leaves_apsr_q_unchanged_rand071() {
    // Match-side companion: TTA against an MPU-matched target (the
    // tz_tta_reports_other_mpu setup, alt-domain RO bank) also leaves
    // APSR.Q untouched, from either seed. Response word unchanged.
    const Q: u32 = 1 << 27;
    let _g = lock_boot();
    for seed_q in [0u32, Q] {
        let main: [u16; 4] = [0xE841, 0xF080, 0x2617, 0xE7FE]; // TTA r0,[r1]; MOVS r6,#0x17; park
        let (mut cpu, mut mem) = tz_boot(&main);
        cpu.regs.r[1] = 0x2000_2004;
        cpu.regs.r[6] = 0xDEAD_BEEF;
        cpu.regs.xpsr = (cpu.regs.xpsr & !Q) | seed_q;
        let sys = crate::sys();
        // Secure MPU region0 AP00 (priv RW) over [0x20002000,0x2000201F].
        sys.p.write(sys, 0xE000_ED98, 4, 0);
        sys.p.write(sys, 0xE000_ED9C, 4, 0x2000_2000);
        sys.p.write(sys, 0xE000_EDA0, 4, 0x2000_2001);
        sys.p.write(sys, 0xE000_ED94, 4, 0b101); // ENABLE|PRIVDEFENA
        // NS bank region0 AP10 (priv RO) — programmed through the swap.
        cpu.other.msp = 0x2000_2000;
        cpu.switch_security(sys);
        sys.p.write(sys, 0xE000_ED98, 4, 0);
        sys.p.write(sys, 0xE000_ED9C, 4, 0x2000_2000 | (0b10 << 1));
        sys.p.write(sys, 0xE000_EDA0, 4, 0x2000_2001);
        sys.p.write(sys, 0xE000_ED94, 4, 0b101);
        cpu.switch_security(sys);
        crate::system::set_mpu_enabled(true);
        cpu.run(sys, &mut mem, 12);
        no_fault(&cpu, &mem);
        assert_eq!(
            cpu.regs.r[0],
            (1 << 16) | (1 << 18) | (1 << 22), // MRVALID|R|S (banked RO)
            "TTA match response wrong (Q seed {seed_q:#x})"
        );
        assert_eq!(cpu.regs.r[6], 0x17, "MOVS after matched TTA wrong");
        assert_eq!(cpu.regs.xpsr & Q, seed_q, "matched TTA touched APSR.Q (seed {seed_q:#x})");
    }
}

#[test]
fn tz_itns_hides_secure_irq() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    sys.p.write(sys, 0xE000_E100, 4, 1 << 2); // enable IRQ2 (Secure-targeted)
    cpu.nvic_cell(sys).borrow_mut().set_intr_pending(2);
    assert_ne!(sys.p.read(sys, 0xE000_E100, 4) & (1 << 2), 0, "ISER2 hidden in Secure");
    cpu.switch_security(sys); // -> NS
    assert_eq!(sys.p.read(sys, 0xE000_E100, 4) & (1 << 2), 0, "ISER2 visible from NS");
    assert_eq!(sys.p.read(sys, 0xE000_E380, 4), 0, "ITNS reads nonzero from NS");
    sys.p.write(sys, 0xE000_E380, 4, 1 << 2); // NS write: ignored
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.read(sys, 0xE000_E380, 4), 0, "NS ITNS write landed");
    sys.p.write(sys, 0xE000_E380, 4, 1 << 2); // Secure: target NS now
    cpu.switch_security(sys); // -> NS
    assert_ne!(sys.p.read(sys, 0xE000_E100, 4) & (1 << 2), 0, "NS-targeted IRQ2 hidden from NS");
    cpu.nvic_cell(sys).borrow_mut().clear_pending(2);
}

#[test]
fn tz_bfhfnmins_routes_busfault() {
    let _g = lock_boot();
    for (bfins, want_secure, tag) in [(true, false, "BFHFNMINS=1 -> NS"), (false, true, "BFHFNMINS=0 -> Secure")] {
        let main: [u16; 2] = [0x6808, 0xE7FE]; // LDR r0,[r1]
        let (mut cpu, mut mem) = tz_boot(&main);
        // Wild target: genuinely NS-attributed but unmapped (past the
        // 1MB test flash array). NOTE: 0x30000000 would be IDAU
        // Secure-NSC (STM32U5 table) — an NS data access there is an
        // AUVIOL SecureFault, not a BusFault (S6 candidate B); the
        // BusFault-routing probe needs an NS-attributed hole.
        cpu.regs.r[1] = 0x0810_0000;
        let sys = crate::sys();
        // SAU: main flash NS, counters + wild target NS; handler flash
        // NS only in the BFHFNMINS=1 arm (regionless = Secure otherwise).
        sau_region(sys, 0, 0x0800_0100, 0x0800_017F, false);
        if bfins {
            sau_region(sys, 1, 0x0800_0200, 0x0800_02FF, false);
        }
        sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false);
        sau_region(sys, 3, 0x0810_0000, 0x0810_01FF, false);
        sys.p.write(sys, 0xE000_EDD0, 4, 1);
        let mut aircr = 0x05FA_0000u32;
        if bfins {
            aircr |= 1 << 13;
        }
        sys.p.write(sys, 0xE000_ED0C, 4, aircr);
        cpu.other.msp = 0x2000_2000;
        cpu.switch_security(sys); // NS thread
        cpu.run(sys, &mut mem, 40);
        assert_eq!(mem.read32(M0_BF_CTR), 1, "{tag}: BusFault handler did not run");
        assert_eq!(cpu.secure, want_secure, "{tag}: wrong handler state");
    }
}

// CFSR banking (S6 class-2 residue, §169): rsemu SysBank swaps only the
// banked part of CFSR (MMFSR bits 7:0 + UFSR bits 23:16 = mask
// 0xFFFF_00FF, `swap_masked`) plus the whole MMFAR on every security
// transition; BFSR (bits 15:8) and BFAR are single shared registers.
// Fault latches land in the faulting state's bank (rsemu `set_cfsr_of`
// with the pre-escalation target). RMW below mirrors the internal latch
// helpers (read | bits, write back) which ride the live view.
fn tz_cfsr_rmw_latch(sys: &crate::system::WasmSystem, bits: u32) {
    let v = sys.p.read(sys, 0xE000_ED28, 4);
    sys.p.write(sys, 0xE000_ED28, 4, v | bits);
}

#[test]
fn tz_cfsr_mmfsr_ufsr_banked_per_state() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    // Secure fault: MMFSR DACCVIOL|MMARVALID (0x82) + MMFAR.
    tz_cfsr_rmw_latch(sys, 0x82);
    sys.p.write(sys, 0xE000_ED34, 4, 0x2000_1111);
    assert_eq!(sys.p.read(sys, 0xE000_ED28, 4) & 0xFF, 0x82, "Secure MMFSR latched");
    cpu.switch_security(sys); // -> NS
    assert_eq!(sys.p.read(sys, 0xE000_ED28, 4) & 0xFFFF_00FF, 0,
        "Secure MMFSR visible from NS (banking missing)");
    assert_eq!(sys.p.read(sys, 0xE000_ED34, 4), 0, "Secure MMFAR visible from NS");
    // NS fault: UFSR.UNALIGNED (CFSR bit 24) + MMFAR.
    tz_cfsr_rmw_latch(sys, 1 << 24);
    sys.p.write(sys, 0xE000_ED34, 4, 0x2000_2222);
    assert_ne!(sys.p.read(sys, 0xE000_ED28, 4) & (1 << 24), 0, "NS UNALIGNED latched");
    cpu.switch_security(sys); // -> Secure
    let v = sys.p.read(sys, 0xE000_ED28, 4);
    assert_eq!(v & 0xFF, 0x82, "Secure MMFSR lost across NS fault");
    assert_eq!(v & (1 << 24), 0, "NS UNALIGNED visible from Secure");
    assert_eq!(sys.p.read(sys, 0xE000_ED34, 4), 0x2000_1111, "Secure MMFAR clobbered by NS fault");
    cpu.switch_security(sys); // -> NS (mixed sequence keeps both banks)
    let v = sys.p.read(sys, 0xE000_ED28, 4);
    assert_eq!((v >> 24) & 1, 1, "NS UNALIGNED lost after round-trip");
    assert_eq!(v & 0xFF, 0, "Secure MMFSR leaked into NS bank after round-trip");
    assert_eq!(sys.p.read(sys, 0xE000_ED34, 4), 0x2000_2222, "NS MMFAR lost");
}

#[test]
fn tz_cfsr_bfsr_bfar_shared_both_states() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    // Secure BusFault: BFSR PRECISERR|BFARVALID (bits 9+15) + BFAR.
    tz_cfsr_rmw_latch(sys, (1 << 9) | (1 << 15));
    sys.p.write(sys, 0xE000_ED38, 4, 0x2000_3333);
    cpu.switch_security(sys); // -> NS
    let v = sys.p.read(sys, 0xE000_ED28, 4);
    assert_eq!(v & 0xFF00, (1 << 9) | (1 << 15), "BFSR not shared into NS view");
    assert_eq!(sys.p.read(sys, 0xE000_ED38, 4), 0x2000_3333, "BFAR not shared into NS view");
    // NS BusFault adds IACCVIOL (bit 8): visible from Secure too.
    tz_cfsr_rmw_latch(sys, 1 << 8);
    cpu.switch_security(sys); // -> Secure
    let v = sys.p.read(sys, 0xE000_ED28, 4);
    assert_eq!(v & 0xFF00, (1 << 8) | (1 << 9) | (1 << 15), "NS BFSR not shared into Secure view");
    assert_eq!(sys.p.read(sys, 0xE000_ED38, 4), 0x2000_3333, "BFAR changed across states");
    // The banked fields stayed empty in both states through all this.
    assert_eq!(v & 0xFFFF_00FF, 0, "banked CFSR bits appeared from BFSR traffic");
}

#[test]
fn tz_pris_boosts_ns_priority() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    sys.p.write(sys, 0xE000_E380, 4, 1); // IRQ0 -> NS
    sys.p.write(sys, 0xE000_E400, 4, 0x40 | (0x60 << 8)); // IPR0=0x40 (NS), IPR1=0x60 (Secure)
    // PRIS off first: raw order (IRQ0 group below IRQ1).
    assert_eq!(cpu.exc_group(sys, 0), 0x20, "IRQ0 group without PRIS");
    assert_eq!(cpu.exc_group(sys, 1), 0x30, "IRQ1 group without PRIS");
    sys.p.write(sys, 0xE000_ED0C, 4, 0x05FA_0000 | (1 << 14)); // PRIS=1
    assert_eq!(cpu.exc_group(sys, 0), 0x50, "IRQ0 group with PRIS ((0x40>>1)+0x80)>>1");
    assert_eq!(cpu.exc_group(sys, 1), 0x30, "IRQ1 group moved by PRIS");
}

#[test]
fn tz_systick_banks_independent() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    sys.p.write(sys, 0xE000_E014, 4, 999); // Secure RVR
    sys.p.write(sys, 0xE000_E010, 4, 7); // Secure CSR enable
    assert_eq!(sys.p.read(sys, 0xE000_E014, 4), 999);
    assert_eq!(sys.p.nvic.borrow().systick_period, Some(999));
    cpu.switch_security(sys); // -> NS (fresh bank)
    assert_eq!(sys.p.read(sys, 0xE000_E014, 4), 0, "NS RVR leaked from Secure");
    sys.p.write(sys, 0xE000_E014, 4, 49);
    sys.p.write(sys, 0xE000_E010, 4, 7);
    assert_eq!(sys.p.nvic.borrow().systick_period, Some(49), "NS period not armed");
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.read(sys, 0xE000_E014, 4), 999, "Secure RVR clobbered");
    assert_eq!(sys.p.nvic.borrow().systick_period, Some(999), "Secure period clobbered");
}

// ---------------------------------------------------------------------
// S5c residual closure: NS SCS alias routing, banked pendings/
// priorities, CPACR/FPCCR banking, VLSTM, and the S6-candidate
// attribution fixes (classes 3+4). rsemu-cpu-arm semantics (MIT).
// ---------------------------------------------------------------------

#[test]
fn tz_ns_alias_routes_and_vtor_banks() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    // Secure VTOR via the architected address; NS VTOR via the alias
    // 0xE002ED08 (Secure code reaching the NS view, rsemu read_ns_alias).
    sys.p.write(sys, 0xE000_ED08, 4, 0x0800_1000);
    sys.p.write(sys, 0xE002_ED08, 4, 0x2000_4000);
    assert_eq!(sys.p.read(sys, 0xE002_ED08, 4), 0x2000_4000, "alias did not reach the NS VTOR bank");
    assert_eq!(sys.p.read(sys, 0xE000_ED08, 4), 0x0800_1000, "alias write clobbered the Secure VTOR");
    cpu.switch_security(sys); // -> NS
    assert_eq!(sys.p.read(sys, 0xE000_ED08, 4), 0x2000_4000, "NS VTOR bank not live in NS state (field swap)");
    // From NS state the alias itself is RAZ/WI (rsemu write_ppb_tz).
    assert_eq!(sys.p.read(sys, 0xE002_ED08, 4), 0, "NS-state alias read not RAZ");
    sys.p.write(sys, 0xE002_ED08, 4, 0x0800_2000);
    assert_eq!(sys.p.read(sys, 0xE000_ED08, 4), 0x2000_4000, "NS-state alias write not WI");
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.read(sys, 0xE000_ED08, 4), 0x0800_1000, "Secure VTOR lost across the round-trip");
}

#[test]
fn tz_ns_pendsv_takes_ns_instance() {
    let _g = lock_boot();
    const S_CTR: u32 = 0x2000_1020;
    const NS_CTR: u32 = 0x2000_1024;
    // Secure spin at 0x180; Secure PendSV vector -> bump-spin at 0x2E0;
    // NS VTOR table at flash+0x400, its PendSV vector -> bump-spin 0x360.
    let mut img = m0_img(&[0xE7FE], 0x0800_0181);
    img.resize(0x440, 0);
    img[0x180..0x182].copy_from_slice(&0xE7FEu16.to_le_bytes());
    img[14 * 4..14 * 4 + 4].copy_from_slice(&0x0800_02E1u32.to_le_bytes());
    img[0x2E0..0x2F0].copy_from_slice(&m0_bump_handler(S_CTR, false));
    img[0x400..0x440].copy_from_slice(&[0u8; 64]);
    img[0x400 + 14 * 4..0x400 + 14 * 4 + 4].copy_from_slice(&0x0800_0361u32.to_le_bytes());
    img[0x360..0x370].copy_from_slice(&m0_bump_handler(NS_CTR, false));
    img[7 * 4..7 * 4 + 4].copy_from_slice(&0x0800_0321u32.to_le_bytes()); // SecureFault probe handler
    img[0x320..0x330].copy_from_slice(&m0_bump_handler(0x2000_1028, false));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0360, 0x0800_037F, false); // NS handler fetchable
    sau_region(sys, 1, 0x2000_1000, 0x2000_1FFF, false); // handler counters (NS-readable)
    sys.p.write(sys, 0xE000_EDD0, 4, 1); // SAU ENABLE
    cpu.other.msp = 0x2000_3800;
    cpu.switch_security(sys); // -> NS
    sys.p.write(sys, 0xE000_ED08, 4, 0x0800_0400); // VTOR_NS
    sys.p.write(sys, 0xE000_ED04, 4, 1 << 28); // ICSR.PENDSVSET (NS instance)
    assert!(sys.p.nvic.borrow().irq_pending_inst(-2, true), "NS PendSV not pended in the NS instance");
    assert!(!sys.p.nvic.borrow().irq_pending_inst(-2, false), "NS pend leaked into the Secure instance");
    cpu.switch_security(sys); // -> Secure thread spins at 0x180
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(NS_CTR), 1, "NS PendSV handler did not run");
    assert_eq!(mem.read32(S_CTR), 0, "Secure PendSV handler ran instead of the NS instance");
    assert!(!cpu.secure, "NS PendSV taken in the wrong security state");
    assert_eq!(cpu.ipsr, 14, "not in the PendSV handler");
}

#[test]
fn tz_ns_priority_independent_selection() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    // Secure SHPR3 SysTick byte = 0x40; NS SHPR3_NS SysTick byte = 0x00.
    sys.p.write(sys, 0xE000_ED20, 4, 0x40 << 24);
    cpu.switch_security(sys); // -> NS
    sys.p.write(sys, 0xE000_ED20, 4, 0x00 << 24);
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.sys_priority_byte(sys, 15, false), 0x40, "Secure SysTick priority byte wrong");
    assert_eq!(sys.p.sys_priority_byte(sys, 15, true), 0x00, "NS SysTick priority byte wrong");
    // Pend both instances; the NS instance (priority 0) must win.
    sys.p.nvic.borrow_mut().set_intr_pending(-1);
    sys.p.nvic.borrow_mut().pend_inst(-1, true, true);
    assert_eq!(cpu.select_pending_inst(sys), Some((-1, true)), "NS SysTick instance did not win selection");
    sys.p.nvic.borrow_mut().take_pending_inst(-1, true);
    assert!(!sys.p.nvic.borrow().irq_pending_inst(-1, true), "NS instance not cleared by its take");
    assert!(sys.p.nvic.borrow().irq_pending_inst(-1, false), "Secure instance cleared by the NS take");
    assert_eq!(cpu.select_pending_inst(sys), Some((-1, false)), "Secure SysTick instance not next");
    sys.p.nvic.borrow_mut().clear_pending(-1);
}

#[test]
fn tz_shcsr_per_instance_views() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    cpu.switch_security(sys); // -> NS
    // SHCSR.MEMPEND (bit13) set from NS state must pend the NS instance.
    let shcsr = sys.p.read(sys, 0xE000_ED24, 4);
    sys.p.write(sys, 0xE000_ED24, 4, shcsr | (1 << 13));
    assert_eq!(sys.p.read(sys, 0xE000_ED24, 4) & (1 << 13), 1 << 13, "NS view lost its MEMPEND");
    assert!(sys.p.nvic.borrow().irq_pending_inst(-12, true), "NS MemManage not pended");
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.read(sys, 0xE000_ED24, 4) & (1 << 13), 0, "Secure view shows the NS instance's pend");
    assert!(!sys.p.nvic.borrow().irq_pending_inst(-12, false), "Secure MemManage pended by the NS write");
    cpu.switch_security(sys); // -> NS
    assert_eq!(sys.p.read(sys, 0xE000_ED24, 4) & (1 << 13), 1 << 13, "NS pend lost across the round-trip");
    sys.p.nvic.borrow_mut().pend_inst(-12, true, false);
}

#[test]
fn tz_cpacr_and_fpccr_banking() {
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let (mut cpu, _mem) = tz_boot(&main);
    let sys = crate::sys();
    // CPACR: Secure bank CP10 only; NSACR reset 0 -> NS view RAZ/WI.
    sys.p.write(sys, 0xE000_ED88, 4, 0x0030_0000);
    assert_eq!(sys.p.read(sys, 0xE000_ED88, 4), 0x0030_0000);
    sys.p.set_fpu_fpexc_en(false);
    cpu.switch_security(sys); // -> NS
    assert_eq!(sys.p.read(sys, 0xE000_ED88, 4), 0, "NS CPACR view not gated by NSACR=0");
    sys.p.write(sys, 0xE000_ED8C, 4, 0x0C00); // NSACR write from NS: WI
    assert!(sys.p.fpu_fpexc_en(), "FPEXC.EN shadow leaked across the bank swap");
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.read(sys, 0xE000_ED8C, 4), 0, "NS write reached NSACR");
    assert!(!sys.p.fpu_fpexc_en(), "Secure FPEXC.EN shadow lost");
    sys.p.write(sys, 0xE000_ED8C, 4, 0x0C00); // Secure opens CP10/11 to NS
    cpu.switch_security(sys); // -> NS
    sys.p.write(sys, 0xE000_ED88, 4, 0x00F0_0000);
    assert_eq!(sys.p.read(sys, 0xE000_ED88, 4), 0x00F0_0000, "NS CPACR write under NSACR grant failed");
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.read(sys, 0xE000_ED88, 4), 0x0030_0000, "NS CPACR write clobbered the Secure bank");
    // FPCCR/FPCAR banking + TS view rules.
    sys.p.write(sys, 0xE000_EF34, 4, 0xC400_0000); // ASPEN|LSPEN|TS
    sys.p.write(sys, 0xE000_EF38, 4, 0x2000_3000);
    cpu.switch_security(sys); // -> NS
    let fpccr_ns = sys.p.read(sys, 0xE000_EF34, 4);
    assert_ne!(fpccr_ns & (1 << 31), 0, "NS FPCCR lost ASPEN");
    assert_eq!(fpccr_ns & (1 << 26), 0, "TS visible from Non-secure state");
    assert_eq!(sys.p.read(sys, 0xE000_EF38, 4), 0, "FPCAR leaked across the bank swap");
    sys.p.write(sys, 0xE000_EF34, 4, 0xC400_0000); // NS attempts TS: WI
    assert_eq!(sys.p.read(sys, 0xE000_EF34, 4) & (1 << 26), 0, "NS write set TS");
    sys.p.write(sys, 0xE000_EF38, 4, 0x2000_4000);
    assert_eq!(sys.p.read(sys, 0xE000_EF38, 4), 0x2000_4000);
    cpu.switch_security(sys); // -> Secure
    assert_ne!(sys.p.read(sys, 0xE000_EF34, 4) & (1 << 26), 0, "Secure TS lost");
    assert_eq!(sys.p.read(sys, 0xE000_EF38, 4), 0x2000_3000, "Secure FPCAR clobbered by the NS bank");
}

#[test]
fn tz_vlstm_lazy_frame_roundtrip() {
    let _g = lock_boot();
    // PendSV handler: vmov.f32 s0,#1.0 (EEB7 0A00); bx lr.
    let mut img = m0_img(&[0xE7FE], 0x0800_0101);
    img[14 * 4..14 * 4 + 4].copy_from_slice(&0x0800_0301u32.to_le_bytes());
    img[0x300..0x302].copy_from_slice(&0xEEB7u16.to_le_bytes());
    img[0x302..0x304].copy_from_slice(&0x0A00u16.to_le_bytes());
    img[0x304..0x306].copy_from_slice(&0x4770u16.to_le_bytes());
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sys.p.write(sys, 0xE000_ED88, 4, 0x00F0_0000); // CPACR full (Secure)
    sys.p.write(sys, 0xE000_EF34, 4, 0xC400_0000); // FPCCR ASPEN|LSPEN|TS
    for i in 0..32 {
        cpu.regs.s[i] = 0x1000 + i as u32;
    }
    cpu.regs.fpscr = 0xABCD_1234;
    cpu.regs.control |= 4; // FPCA: thread context uses the FPU
    sys.p.write(sys, 0xE000_ED04, 4, 1 << 28); // PENDSVSET
    for _ in 0..6 {
        cpu.run(sys, &mut mem, 1);
        if cpu.ipsr == 14 {
            break;
        }
    }
    assert_eq!(cpu.ipsr, 14, "PendSV not taken");
    assert!(cpu.secure, "PendSV taken out of Secure state");
    let frame = 0x2000_2000 - 168;
    assert_eq!(cpu.regs.r[13], frame, "VLSTM frame is not 168 bytes");
    assert_eq!(mem.read32(frame + 96), 0xABCD_1234, "FPSCR not at frame+96 in the VLSTM layout");
    // First handler FPU instruction: lazy push stacks S0-S31, clears live.
    cpu.run(sys, &mut mem, 1);
    assert_eq!(cpu.regs.s[0], 0x3F80_0000, "vmov did not execute after the lazy push");
    assert_eq!(cpu.regs.s[1], 0, "live FP file not cleared after the VLSTM push");
    assert_eq!(cpu.regs.s[20], 0, "live S16-S31 not cleared after the VLSTM push");
    assert_eq!(mem.read32(frame + 32), 0x1000, "S0 not stacked by the lazy push");
    assert_eq!(mem.read32(frame + 104), 0x1010, "S16 not stacked at frame+104");
    // Return restores the full file.
    cpu.run(sys, &mut mem, 10);
    assert_eq!(cpu.ipsr, 0, "PendSV did not return");
    assert_eq!(cpu.regs.s[0], 0x1000, "S0 not restored");
    assert_eq!(cpu.regs.s[16], 0x1010, "S16 not restored from the VLSTM frame");
    assert_eq!(cpu.regs.s[31], 0x101F, "S31 not restored from the VLSTM frame");
    assert_eq!(cpu.regs.fpscr, 0xABCD_1234, "FPSCR not restored");
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "SP not restored past the VLSTM frame");
}

#[test]
fn tz_ns_mpu_register_writes_reach_ns_bank() {
    // S6 candidate A: NS guest STRs to the banked MPU registers
    // (ED94 MPU_CTRL) must complete against the NS bank — arch-exempt
    // SCS addresses never AUVIOL (rsemu sec_data/PPB decode order).
    let _g = lock_boot();
    // str r0,[r1]; b.n .  (r1 = 0xE000ED94, r0 = 5 seeded host-side)
    let main: [u16; 2] = [0x6008, 0xE7FE];
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0100, 0x0800_017F, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 1); // SAU ENABLE
    cpu.other.msp = 0x2000_3800;
    cpu.switch_security(sys); // -> NS
    cpu.regs.r[1] = 0xE000_ED94;
    cpu.regs.r[0] = 5;
    cpu.run(sys, &mut mem, 20);
    assert_eq!(mem.read32(M0_SF_CTR), 0, "NS MPU-register store took a SecureFault");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0, "SFSR latched on a banked-register store");
    assert_eq!(sys.p.read(sys, 0xE000_ED94, 4) & 0x7, 5, "NS bank MPU_CTRL did not take the store");
    cpu.switch_security(sys); // -> Secure
    assert_eq!(sys.p.read(sys, 0xE000_ED94, 4) & 0x7, 0, "NS MPU_CTRL store leaked into the Secure bank");
}

#[test]
fn tz_ns_unmapped_access_is_auviol_not_busfault() {
    // S6 candidate B: attribution precedes decode — an NS load from
    // unmapped Secure-attributed space (0x30000000, IDAU NSC) is an
    // AUVIOL SecureFault with SFAR, never a BusFault.
    let _g = lock_boot();
    let main: [u16; 2] = [0x6808, 0xE7FE]; // ldr r0,[r1]; b.n .
    let (mut cpu, mut mem) = tz_boot(&main);
    let sys = crate::sys();
    cpu.regs.r[1] = 0x3000_0000;
    sau_region(sys, 0, 0x0800_0100, 0x0800_017F, false);
    sau_region(sys, 1, 0x2000_3000, 0x2000_3FFF, false); // NS stack window
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    cpu.other.msp = 0x2000_3800;
    cpu.switch_security(sys); // -> NS
    cpu.run(sys, &mut mem, 30);
    assert_eq!(mem.read32(M0_SF_CTR), 1, "AUVIOL did not take SecureFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "unmapped NS load escalated to HardFault/BusFault instead");
    assert_eq!(sys.p.read(sys, 0xE000_EDE4, 4), 0x48, "SFSR != AUVIOL|SFARVALID");
    assert_eq!(sys.p.read(sys, 0xE000_EDE8, 4), 0x3000_0000, "SFAR wrong");
}

// ---------------------------------------------------------------------------
// S5c-4: cross-state tail-chaining (rsemu `taken(tail_chain)`, MIT).
// A handler-to-handler return reuses the frame across security states:
// the callee-saved shield is pushed below the frame when the chain
// crosses Secure->NS with none present, kept when one is already there,
// and DCRS is re-derived so the eventual PopStack finds it exactly once.
// ---------------------------------------------------------------------------

#[test]
fn tz_tail_chain_s_to_ns_pushes_shield_and_reuses_frame() {
    // Case C: Secure handler (IRQ0) over a Secure thread frame returns
    // with an NS-targeted IRQ1 pending. The chain must push the callee
    // shield (current R4-R11) below the reused frame, zero R0-R12,
    // switch to NS, and the NS handler's return must restore the
    // shielded values into the resumed Secure thread.
    let _g = lock_boot();
    use super::decode_exc_return_tz;
    let main: [u16; 1] = [0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[16 * 4..16 * 4 + 4].copy_from_slice(&0x0800_0341u32.to_le_bytes()); // IRQ0: Secure @0x340
    img[17 * 4..17 * 4 + 4].copy_from_slice(&0x0800_0381u32.to_le_bytes()); // IRQ1: NS @0x380
    img[0x340..0x350].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    img[0x380..0x390].copy_from_slice(&m0_bump_handler(M0_USG_CTR, true));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sau_region(sys, 1, 0x0800_0380, 0x0800_03FF, false); // NS handler window
    sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false); // NS counters + NS stack
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    sys.p.write(sys, 0xE000_E380, 4, 2); // ITNS1: IRQ1 -> NS
    sys.p.write(sys, 0xE000_E100, 4, 3); // ISER0: IRQ0+IRQ1
    cpu.other.msp = 0x2000_1800; // NS bank MSP
    for i in 0..4u32 {
        cpu.regs.r[i as usize] = 0xA0A0_0000 + i;
    }
    cpu.take_exception(sys, &mut mem, 0);
    assert!(cpu.secure && cpu.ipsr == 16, "Secure IRQ0 not taken");
    let lr_s = cpu.regs.r[14];
    assert_eq!(decode_exc_return_tz(lr_s), Some((false, false, false, true, true, true)));
    // The Secure handler clobbers the callee-saved file (its own values
    // are what the shield must capture at the chain instant).
    for i in 0..8u32 {
        cpu.regs.r[4 + i as usize] = 0xD000_0000 + i;
    }
    cpu.regs.r[0] = 0xDEAD_0000;
    cpu.nvic_cell(sys).borrow_mut().set_intr_pending(1);
    assert!(cpu.exception_return(sys, &mut mem, lr_s, 0x0800_0340));
    no_fault(&cpu, &mem);
    assert!(!cpu.secure, "chain did not switch to Non-secure");
    assert_eq!(cpu.ipsr, 17, "did not tail-chain into IRQ1");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0380, "not at the NS handler");
    assert_eq!(cpu.exc_stack.len(), 1, "frame not reused (one live entry expected)");
    assert!(!cpu.exc_stack[0].to_secure, "chained entry targets the wrong state");
    let lr_n = cpu.regs.r[14];
    assert_eq!(lr_n, 0xFFFF_FFF8, "chained LR != rsemu S|DCRS|Thread value");
    assert_eq!(decode_exc_return_tz(lr_n), Some((false, false, false, true, false, true)));
    // Shield below the reused frame (frame at 0x20001FE0 from SP 0x20002000).
    let shield = 0x2000_1FB8u32;
    assert_eq!(mem.read32(shield), 0xFEFA_125B, "integrity signature not pushed at chain");
    assert_eq!(mem.read32(shield + 8), 0xD000_0000, "R4 not shielded at chain");
    assert_eq!(mem.read32(shield + 8 + 28), 0xD000_0007, "R11 not shielded at chain");
    assert_eq!(cpu.other.msp, shield, "Secure MSP bank does not point at the shield");
    assert_eq!(cpu.regs.msp, 0x2000_1800, "live MSP is not the NS bank");
    assert_eq!(cpu.regs.r[13], 0x2000_1800, "handler SP is not the NS MSP");
    assert_eq!(cpu.regs.r[0], 0, "Secure R0 leaked into the NS handler");
    assert_eq!(cpu.regs.r[4], 0, "shielded R4 leaked into the NS handler");
    assert_eq!(mem.read32(0x2000_1FE0 + 24) & !1, 0x0800_0100, "reused frame PC word damaged");
    cpu.run(sys, &mut mem, 60);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_SVC_CTR), 0, "direct-driven Secure handler body must not have executed");
    assert_eq!(mem.read32(M0_USG_CTR), 1, "chained NS handler did not run");
    assert!(cpu.secure && cpu.ipsr == 0, "did not resume the Secure thread");
    assert_eq!(cpu.regs.r[0], 0xA0A0_0000, "frame R0 not restored");
    for i in 0..8u32 {
        assert_eq!(cpu.regs.r[4 + i as usize], 0xD000_0000 + i, "R{} not restored from the chain shield", 4 + i);
    }
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "Secure thread SP not restored");
}

#[test]
fn tz_tail_chain_ns_to_s_rederives_dcrs_and_keeps_shield() {
    // Case D: NS handler (IRQ0) over a Secure thread frame (shield
    // already pushed at its take) returns with a Secure-targeted IRQ1
    // pending. The chain must switch to Secure, clear DCRS in the new
    // handler's LR, push NO second shield, and the Secure handler's
    // return must restore the original shielded R4-R11.
    let _g = lock_boot();
    use super::decode_exc_return_tz;
    let main: [u16; 1] = [0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[16 * 4..16 * 4 + 4].copy_from_slice(&0x0800_0341u32.to_le_bytes()); // IRQ0: NS @0x340
    img[17 * 4..17 * 4 + 4].copy_from_slice(&0x0800_0381u32.to_le_bytes()); // IRQ1: Secure @0x380
    img[0x340..0x350].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    img[0x380..0x390].copy_from_slice(&m0_bump_handler(M0_BF_CTR, true));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sau_region(sys, 1, 0x0800_0200, 0x0800_037F, false); // NS IRQ0 handler window
    sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    sys.p.write(sys, 0xE000_E380, 4, 1); // ITNS0: IRQ0 -> NS
    sys.p.write(sys, 0xE000_E100, 4, 3);
    cpu.other.msp = 0x2000_1800;
    for i in 0..8u32 {
        cpu.regs.r[4 + i as usize] = 0xC000_0000 + i;
    }
    cpu.take_exception(sys, &mut mem, 0);
    assert!(!cpu.secure && cpu.ipsr == 16, "NS IRQ0 not taken");
    let lr_n = cpu.regs.r[14];
    assert_eq!(decode_exc_return_tz(lr_n), Some((false, false, false, true, false, true)));
    let shield = cpu.other.msp;
    assert_eq!(shield, 0x2000_1FB8, "take did not push the shield below the frame");
    assert_eq!(mem.read32(shield), 0xFEFA_125B, "take shield signature missing");
    // The NS handler owns R4-R11 now; the shield must not be rewritten.
    for i in 0..8u32 {
        cpu.regs.r[4 + i as usize] = 0xE000_0000 + i;
    }
    cpu.nvic_cell(sys).borrow_mut().set_intr_pending(1);
    assert!(cpu.exception_return(sys, &mut mem, lr_n, 0x0800_0340));
    no_fault(&cpu, &mem);
    assert!(cpu.secure, "chain did not switch back to Secure");
    assert_eq!(cpu.ipsr, 17, "did not tail-chain into IRQ1");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0380, "not at the Secure handler");
    assert_eq!(cpu.exc_stack.len(), 1, "frame not reused");
    assert!(cpu.exc_stack[0].to_secure, "chained entry targets the wrong state");
    let lr_s = cpu.regs.r[14];
    assert_eq!(
        decode_exc_return_tz(lr_s),
        Some((false, false, false, true, true, false)),
        "DCRS not re-derived for the Secure chain target"
    );
    assert_eq!(mem.read32(shield), 0xFEFA_125B, "shield signature damaged by the chain");
    assert_eq!(mem.read32(shield + 8), 0xC000_0000, "shield rewritten by the chain");
    assert_eq!(cpu.regs.msp, shield, "live Secure MSP does not point at the shield");
    assert_eq!(cpu.regs.r[13], shield, "Secure handler SP is not its MSP bank");
    assert_eq!(cpu.other.msp, 0x2000_1800, "NS MSP bank not preserved");
    assert_eq!(cpu.regs.r[4], 0xE000_0000, "NS handler R4 wrongly zeroed/restored at chain entry");
    cpu.run(sys, &mut mem, 60);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_SVC_CTR), 0, "direct-driven NS handler body must not have executed");
    assert_eq!(mem.read32(M0_BF_CTR), 1, "chained Secure handler did not run");
    assert!(cpu.secure && cpu.ipsr == 0, "did not resume the Secure thread");
    for i in 0..8u32 {
        assert_eq!(cpu.regs.r[4 + i as usize], 0xC000_0000 + i, "R{} not restored from the original shield", 4 + i);
    }
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "Secure thread SP not restored");
}

#[test]
fn tz_tail_chain_ns_frame_to_ns_handler_from_secure() {
    // Case B: Secure handler (IRQ0) over a Non-secure thread frame
    // returns with an NS-targeted IRQ1 pending. The chain reuses the
    // NS frame with no shield anywhere: DCRS passes through, R4-R11
    // (never shielded, never zeroed) reach the NS handler intact.
    let _g = lock_boot();
    use super::decode_exc_return_tz;
    let main: [u16; 1] = [0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[16 * 4..16 * 4 + 4].copy_from_slice(&0x0800_0341u32.to_le_bytes()); // IRQ0: Secure @0x340
    img[17 * 4..17 * 4 + 4].copy_from_slice(&0x0800_0381u32.to_le_bytes()); // IRQ1: NS @0x380
    img[0x340..0x350].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    img[0x380..0x390].copy_from_slice(&m0_bump_handler(M0_USG_CTR, true));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sau_region(sys, 0, 0x0800_0100, 0x0800_017F, false); // NS thread window
    sau_region(sys, 1, 0x0800_0380, 0x0800_03FF, false); // NS IRQ1 handler
    sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false); // NS counters + stack
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    sys.p.write(sys, 0xE000_E380, 4, 2); // ITNS1: IRQ1 -> NS
    sys.p.write(sys, 0xE000_E100, 4, 3);
    cpu.other.msp = 0x2000_1800;
    cpu.switch_security(sys);
    assert!(!cpu.secure, "setup did not enter Non-secure state");
    cpu.regs.r[0] = 0xB0B0_0000;
    for i in 0..8u32 {
        cpu.regs.r[4 + i as usize] = 0xF000_0000 + i;
    }
    cpu.take_exception(sys, &mut mem, 0);
    assert!(cpu.secure && cpu.ipsr == 16, "Secure IRQ0 not taken from NS thread");
    let lr_s = cpu.regs.r[14];
    assert_eq!(decode_exc_return_tz(lr_s), Some((false, false, false, false, true, true)));
    let frame = cpu.other.msp;
    assert_eq!(frame, 0x2000_17E0, "frame not on the NS MSP");
    cpu.regs.r[0] = 0xDEAD_0000; // Secure handler clobber (frame restores it)
    cpu.nvic_cell(sys).borrow_mut().set_intr_pending(1);
    assert!(cpu.exception_return(sys, &mut mem, lr_s, 0x0800_0340));
    no_fault(&cpu, &mem);
    assert!(!cpu.secure, "chain did not switch back to Non-secure");
    assert_eq!(cpu.ipsr, 17, "did not tail-chain into IRQ1");
    assert_eq!(cpu.regs.r[15] & !1, 0x0800_0380, "not at the NS handler");
    assert_eq!(cpu.exc_stack.len(), 1, "frame not reused");
    assert!(!cpu.exc_stack[0].to_secure, "chained entry targets the wrong state");
    let lr_n = cpu.regs.r[14];
    assert_eq!(lr_n, 0xFFFF_FFB8, "chained LR != rsemu NS Thread value");
    assert_eq!(decode_exc_return_tz(lr_n), Some((false, false, false, false, false, true)));
    assert_ne!(mem.read32(frame.wrapping_sub(0x28)), 0xFEFA_125Bu32, "phantom shield pushed for an NS frame");
    assert_eq!(cpu.other.msp, 0x2000_2000, "Secure MSP bank not preserved");
    assert_eq!(cpu.regs.msp, frame, "live MSP is not the reused NS frame base");
    assert_eq!(cpu.regs.r[13], frame, "NS handler SP is not at the frame base");
    assert_eq!(cpu.regs.r[4], 0xF000_0000, "NS thread R4 wrongly zeroed at chain entry");
    cpu.run(sys, &mut mem, 60);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_SVC_CTR), 0, "direct-driven Secure handler body must not have executed");
    assert_eq!(mem.read32(M0_USG_CTR), 1, "chained NS handler did not run");
    assert!(!cpu.secure && cpu.ipsr == 0, "did not resume the NS thread");
    assert_eq!(cpu.regs.r[0], 0xB0B0_0000, "frame R0 not restored");
    for i in 0..8u32 {
        assert_eq!(cpu.regs.r[4 + i as usize], 0xF000_0000 + i, "NS thread R{} clobbered across the chains", 4 + i);
    }
    assert_eq!(cpu.regs.r[13], 0x2000_1800, "NS thread SP not restored");
}

#[test]
fn tz_tail_chain_declines_on_fp_frame_size_mismatch() {
    // Decline path stays exact: an extended FP frame (104B) whose
    // return-time reservation decision no longer matches (FPCA clear)
    // must unstack normally; the pending NS handler is then delivered
    // by the run loop with a fresh shield.
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[16 * 4..16 * 4 + 4].copy_from_slice(&0x0800_0341u32.to_le_bytes());
    img[17 * 4..17 * 4 + 4].copy_from_slice(&0x0800_0381u32.to_le_bytes());
    img[0x340..0x350].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    img[0x380..0x390].copy_from_slice(&m0_bump_handler(M0_USG_CTR, true));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sau_region(sys, 1, 0x0800_0380, 0x0800_03FF, false);
    sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    sys.p.write(sys, 0xE000_E380, 4, 2);
    sys.p.write(sys, 0xE000_E100, 4, 3);
    cpu.other.msp = 0x2000_1800;
    mem.write32(0xE000EF34, 1 << 31); // FPCCR.ASPEN (eager)
    cpu.regs.control |= 4; // CONTROL.FPCA: thread uses the FPU
    for i in 0..8u32 {
        cpu.regs.r[4 + i as usize] = 0xC000_0000 + i;
    }
    cpu.take_exception(sys, &mut mem, 0);
    assert!(cpu.secure && cpu.ipsr == 16, "Secure IRQ0 not taken");
    assert_eq!(cpu.exc_stack[0].fp_size, 104, "extended frame not reserved");
    let lr_s = cpu.regs.r[14];
    cpu.regs.control &= !4; // handler cleared FPCA: reservation now 0 != 104
    cpu.nvic_cell(sys).borrow_mut().set_intr_pending(1);
    assert!(cpu.exception_return(sys, &mut mem, lr_s, 0x0800_0340));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "mismatched chain was taken instead of declined");
    assert!(cpu.secure, "decline left the wrong security state live");
    assert!(cpu.exc_stack.is_empty(), "decline left a live entry");
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "thread SP not restored by the decline");
    cpu.run(sys, &mut mem, 120);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(M0_USG_CTR), 1, "declined-to NS handler never delivered");
    assert!(cpu.secure && cpu.ipsr == 0, "did not resume the Secure thread");
    for i in 0..8u32 {
        assert_eq!(cpu.regs.r[4 + i as usize], 0xC000_0000 + i, "R{} lost across decline+fresh take", 4 + i);
    }
}

#[test]
fn tz_tail_chain_declines_when_shield_would_cross_msplim() {
    // Decline path stays exact: a Secure->NS chain whose new shield
    // would cross MSPLIM declines to unstack + fresh take (which owns
    // the STKOF entry semantics) instead of pushing a clamped shield.
    let _g = lock_boot();
    let main: [u16; 1] = [0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[16 * 4..16 * 4 + 4].copy_from_slice(&0x0800_0341u32.to_le_bytes());
    img[17 * 4..17 * 4 + 4].copy_from_slice(&0x0800_0381u32.to_le_bytes());
    img[0x340..0x350].copy_from_slice(&m0_bump_handler(M0_SVC_CTR, true));
    img[0x380..0x390].copy_from_slice(&m0_bump_handler(M0_USG_CTR, true));
    let (mut cpu, mut mem) = tz_boot_img(&img);
    let sys = crate::sys();
    sau_region(sys, 1, 0x0800_0380, 0x0800_03FF, false);
    sau_region(sys, 2, 0x2000_1000, 0x2000_1FFF, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 1);
    sys.p.write(sys, 0xE000_E380, 4, 2);
    sys.p.write(sys, 0xE000_E100, 4, 3);
    cpu.other.msp = 0x2000_1800;
    cpu.take_exception(sys, &mut mem, 0);
    assert!(cpu.secure && cpu.ipsr == 16, "Secure IRQ0 not taken");
    let lr_s = cpu.regs.r[14];
    // Frame at 0x20001FE0; the shield would land at 0x20001FB8. Put the
    // limit between them so the push crosses it.
    cpu.regs.msplim = 0x2000_1FD0;
    cpu.nvic_cell(sys).borrow_mut().set_intr_pending(1);
    assert!(cpu.exception_return(sys, &mut mem, lr_s, 0x0800_0340));
    no_fault(&cpu, &mem);
    assert_eq!(cpu.ipsr, 0, "limit-crossing chain was taken instead of declined");
    assert!(cpu.secure, "decline left the wrong security state live");
    assert!(cpu.exc_stack.is_empty(), "decline left a live entry");
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "thread SP not restored by the decline");
    assert_ne!(mem.read32(0x2000_1FB8), 0xFEFA_125Bu32, "clamped shield was pushed anyway");
}

// ---- ARMv8.1-M Helium integer core (S7b phase 1) ----
//
// Encodings clang-verified (-mcpu=cortex-m55, probes in
// .pw-scratch/helium_s7b/probes p1-p5.s). Semantics per DDI0553
// MVE chapter (element mask incl. VPST/VCTP/tail predication,
// AdvanceVPT, saturating ops). All pins fail pre-S7b (loud
// UNDEFINSTR at the first MVE insn).

fn mve_boot(main: &[u16]) -> (Cpu, FlatMemory) {
    let (cpu, mut mem) = v8_boot(main, true);
    mem.write32(0xE000ED88, 0x00F0_0000); // CPACR CP10+CP11 full access
    crate::system::set_v8m_active(true);
    (cpu, mem)
}

fn mve_q(cpu: &Cpu, q: usize) -> [u32; 4] {
    cpu.regs.q_read(q)
}

#[test]
fn mve_vdup32_and_vstrw_postindex() {
    let _g = lock_boot();
    // HE UMA control_construct shape: vdup.32 q3,r4; vstrw.32 q3,[r3],#16.
    // vdup.32 q3,r4 = EEA6 4B10; vstrw.32 q3,[r3],#16 = ECA3 7F04;
    // vstrw.32 q3,[r0],#-12 = EC20 7F03; b.n .
    let main: [u16; 7] = [0xEEA6, 0x4B10, 0xECA3, 0x7F04, 0xEC20, 0x7F03, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[4] = 0x1122_3344;
    cpu.regs.r[3] = 0x2000_8000;
    cpu.regs.r[0] = 0x2000_8010;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 3), [0x1122_3344; 4], "VDUP.32 did not broadcast");
    assert_eq!(mem.read32(0x2000_8000), 0x1122_3344);
    assert_eq!(mem.read32(0x2000_800C), 0x1122_3344);
    assert_eq!(cpu.regs.r[3], 0x2000_8010, "post-index writeback +16 missing");
    assert_eq!(cpu.regs.r[0], 0x2000_8004, "post-index writeback -12 missing");
    // HP alias proof: Q3 low/high 64 = D6/D7 = S12..S15 (ospi shape).
    assert_eq!(cpu.regs.s[12], 0x1122_3344);
    assert_eq!(cpu.regs.s[15], 0x1122_3344);
}

#[test]
fn mve_vldrw_and_widening_loads() {
    let _g = lock_boot();
    // vldrw.u32 q1,[r1,#8] = ED91 3F02; vldrb.s32 q3,[r4] = ED94 6F00;
    // vldrb.u16 q1,[r2] = FD92 2E80; b.n .
    let main: [u16; 7] = [0xED91, 0x3F02, 0xED94, 0x6F00, 0xFD92, 0x2E80, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[1] = 0x2000_8000;
    cpu.regs.r[4] = 0x2000_8100;
    cpu.regs.r[2] = 0x2000_8200;
    for i in 0..4u32 {
        mem.write32(0x2000_8008 + 4 * i, 0xA0B0_C0D0 + i);
        mem.write8(0x2000_8100 + i, [0x80u8, 0x7F, 0xFF, 0x01][i as usize]);
        mem.write8(0x2000_8200 + 2 * i, (0x10 + i) as u8);
        mem.write8(0x2000_8200 + 2 * i + 1, 0);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 3), [0xFFFF_FF80, 0x7F, 0xFFFF_FFFF, 0x01], "VLDRB.S32 sign-extension wrong");
    // q1 last written by VLDRB.U16 widening:
    assert_eq!(mve_q(&cpu, 1), [0x10, 0x11, 0x12, 0x13], "VLDRB.U16 widening wrong");
}

#[test]
fn mve_vctp_vpst_predicated_narrow_store() {
    let _g = lock_boot();
    // vctp.32 r2 = F022 E801; vpst = FE71 0F4D;
    // vstrbt.32 q3,[r1] = ED81 6F00; b.n .
    let main: [u16; 7] = [0xF022, 0xE801, 0xFE71, 0x0F4D, 0xED81, 0x6F00, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[2] = 2;
    cpu.regs.r[1] = 0x2000_8000;
    cpu.regs.q_write(3, [0x1122_3344, 0x5566_7788, 0x99AA_BBCC, 0xDDEE_FF00]);
    for i in 0..4u32 {
        mem.write32(0x2000_8000 + i * 4, 0xEEEE_EEEE);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    // Narrowing store writes 1 byte per lane at stride msize=1:
    // lane0 -> base+0 (0x44), lane1 -> base+1 (0x88); lanes 2,3
    // predicated off leave 0xEE.
    assert_eq!(mem.read32(0x2000_8000), 0xEEEE_8844, "predicated narrow store bytes wrong");
    assert_eq!(mem.read32(0x2000_8004), 0xEEEE_EEEE, "byte past the 4 lanes was stored");
    assert_eq!(cpu.regs.vpr, 0x00FF, "VCTP.32 x2 must leave P0=0x00FF (2 elems x 4 bits) with masks cleared");
}

#[test]
fn mve_arith_logic_and_shifts() {
    let _g = lock_boot();
    // vadd.i32 q3,q3,q7 = EF26 684E; vmul.i32 q3,q3,q7 = EF26 695E;
    // vand q0,q1,q2 = EF02 0154; veor q3,q4,q5 = FF08 615A;
    // vshl.s32 q3,q3,q1 = EF22 6446; b.n .
    let main: [u16; 11] = [0xEF26, 0x684E, 0xEF26, 0x695E, 0xEF02, 0x0154, 0xFF08, 0x615A, 0xEF22, 0x6446, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(3, [10, 20, 30, 40]);
    cpu.regs.q_write(7, [1, 2, 3, 4]);
    cpu.regs.q_write(1, [0xFF00FF00, 0x0F0F0F0F, 0, 0xFFFF_FFFF]);
    cpu.regs.q_write(2, [0x00FF00FF, 0x3333_3333, 5, 0x0F0F_F0F0]);
    cpu.regs.q_write(4, [0xAAAA_AAAA; 4]);
    cpu.regs.q_write(5, [0x5555_5555; 4]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 30);
    no_fault(&cpu, &mem);
    // q0 = q1 AND q2 (lane0: FF00FF00 & 00FF00FF = 0):
    assert_eq!(mve_q(&cpu, 0)[0], 0x0000_0000);
    assert_eq!(mve_q(&cpu, 0)[1], 0x0303_0303);
    assert_eq!(mve_q(&cpu, 0)[3], 0x0F0F_F0F0);
    // q3 stages: (q3+q7)*q7 lane-wise, then VEOR q3,q4,q5 REPLACES
    // q3 with 0xAAAAAAAA^0x55555555 = 0xFFFFFFFF, then VSHL.S32 by
    // q1 elements as signed amounts: [-16.7M, +252M, 0, -1] ->
    // [sign-fill -1, 0 (amt>=32), -1 (amt=0), -1>>1 = -1].
    assert_eq!(mve_q(&cpu, 3), [0xFFFF_FFFF, 0, 0xFFFF_FFFF, 0xFFFF_FFFF], "VADD/VMUL/VEOR/VSHL chain wrong");
}

#[test]
fn mve_saturating_ops_set_qc() {
    let _g = lock_boot();
    // vqadd.s16 q1,q2,q3 = EF14 2056; vqrdmulh.s32 q3,q3,q6 = FF26 6B4C; b.n .
    let main: [u16; 5] = [0xEF14, 0x2056, 0xFF26, 0x6B4C, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(2, [0x7FFF, 0x8000, 100, 0xFFFF]);
    cpu.regs.q_write(3, [0x7FFF, 0x8001, 0xFF00, 1]);
    cpu.regs.q_write(6, [0x4000_0000, 0xFFFF_FFFF, 2, 0]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    // lane0: 32767+32767 saturates 32767; lane1: -32768 + -32767 saturates -32768.
    assert_eq!(mve_q(&cpu, 1)[0] & 0xFFFF, 0x7FFF);
    assert_eq!(mve_q(&cpu, 1)[1] & 0xFFFF, 0x8000);
    assert!(cpu.regs.fpscr & (1 << 27) != 0, "FPSCR.QC not set by VQADD saturation");
}

#[test]
fn mve_vcmp_vpsel_vpnot_vmrs() {
    let _g = lock_boot();
    // vcmp.u32 eq,q1,q2 = FE23 0F04; vmrs r1,p0 = EEFD 1A10;
    // vpnot = FE31 0F4D; vmrs r3,p0 = EEFD 3A10;
    // vpsel q0,q2,q4 = FE35 0F09; b.n .
    let main: [u16; 9] = [0xFE23, 0x0F04, 0xEEFD, 0x1A10, 0xFE31, 0x0F4D, 0xEEFD, 0x3A10, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(1, [5, 6, 7, 8]);
    cpu.regs.q_write(2, [5, 9, 7, 0]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[1], 0x0F0F, "VCMP EQ P0 wrong (lanes 0,2 set -> bits 0-3,8-11)");
    assert_eq!(cpu.regs.r[3], (!0x0F0Fu32) & 0xFFFF, "VPNOT did not invert P0 under full mask");
}

#[test]
fn mve_scalar_arith_and_qdmlah() {
    let _g = lock_boot();
    // vadd.i32 q3,q3,r2 = EE27 6F42; vmla.i32 q3,q4,r5 = EE29 6E45;
    // vqdmlah.s32 q3,q4,r5 = EE28 6E65; b.n .
    let main: [u16; 7] = [0xEE27, 0x6F42, 0xEE29, 0x6E45, 0xEE28, 0x6E65, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[2] = 100;
    cpu.regs.r[5] = 3;
    cpu.regs.q_write(3, [1, 2, 3, 4]);
    cpu.regs.q_write(4, [10, 20, 30, 40]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    // stage1: q3 += 100 -> [101,102,103,104]
    // stage2: q3 = q3 + q4*3 -> [131,162,193,224]
    // stage3 (VQDMLAH): q3 = sat(q4*3*2 >> 32 scaled + q3) per element:
    //   t = 2*10*3 + (101<<32) + 0 -> >>32 = 101 + (60>>32=0) = 101... compute exactly below.
    let qd0 = [131i128, 162, 193, 224];
    let qn0 = [10i128, 20, 30, 40];
    let exp: [u32; 4] = (0..4usize)
        .map(|e| {
            let d = qd0[e];
            let n = qn0[e];
            let scaled = n * 3 * 2 + (d << 32);
            (scaled >> 32) as u32
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(mve_q(&cpu, 3), exp, "scalar VADD/VMLA/VQDMLAH chain wrong");
}

#[test]
fn mve_vmov_imm_expansions() {
    let _g = lock_boot();
    // vmov.i32 q1,#1 = EF80 2051; vmov.i16 q2,#0x12 = EF81 4852;
    // vmov.i8 q3,#0x34 = EF83 6E54; vmov.i32 q2,#0x7f = EF87 405F; b.n .
    let main: [u16; 9] = [0xEF80, 0x2051, 0xEF81, 0x4852, 0xEF83, 0x6E54, 0xEF87, 0x405F, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 1), [1; 4]);
    assert_eq!(mve_q(&cpu, 3), [0x3434_3434; 4]);
    assert_eq!(mve_q(&cpu, 2), [0x7F; 4], "last VMOV.i32 #0x7f must win");
}

#[test]
fn mve_dlstp_tail_predication() {
    let _g = lock_boot();
    // dlstp.32 lr,r2 = F022 E001; L: vstrw.32 q0,[r0],#16 = ECA0 1F04;
    // letp lr,L = F01F C005; b.n .
    let main: [u16; 7] = [0xF022, 0xE001, 0xECA0, 0x1F04, 0xF01F, 0xC005, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[2] = 6;
    cpu.regs.r[0] = 0x2000_8000;
    cpu.regs.q_write(0, [0xAABB_CCDD; 4]);
    for i in 0..8u32 {
        mem.write32(0x2000_8000 + i * 4, 0xEEEE_EEEE);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 60);
    no_fault(&cpu, &mem);
    // iter1 (LR=6>VLMAX4): all 4 lanes. iter2 (LR=2): lanes 0,1 only.
    // Writeback still strides 16 each iteration.
    assert_eq!(mem.read32(0x2000_8000), 0xAABB_CCDD);
    assert_eq!(mem.read32(0x2000_800C), 0xAABB_CCDD);
    assert_eq!(mem.read32(0x2000_8010), 0xAABB_CCDD, "tail iter lane0 missing");
    assert_eq!(mem.read32(0x2000_8014), 0xAABB_CCDD, "tail iter lane1 missing");
    assert_eq!(mem.read32(0x2000_8018), 0xEEEE_EEEE, "tail-undicated lane2 was stored");
    assert_eq!(mem.read32(0x2000_801C), 0xEEEE_EEEE, "tail-undicated lane3 was stored");
    assert_eq!(cpu.regs.r[0], 0x2000_8020, "writeback must stride full 16B/iter");
    assert_eq!(cpu.tail_dt, None, "LETP exit must clear tail datatype");
}

#[test]
fn mve_vpst_inside_dls_loop() {
    let _g = lock_boot();
    // dls lr,lr = F04E E001 (LR preset 2); L: vctp.32 r2 = F022 E801;
    // vpst = FE71 0F4D; vstrwt.32 q0,[r0],#16 = ECA0 1F04; le lr,L = F00F C007; b.n .
    let main: [u16; 11] = [0xF04E, 0xE001, 0xF022, 0xE801, 0xFE71, 0x0F4D, 0xECA0, 0x1F04, 0xF00F, 0xC007, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[14] = 2;
    cpu.regs.r[2] = 1;
    cpu.regs.r[0] = 0x2000_8000;
    cpu.regs.q_write(0, [0x1122_3344; 4]);
    for i in 0..8u32 {
        mem.write32(0x2000_8000 + i * 4, 0xEEEE_EEEE);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 60);
    no_fault(&cpu, &mem);
    // Each iter: VCTP.32 x1 -> lane0 only (bits0-3 of P0).
    assert_eq!(mem.read32(0x2000_8000), 0x1122_3344);
    assert_eq!(mem.read32(0x2000_8004), 0xEEEE_EEEE, "lane1 stored under VCTP x1");
    assert_eq!(mem.read32(0x2000_8010), 0x1122_3344, "second DLS iter lane0 missing");
    assert_eq!(mem.read32(0x2000_8014), 0xEEEE_EEEE);
    assert_eq!(cpu.regs.r[14], 0);
}

#[test]
fn mve_predicated_off_load_no_fault() {
    let _g = lock_boot();
    // vctp.32 r2 (r2=0 -> P0=0); vpst; vldrw.u32 q0,[r1] with r1 unmapped; b.n .
    // vldrw.u32 q1,[r1,#8] shape with q0: ED81 3F02? use probed ED91 3F02 (q1,[r1,#8]).
    let main: [u16; 7] = [0xF022, 0xE801, 0xFE71, 0x0F4D, 0xED91, 0x3F02, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[2] = 0;
    cpu.regs.r[1] = 0x3000_0000;
    cpu.regs.q_write(1, [9, 9, 9, 9]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 1), [0; 4], "predicated-off VLDR lanes must zero, not fault");
}

#[test]
fn mve_phase2_narrowing_shifts() {
    let _g = lock_boot();
    // vqshrunb.s16 q3,q2,#4 = EE8C 6FC4; b.n .
    // lanes: 0x7FF0>>4=2047->sat 255, -32768>>4=-2048->sat 0,
    // 16>>4=1, -256>>4=-16->sat 0; upper dst bytes preserved.
    let main: [u16; 3] = [0xEE8C, 0x6FC4, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(2, [0x8000_7FF0, 0xFF00_0010, 0, 0]);
    cpu.regs.q_write(3, [0xAAAA_AAAA; 4]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    // bottom form writes dst bytes 0..8 (words 0,1); bytes 8..16 preserved.
    assert_eq!(mve_q(&cpu, 3), [0x0001_00FF, 0, 0xAAAA_AAAA, 0xAAAA_AAAA], "VQSHRUNB.S16 #4 wrong");
    assert_ne!(cpu.regs.fpscr & (1 << 27), 0, "VQSHRUNB saturation must set QC");
    // vshrnb.s32 q3,q2,#8 = EE98 6FC5 (plain, no sat): 0x7FFF0000>>8 -> 0xFF00,
    // 0x00008000>>8 -> 0x0080; QC must stay clear.
    let main2: [u16; 3] = [0xEE98, 0x6FC5, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(2, [0x7FFF_0000, 0x0000_8000, 0, 0]);
    cpu2.regs.q_write(3, [0; 4]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 3), [0x0080_FF00, 0, 0, 0], "VSHRNB.S32 #8 wrong");
    assert_eq!(cpu2.regs.fpscr & (1 << 27), 0, "plain VSHRN must not set QC");
}

#[test]
fn mve_phase2_widening_move_and_shift() {
    let _g = lock_boot();
    // vmovlb.s8 q0,q5 = EEA8 0F4A; vshllb.u8 q3,q2,#2 = FEAA 6F44; b.n .
    let main: [u16; 5] = [0xEEA8, 0x0F4A, 0xFEAA, 0x6F44, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(5, [0x01FF_7F80, 0, 0, 0]); // bytes 80 7F FF 01 00...
    cpu.regs.q_write(2, [0x0000_00FF, 0, 0, 0]); // byte0=0xFF
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    // sign-extended s16 lanes: FF80 007F FFFF 0001 0...
    assert_eq!(mve_q(&cpu, 0), [0x007F_FF80, 0x0001_FFFF, 0, 0], "VMOVLB.S8 wrong");
    // zero-extended <<2: lane0 = 0xFF<<2 = 0x3FC
    assert_eq!(mve_q(&cpu, 3)[0] & 0xFFFF, 0x03FC, "VSHLLB.U8 #2 wrong");
}

#[test]
fn mve_phase2_vsli_vsri_insert() {
    let _g = lock_boot();
    // vsli.32 q0,q0,#8 = FFA8 0550; vsri.32 q5,q1,#16 = FFB0 A452; b.n .
    let main: [u16; 5] = [0xFFA8, 0x0550, 0xFFB0, 0xA452, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(0, [0x1122_3344; 4]);
    cpu.regs.q_write(1, [0xAABB_CCDD; 4]);
    cpu.regs.q_write(5, [0x1111_1111; 4]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    // (v<<8) | (v & 0xFF) = 0x22334444
    assert_eq!(mve_q(&cpu, 0), [0x2233_4444; 4], "VSLI.32 #8 wrong");
    // (0xAABBCCDD>>16) | (0x11111111 & 0xFFFF0000) = 0x1111AABB
    assert_eq!(mve_q(&cpu, 5), [0x1111_AABB; 4], "VSRI.32 #16 wrong");
}

#[test]
fn mve_phase2_vmull_vfma_vcvt() {
    let _g = lock_boot();
    // vmullb.s16 q3,q2,q1 = EE15 6E02; vfma.f32 q3,q2,q1 = EF04 6C52
    // (own regs below via separate boot), vcvt.f32.s32 q3,q2 = FFBB 6644,
    // vcvt.s32.f32 q0,q3 = FFBB 6744; b.n .
    let main: [u16; 7] = [0xEE15, 0x6E02, 0xFFBB, 0x6644, 0xFFBB, 0x6744, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(2, [0x0003_0002, 0, 0, 0]); // s16 lanes 2,3
    cpu.regs.q_write(1, [0x0005_0004, 0, 0, 0]); // s16 lanes 4,5
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    // VMULLB: 2*4=8, 3*5=15 into s32 lanes 0,1 (vcvt then overwrites q3!)
    // so check via q0 round-trip instead: q2 int lanes were small (2,3 as
    // s32 word0 = 0x00030002) -> vcvt.f32.s32 lane0 = 0x00030002 as float.
    // Direct VMULL check re-run below with vcvt removed.
    let _ = mve_q(&cpu, 3);
    let main2: [u16; 3] = [0xEE15, 0x6E02, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(2, [0x0003_0002, 0, 0, 0]);
    cpu2.regs.q_write(1, [0x0005_0004, 0, 0, 0]);
    cpu2.regs.q_write(3, [0; 4]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 3), [8, 15, 0, 0], "VMULLB.S16 wrong");
    // VFMA.f32: 2.0*3.0+4.0 = 10.0
    let main3: [u16; 3] = [0xEF04, 0x6C52, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    cpu3.regs.q_write(2, [0x4000_0000; 4]); // 2.0
    cpu3.regs.q_write(1, [0x4040_0000; 4]); // 3.0
    cpu3.regs.q_write(3, [0x4080_0000; 4]); // 4.0 (acc)
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 10);
    no_fault(&cpu3, &mem3);
    assert_eq!(mve_q(&cpu3, 3), [0x4120_0000; 4], "VFMA.F32 wrong");
}

#[test]
fn mve_phase2_vcvt_vector_roundtrip() {
    let _g = lock_boot();
    // vcvt.f32.s32 q3,q2 = FFBB 6644; vcvt.s32.f32 q0,q3 = FFBB 0746; b.n .
    let main: [u16; 5] = [0xFFBB, 0x6644, 0xFFBB, 0x0746, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(2, [42, 0xFFFF_FFF9, 0, 0]); // 42, -7
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 3), [0x4228_0000, 0xC0E0_0000, 0, 0], "VCVT.F32.S32 wrong");
    assert_eq!(mve_q(&cpu, 0), [42, 0xFFFF_FFF9, 0, 0], "VCVT.S32.F32 wrong");
}

#[test]
fn mve_phase2_vmov_lane_and_predicated_off() {
    let _g = lock_boot();
    // vmov.8 q3[5],r0 = EE66 0B30; b.n .
    let main: [u16; 3] = [0xEE66, 0x0B30, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[0] = 0xAB;
    cpu.regs.q_write(3, [0x1122_3344; 4]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    // byte5 = word1 byte1: 0x33 -> 0xAB
    assert_eq!(mve_q(&cpu, 3), [0x1122_3344, 0x1122_AB44, 0x1122_3344, 0x1122_3344], "VMOV.8 lane wrong");
    // Predicated-off narrowing: vctp r2=0 + vpst (phase-1 pin shape),
    // then vqshrunb must leave dst untouched and not fault.
    let main2: [u16; 7] = [0xF022, 0xE801, 0xFE71, 0x0F4D, 0xEE8C, 0x6FC4, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.r[2] = 0;
    cpu2.regs.q_write(2, [0x8000_7FF0, 0xFF00_0010, 0, 0]);
    cpu2.regs.q_write(3, [0xAAAA_AAAA; 4]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 20);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 3), [0xAAAA_AAAA; 4], "predicated-off VQSHRUNB must preserve dst");
}

#[test]
fn mve_off_v8m_loud_fault() {
    let _g = lock_boot();
    // vdup.32 q3,r4 with v8m OFF: pre-S7b fate (loud halt).
    let main: [u16; 3] = [0xEEA6, 0x4B10, 0xE7FE];
    let (mut cpu, mut mem) = v8_boot(&main, true);
    mem.write32(0xE000ED88, 0x00F0_0000);
    cpu.v8m = false;
    crate::system::set_v8m_active(false);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    assert!(cpu.fault.is_some(), "MVE insn executed with v8m off (gate missing)");
}

#[test]
fn mve_vmrs_vmsr_p0_vpr() {
    let _g = lock_boot();
    // vmsr p0,r3 = EEED 3A10; vmrs r1,p0 = EEFD 1A10;
    // vmsr vpr,r4 = EEEC 4A10; vmrs r0,vpr = EEFC 0A10; b.n .
    let main: [u16; 9] = [0xEEED, 0x3A10, 0xEEFD, 0x1A10, 0xEEEC, 0x4A10, 0xEEFC, 0x0A10, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[3] = 0xDEAD_BEEF;
    cpu.regs.r[4] = 0xFFAB_CDEF;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 20);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[1], 0xBEEF, "VMRS P0 wrong");
    assert_eq!(cpu.regs.r[0], 0x00AB_CDEF, "VMRS VPR must mask reserved bits[31:24]");
}

#[test]
fn mve_misc1_vrev_vcls_vabs_vmvn() {
    let _g = lock_boot();
    // vrev32.16 q0,q1 = FFB4 00C2; vcls.s32 q2,q3 = FFB8 4446;
    // vabs.s16 q2,q3 = FFB5 4346 (overwrites q2); vmvn q0,q1 = FFB0 05C2; b.n .
    let main: [u16; 9] = [0xFFB4, 0x00C2, 0xFFB8, 0x4446, 0xFFB5, 0x4346, 0xFFB0, 0x05C2, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(1, [0x1122_3344, 0x5566_7788, 0x99AA_BBCC, 0xDDEE_FF00]);
    // q3 for vcls test lanes; then vabs overwrites q2 from q3 again (memcntdn-free: same source).
    cpu.regs.q_write(3, [0x0000_0000, 0xFFFF_FFFF, 0x8000_0000, 0x7FFF_FFFF]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 3); // vrev, vcls, vabs -> check q2 from vabs
    no_fault(&cpu, &mem);
    // vabs.s16: per 16-bit lane |sx| wrapping: q3 words =
    // [0000|0000, FFFF|FFFF, 8000|0000, 7FFF|FFFF] -> [0, 0x00010001, 0x80000000, 0x7FFF0001].
    assert_eq!(mve_q(&cpu, 2), [0x0000_0000, 0x0001_0001, 0x8000_0000, 0x7FFF_0001], "VABS.S16 wrong");
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    // vmvn q0 = ~q1:
    assert_eq!(mve_q(&cpu, 0), [0xEEDD_CCBB, 0xAA99_8877, 0x6655_4433, 0x2211_00FF], "VMVN wrong");
}

// ---- ARMv8.1-M Helium phase 3 (2026-12-14): reductions, structure/
// gather, complex FP, narrowing moves, VIDUP/VSHLC, FP vector arith.
// Encodings clang-verified -mcpu=cortex-m55 (.pw-scratch/helium3
// p1-p4.s) and cross-checked verbatim against AE3 HP.dis bytes.
// All pins fail pre-phase-3 (loud UNDEFINSTR today).

#[test]
fn mve_phase3_vaddva_vaddv() {
    let _g = lock_boot();
    // vaddva.s8 r2,q4 = EEF1 2F28 (AE3 verbatim); r2=100 initially.
    // q4 bytes (s8): [1,-2,3,4, 5,-6,7,8, 9,-10,11,12, 13,-14,15,16]
    // sum = 1-2+3+4+5-6+7+8+9-10+11+12+13-14+15+16 = 72; Rd = 172.
    let main: [u16; 3] = [0xEEF1, 0x2F28, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(4, [0x0403_FE01, 0x0807_FA05, 0x0C0B_F609, 0x100F_F20D]);
    cpu.regs.r[2] = 100;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[2], 172, "VADDVA.S8 wrong");
    // vaddv.s32 r0,q0 = EEF9 0F00: [10,-20,30,-5] sum = 15 (no acc).
    let main2: [u16; 3] = [0xEEF9, 0x0F00, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(0, [10, 0xFFFF_FFEC, 30, 0xFFFF_FFFB]);
    cpu2.regs.r[0] = 999;
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(cpu2.regs.r[0], 15, "VADDV.S32 wrong");
    // Predicated-off VADDVA leaves Rd untouched (no active lanes).
    // Rd=r5 here (EEF1 5F28) so the vctp count in r2 can stay 0.
    let main3: [u16; 7] = [0xF022, 0xE801, 0xFE71, 0x0F4D, 0xEEF1, 0x5F28, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    cpu3.regs.q_write(4, [0xFFFF_FFFF; 4]);
    cpu3.regs.r[2] = 0;
    cpu3.regs.r[5] = 55;
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 20);
    no_fault(&cpu3, &mem3);
    assert_eq!(cpu3.regs.r[5], 55, "predicated-off VADDVA must preserve Rd");
}

#[test]
fn mve_phase3_vmlava_vmlav() {
    let _g = lock_boot();
    // vmlava.s8 r0,q0,q1 = EEF0 0F22 (AE3 verbatim): q0 bytes all 2,
    // q1 bytes [1,2,3,4,...] products sum = 2*(1+...+16)=272; +8 = 280.
    let main: [u16; 3] = [0xEEF0, 0x0F22, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(0, [0x0202_0202; 4]);
    cpu.regs.q_write(1, [0x0403_0201, 0x0807_0605, 0x0C0B_0A09, 0x100F_0E0D]);
    cpu.regs.r[0] = 8;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[0], 280, "VMLAVA.S8 wrong");
    // vmlav.s16 r8,q0,q5 = EEF0 8E0A (AE3 verbatim): s16 lanes
    // q0=[3,-4,5,-6,7,-8,9,-10], q5 all 2 -> sum = 2*(3-4+5-6+7-8+9-10) = -8.
    let main2: [u16; 3] = [0xEEF0, 0x8E0A, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(0, [0xFFFC_0003, 0xFFFA_0005, 0xFFF8_0007, 0xFFF6_0009]);
    cpu2.regs.q_write(5, [0x0002_0002; 4]);
    cpu2.regs.r[8] = 77;
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(cpu2.regs.r[8], 0xFFFF_FFF8, "VMLAV.S16 wrong");
}

#[test]
fn mve_phase3_vmaxv_vminv() {
    let _g = lock_boot();
    // vmaxv.s8 r1,q0 = EEE2 1F00: bytes [5,-9,7,0,...] max = 12.
    let main: [u16; 3] = [0xEEE2, 0x1F00, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    // s8 lanes (LE bytes): [5,-9,0,0, 0,0,0,0, 0,0,7,12, 0,0,0,0]
    cpu.regs.q_write(0, [0x0000_F705, 0x0000_0000, 0x0C07_0000, 0x0000_0000]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.r[1], 12, "VMAXV.S8 wrong");
    // vminv.s32 r0,q0 = EEEA 0F80: [10,-20,30,-5] min = -20.
    let main2: [u16; 3] = [0xEEEA, 0x0F80, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(0, [10, 0xFFFF_FFEC, 30, 0xFFFF_FFFB]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(cpu2.regs.r[0], 0xFFFF_FFEC, "VMINV.S32 wrong");
}

#[test]
fn mve_phase3_vld2_vst2() {
    let _g = lock_boot();
    // AE3 arm_rfft pair: vld20.32 {q4,q5},[r1] = FC91 9F00;
    // vld21.32 {q4,q5},[r1]! = FCB1 9F20. Memory words 100..107:
    // q4 lanes = [m0,m2,m4,m6], q5 = [m1,m3,m5,m7] (beat slices).
    let main: [u16; 5] = [0xFC91, 0x9F00, 0xFCB1, 0x9F20, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    for i in 0..8u32 {
        mem.write32(0x2000_1000 + i * 4, 100 + i);
    }
    cpu.regs.r[1] = 0x2000_1000;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 4), [100, 102, 104, 106], "VLD20/21 q4 deinterleave wrong");
    assert_eq!(mve_q(&cpu, 5), [101, 103, 105, 107], "VLD20/21 q5 deinterleave wrong");
    assert_eq!(cpu.regs.r[1], 0x2000_1020, "VLD21 writeback must advance by full transfer (32B)");
    // vst20/21 pair round-trips the same layout: vst20.32 {q1,q2},[r2]
    // = FC82 3F00; vst21.32 {q1,q2},[r2]! = FCA2 3F20.
    let main2: [u16; 5] = [0xFC82, 0x3F00, 0xFCA2, 0x3F20, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(1, [100, 102, 104, 106]);
    cpu2.regs.q_write(2, [101, 103, 105, 107]);
    cpu2.regs.r[2] = 0x2000_1000;
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    for i in 0..8u32 {
        assert_eq!(mem2.read32(0x2000_1000 + i * 4), 100 + i, "VST20/21 word {} wrong", i);
    }
    assert_eq!(cpu2.regs.r[2], 0x2000_1020, "VST21 writeback wrong");
    // VLD41.8 slice only: vld41.8 {q0,q1,q2,q3},[r0] = FC90 1E21.
    // .8 slice=4, lane1 column offset = 1*4*4*1 = 16 bytes.
    let main3: [u16; 3] = [0xFC90, 0x1E21, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    for i in 0..64u32 {
        mem3.write8(0x2000_1000 + i, i as u8);
    }
    cpu3.regs.r[0] = 0x2000_1000;
    cpu3.regs.q_write(0, [0xAAAA_AAAA; 4]);
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 10);
    no_fault(&cpu3, &mem3);
    // q0 lanes4..7 = bytes [16,20,24,28]; lanes0..3 preserved.
    assert_eq!(mve_q(&cpu3, 0), [0xAAAA_AAAA, 0x1C18_1410, 0xAAAA_AAAA, 0xAAAA_AAAA], "VLD41 slice wrong");
}

#[test]
fn mve_phase3_gather() {
    let _g = lock_boot();
    // vldrb.u8 q0,[r0,q4] = FC90 0E08 (AE3 HE shape): indices in q4
    // .8 lanes pick bytes; inactive lanes zero (none inactive here).
    let main: [u16; 3] = [0xFC90, 0x0E08, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    for i in 0..16u32 {
        mem.write8(0x2000_1000 + i, 0xA0 + i as u8);
    }
    cpu.regs.r[0] = 0x2000_1000;
    // q4 bytes: [3,1,2,0, 15,14,13,12, 0,0,0,0, 5,6,7,8]
    cpu.regs.q_write(4, [0x0002_0103, 0x0C0D_0E0F, 0, 0x0807_0605]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [0xA0A2_A1A3, 0xACAD_AEAF, 0xA0A0_A0A0, 0xA8A7_A6A5], "VLDRB gather wrong");
    // vldrw.u32 q1,[r4,q0,uxtw #2] = FC94 2F41 (AE3 verbatim): index
    // lanes are .32 words scaled <<2.
    let main2: [u16; 3] = [0xFC94, 0x2F41, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    for i in 0..8u32 {
        mem2.write32(0x2000_1000 + i * 4, 500 + i);
    }
    cpu2.regs.r[4] = 0x2000_1000;
    cpu2.regs.q_write(0, [3, 1, 0, 2]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 1), [503, 501, 500, 502], "VLDRW gather uxtw wrong");
    // vstrb.32 q3,[r5,q5] = EC85 6F0A (AE3 verbatim): store-scatter.
    let main3: [u16; 3] = [0xEC85, 0x6F0A, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    cpu3.regs.q_write(3, [0x11223344, 0x55667788, 0x99AABBCC, 0xDDEEFF00]);
    cpu3.regs.q_write(5, [0, 4, 8, 12]);
    cpu3.regs.r[5] = 0x2000_1000;
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 10);
    no_fault(&cpu3, &mem3);
    // EC85 6F0A carries uxtw=0: indices are raw byte offsets [0,4,8,12]
    // and VSTRB.32 writes ONE byte per lane (msize=1; the pre-§mvetail2
    // expectations read full words back — the old arm stored esize
    // bytes per lane, which this correction supersedes).
    assert_eq!(mem3.read32(0x2000_1000), 0x00000044, "VSTRB gather lane0 wrong");
    assert_eq!(mem3.read32(0x2000_1004), 0x00000088, "VSTRB gather lane1 wrong");
    assert_eq!(mem3.read32(0x2000_1008), 0x000000CC, "VSTRB gather lane2 wrong");
    assert_eq!(mem3.read32(0x2000_100C), 0x00000000, "VSTRB gather lane3 wrong");
}

#[test]
fn mve_phase3_complex_fp() {
    let _g = lock_boot();
    // vcadd.f32 q2,q0,q1,#270 = FD90 4842 (AE3 verbatim).
    // q0=(1,2,3,4), q1=(5,6,7,8) as (re,im) pairs; rot270 q1 ->
    // (6,-5),(8,-7); sums = (7,-3),(11,-3).
    let main: [u16; 3] = [0xFD90, 0x4842, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(0, [0x3F80_0000, 0x4000_0000, 0x4040_0000, 0x4080_0000]);
    cpu.regs.q_write(1, [0x40A0_0000, 0x40C0_0000, 0x40E0_0000, 0x4100_0000]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0x40E0_0000, 0xC040_0000, 0x4130_0000, 0xC040_0000], "VCADD #270 wrong");
    // vcmul.f32 q3,q1,q0,#0 = FE32 6E00 (AE3 verbatim): q1=(1,2,3,4),
    // q0=(3,4,5,6): pairs (1*3-2*4, 1*4+2*3)=(-5,10); (3*5-4*6,3*6+4*5)=(-9,38).
    let main2: [u16; 3] = [0xFE32, 0x6E00, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(1, [0x3F80_0000, 0x4000_0000, 0x4040_0000, 0x4080_0000]);
    cpu2.regs.q_write(0, [0x4040_0000, 0x4080_0000, 0x40A0_0000, 0x40C0_0000]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 3), [0xC0A0_0000, 0x4120_0000, 0xC110_0000, 0x4218_0000], "VCMUL #0 wrong");
    // vcmla.f32 q3,q1,q0,#270 = FDB2 6840 (AE3 verbatim):
    // q1=(1,2,3,4), q0=(3,4,5,6) rot270 -> (4,-3),(6,-5);
    // prod=(1*4-2*(-3),1*(-3)+2*4)=(10,5); (3*6-4*(-5),3*(-5)+4*6)=(38,9);
    // acc q3=(100,200,300,400) -> (110,205,338,409).
    let main3: [u16; 3] = [0xFDB2, 0x6840, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    cpu3.regs.q_write(1, [0x3F80_0000, 0x4000_0000, 0x4040_0000, 0x4080_0000]);
    cpu3.regs.q_write(0, [0x4040_0000, 0x4080_0000, 0x40A0_0000, 0x40C0_0000]);
    cpu3.regs.q_write(3, [0x42C8_0000, 0x4348_0000, 0x4396_0000, 0x43C8_0000]);
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 10);
    no_fault(&cpu3, &mem3);
    assert_eq!(mve_q(&cpu3, 3), [0x42DC_0000, 0x434D_0000, 0x43A9_0000, 0x43CC_8000], "VCMLA #270 wrong");
}

#[test]
fn mve_phase3_fparith() {
    let _g = lock_boot();
    // vadd.f32 q3,q2,q1 = EF04 6D42; vsub.f32 = EF24 6D42;
    // vmul.f32 = FF04 6D52; vfms.f32 = EF24 6C52 (acc - q2*q1). b.n .
    let main: [u16; 9] = [0xEF04, 0x6D42, 0xEF24, 0x6D42, 0xFF04, 0x6D52, 0xEF24, 0x6C52, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(2, [0x4000_0000; 4]); // 2.0
    cpu.regs.q_write(1, [0x4040_0000; 4]); // 3.0
    cpu.regs.q_write(3, [0x4120_0000; 4]); // 10.0 (vfms acc; add/sub/mul overwrite first)
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    // q3 after vmul = 6.0 (0x40C00000); vfms: 6 - 2*3 = 0.0.
    assert_eq!(mve_q(&cpu, 3), [0; 4], "VFMS.F32 wrong");
    // Re-run just add/sub/mul to pin each lane op.
    let main2: [u16; 7] = [0xEF04, 0x6D42, 0xEF24, 0x6D42, 0xFF04, 0x6D52, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(2, [0x4000_0000; 4]);
    cpu2.regs.q_write(1, [0x4040_0000; 4]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 2); // vadd, vsub -> q3 = -1.0; then vmul
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 3), [0xBF80_0000; 4], "VSUB.F32 wrong");
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 3), [0x40C0_0000; 4], "VMUL.F32 wrong");
}

#[test]
fn mve_phase3_narrowmove() {
    let _g = lock_boot();
    // AE3 pair: vmovnb.i32 q0,q3 = FE35 0E87; vmovnt.i32 q0,q2 =
    // FE35 1E85. Narrow .64->.32: dst = [q3.lo0,q3.lo1,q2.lo0,q2.lo1]
    // in .32 lanes = [10,12,20,22] for q3=[10,11,12,13], q2=[20..23].
    let main: [u16; 5] = [0xFE35, 0x0E87, 0xFE35, 0x1E85, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(3, [10, 11, 12, 13]);
    cpu.regs.q_write(2, [20, 21, 22, 23]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [10, 12, 20, 22], "VMOVNB/T.I32 wrong");
    // vmovnb.i16 q5,q0 = FE31 AE81: dst .16 lanes0..3 = trunc16 of
    // q0 .32 lanes0..3.
    let main2: [u16; 3] = [0xFE31, 0xAE81, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(0, [0x1122_3344, 0x5566_7788, 0x99AA_BBCC, 0xDDEE_FF00]);
    cpu2.regs.q_write(5, [0xAAAA_AAAA; 4]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 5), [0x7788_3344, 0xFF00_BBCC, 0xAAAA_AAAA, 0xAAAA_AAAA], "VMOVNB.I16 wrong");
    // vqmovunt.s16 q4,q4 = EE31 9E89 (AE3 verbatim, in-place top):
    // dst bytes8..15 = sat_u(src .16 lanes0..7).
    let main3: [u16; 3] = [0xEE31, 0x9E89, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    // .16 lanes: [100,-5,300,-1, 0,255,128,-128]
    cpu3.regs.q_write(4, [0xFFFB_0064, 0xFFFF_012C, 0x00FF_0000, 0xFF80_0080]);
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 10);
    no_fault(&cpu3, &mem3);
    // words0,1 preserved; bytes8..15 = [100,0,255,0, 0,255,128,0]
    assert_eq!(mve_q(&cpu3, 4), [0xFFFB_0064, 0xFFFF_012C, 0x00FF_0064, 0x0080_FF00], "VQMOVUNT.S16 wrong");
    assert_ne!(cpu3.regs.fpscr & (1 << 27), 0, "VQMOVUNT saturation must set QC");
}

#[test]
fn mve_phase3_vidup_vshlc() {
    let _g = lock_boot();
    // vidup.u32 q2,r10,#2 = EE2B 4F6F: step 2 from r10=5 -> [5,7,9,11].
    let main: [u16; 3] = [0xEE2B, 0x4F6F, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.r[10] = 5;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [5, 7, 9, 11], "VIDUP.U32 wrong");
    // vidup.u8 q3,r12,#1 = EE0D 6F6E (probe): .8 lanes 0x100+i & 0xFF.
    let main2: [u16; 3] = [0xEE0D, 0x6F6E, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.r[12] = 0x1FE;
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    // start 0xFE (truncated), step1: FE FF 00 01 ... word0:
    assert_eq!(mve_q(&cpu2, 3)[0], 0x0100_FFFE, "VIDUP.U8 wrong");
    // vshlc q0,r0,#8 = EEA8 0FC0 (AE3 verbatim): lane0 low byte gets
    // Rt&0xFF, carry exhausted for later lanes.
    let main3: [u16; 3] = [0xEEA8, 0x0FC0, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    cpu3.regs.q_write(0, [0x1122_3344, 0x5566_7788, 0x99AA_BBCC, 0xDDEE_FF00]);
    cpu3.regs.r[0] = 0xAB;
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 10);
    no_fault(&cpu3, &mem3);
    assert_eq!(mve_q(&cpu3, 0), [0x2233_44AB, 0x6677_8800, 0xAABB_CC00, 0xEEFF_0000], "VSHLC #8 wrong");
    // vshlc q0,r0,#32 = EEA0 0FC0: lane0 = Rt, rest zero.
    let main4: [u16; 3] = [0xEEA0, 0x0FC0, 0xE7FE];
    let (mut cpu4, mut mem4) = mve_boot(&main4);
    cpu4.regs.q_write(0, [0x1122_3344, 0x5566_7788, 0x99AA_BBCC, 0xDDEE_FF00]);
    cpu4.regs.r[0] = 0xDEAD_BEEF;
    let sys4 = crate::sys();
    cpu4.run(sys4, &mut mem4, 10);
    no_fault(&cpu4, &mem4);
    assert_eq!(mve_q(&cpu4, 0), [0xDEAD_BEEF, 0, 0, 0], "VSHLC #32 wrong");
}

#[test]
fn mve_phase3_immshift_maxnm_vneg_gather64() {
    let _g = lock_boot();
    // vshr.u32 q0,q1,#7 = FFB9 0052 (AE3 shape): logical right shift.
    let main: [u16; 3] = [0xFFB9, 0x0052, 0xE7FE];
    let (mut cpu, mut mem) = mve_boot(&main);
    cpu.regs.q_write(1, [0x8000_0000, 0x0000_00FF, 0xFFFF_FFFF, 0x1234_5678]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 10);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [0x0100_0000, 1, 0x01FF_FFFF, 0x0024_68AC], "VSHRI.U32 wrong");
    // vshr.s32 q0,q1,#7 = EFB9 0052: arithmetic right shift.
    let main2: [u16; 3] = [0xEFB9, 0x0052, 0xE7FE];
    let (mut cpu2, mut mem2) = mve_boot(&main2);
    cpu2.regs.q_write(1, [0x8000_0000, 0xFFFF_FFFF, 0x0000_0100, 0x7FFF_FFFF]);
    let sys2 = crate::sys();
    cpu2.run(sys2, &mut mem2, 10);
    no_fault(&cpu2, &mem2);
    assert_eq!(mve_q(&cpu2, 0), [0xFF00_0000, 0xFFFF_FFFF, 2, 0x00FF_FFFF], "VSHRI.S32 wrong");
    // vrshr.u32 q0,q1,#7 = FFB9 0252: rounding: 0xFF -> 2, 0x80 -> 1.
    let main3: [u16; 3] = [0xFFB9, 0x0252, 0xE7FE];
    let (mut cpu3, mut mem3) = mve_boot(&main3);
    cpu3.regs.q_write(1, [0x0000_00FF, 0x0000_0080, 0x0000_003F, 0]);
    let sys3 = crate::sys();
    cpu3.run(sys3, &mut mem3, 10);
    no_fault(&cpu3, &mem3);
    assert_eq!(mve_q(&cpu3, 0), [2, 1, 0, 0], "VRSHRI.U32 wrong");
    // vshl.i32 q3,q3,#5 = EFA5 6556 (AE3 verbatim).
    let main4: [u16; 3] = [0xEFA5, 0x6556, 0xE7FE];
    let (mut cpu4, mut mem4) = mve_boot(&main4);
    cpu4.regs.q_write(3, [0x0000_0011, 0xF000_0000, 0x0000_00FF, 0x1234_5678]);
    let sys4 = crate::sys();
    cpu4.run(sys4, &mut mem4, 10);
    no_fault(&cpu4, &mem4);
    assert_eq!(mve_q(&cpu4, 3), [0x220, 0x0000_0000, 0x1FE0, 0x468A_CF00], "VSHLI.I32 wrong");
    // vmaxnm.f32 q0,q1,q2 = FF02 0F54: NaN yields other operand;
    // max(-0,+0) = +0.
    let main5: [u16; 3] = [0xFF02, 0x0F54, 0xE7FE];
    let (mut cpu5, mut mem5) = mve_boot(&main5);
    cpu5.regs.q_write(1, [0x3F80_0000, 0x7FC0_0000, 0x8000_0000, 0x40A0_0000]);
    cpu5.regs.q_write(2, [0x4000_0000, 0x4040_0000, 0x0000_0000, 0xBF80_0000]);
    let sys5 = crate::sys();
    cpu5.run(sys5, &mut mem5, 10);
    no_fault(&cpu5, &mem5);
    assert_eq!(mve_q(&cpu5, 0), [0x4000_0000, 0x4040_0000, 0x0000_0000, 0x40A0_0000], "VMAXNM.F32 wrong");
    // vneg.f32 q7,q1 = FFB9 E7C2 (AE3 verbatim): pure sign flip.
    let main6: [u16; 3] = [0xFFB9, 0xE7C2, 0xE7FE];
    let (mut cpu6, mut mem6) = mve_boot(&main6);
    cpu6.regs.q_write(1, [0x3F80_0000, 0xC000_0000, 0x7F80_0000, 0]);
    let sys6 = crate::sys();
    cpu6.run(sys6, &mut mem6, 10);
    no_fault(&cpu6, &mem6);
    assert_eq!(mve_q(&cpu6, 7), [0xBF80_0000, 0x4000_0000, 0xFF80_0000, 0x8000_0000], "VNEG.F32 wrong");
    // vldrd.u64 q4,[r4,q0] = FC94 8FD0 (AE3 verbatim): .64 gather.
    let main7: [u16; 3] = [0xFC94, 0x8FD0, 0xE7FE];
    let (mut cpu7, mut mem7) = mve_boot(&main7);
    for i in 0..8u32 {
        mem7.write32(0x2000_1000 + i * 4, 900 + i);
    }
    cpu7.regs.r[4] = 0x2000_1000;
    cpu7.regs.q_write(0, [8, 0, 16, 0]); // .64 indices [8,16]
    let sys7 = crate::sys();
    cpu7.run(sys7, &mut mem7, 10);
    no_fault(&cpu7, &mem7);
    assert_eq!(mve_q(&cpu7, 4), [902, 903, 904, 905], "VLDRD.U64 gather wrong");
}

#[test]
fn mve_tail_vrint_vector_modes() {
    let _g = lock_boot();
    // GAS grid (.pw-scratch/mvetail/gas/vr.s, cortex-m55): vrinta.f32
    // q0,q1 = FFBA 0542, vrintn = FFBA 0442, vrintp = FFBA 07C2,
    // vrintm = FFBA 06C2, vrintx = FFBA 04C2, vrintz = FFBA 05C2;
    // AE3 verbatim vrintm.f32 q1,q3 = FFBA 26C6 (8013b594, faulted
    // UNDEFINSTR pre-fix — Misc1 gate claimed the FF-prefix space and
    // hard-returned None). Lane law mirrors scalar VRINTA/N/P/M +
    // plain Z/X (fpu_scalar_vrint_*): A ties-away, N ties-even,
    // P ceil, M floor, Z trunc — none signal IXC; X follows FPSCR
    // RMode and signals IXC on inexact. SNaN quiets + IOC.
    let f = |x: f32| x.to_bits();
    let src = [f(2.5), f(-2.5), f(2.4), f(-2.9)];
    let cases: [(u16, u16, [u32; 4], bool); 6] = [
        (0xFFBA, 0x0542, [f(3.0), f(-3.0), f(2.0), f(-3.0)], false), // A
        (0xFFBA, 0x0442, [f(2.0), f(-2.0), f(2.0), f(-3.0)], false), // N
        (0xFFBA, 0x07C2, [f(3.0), f(-2.0), f(3.0), f(-2.0)], false), // P
        (0xFFBA, 0x06C2, [f(2.0), f(-3.0), f(2.0), f(-3.0)], false), // M
        (0xFFBA, 0x05C2, [f(2.0), f(-2.0), f(2.0), f(-2.0)], false), // Z
        (0xFFBA, 0x04C2, [f(2.0), f(-2.0), f(2.0), f(-3.0)], true),  // X (RNE)
    ];
    for (name, (h1, h2, want, want_ixc)) in [
        ("A", cases[0]), ("N", cases[1]), ("P", cases[2]),
        ("M", cases[3]), ("Z", cases[4]), ("X", cases[5]),
    ] {
        let _ = name;
        let (mut cpu, mut mem) = mve_boot(&[h1, h2, 0xE7FE]);
        cpu.regs.q_write(1, src);
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 6);
        no_fault(&cpu, &mem);
        assert_eq!(mve_q(&cpu, 0), want, "VRINT{name} lanes wrong");
        assert_eq!(cpu.regs.fpscr & 0x10 != 0, want_ixc, "VRINT{name} IXC wrong");
    }
    // AE3 verbatim shape: vrintm.f32 q1,q3 = FFBA 26C6.
    let (mut cpu, mut mem) = mve_boot(&[0xFFBA, 0x26C6, 0xE7FE]);
    cpu.regs.q_write(3, src);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 1), [f(2.0), f(-3.0), f(2.0), f(-3.0)], "VRINTM AE3 shape wrong");
    // VRINTX exact lanes: no IXC.
    let (mut cpu, mut mem) = mve_boot(&[0xFFBA, 0x04C2, 0xE7FE]);
    cpu.regs.q_write(1, [f(1.0), f(-2.0), f(3.0), f(4.0)]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.fpscr & 0x10, 0, "VRINTX exact must not signal IXC");
    // SNaN lane quiets + IOC (bit0), ties-away on finite lanes.
    let (mut cpu, mut mem) = mve_boot(&[0xFFBA, 0x0542, 0xE7FE]);
    cpu.regs.q_write(1, [0x7F80_0001, f(1.5), f(-1.5), f(0.0)]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(
        mve_q(&cpu, 0),
        [0x7FC0_0001, f(2.0), f(-2.0), f(0.0)],
        "VRINTA SNaN lane wrong"
    );
    assert_eq!(cpu.regs.fpscr & 1, 1, "VRINTA SNaN must signal IOC");
}

#[test]
fn mve_tail_immshift_even_amounts() {
    let _g = lock_boot();
    // GAS grid (.pw-scratch/mvetail/gas/pins.s + probe1.s): even imm6
    // immediate shifts faulted pre-fix — the phase-3-ext gate required
    // b16=1 (imm6 LSB), so only odd-amount shifts decoded. AE3 shapes:
    // vshr.u16 q0,q0,#2 = FF9E 0050, vshl.i16 q2,q2,#6 = EF96 4554,
    // vshr.u32 q0,q0,#14 = FFB2 0050, vshr.s32 q0,q0,#8 = EFB8 0050,
    // vrshr.u16 q0,q0,#2 = FF9E 0250.
    let (mut cpu, mut mem) = mve_boot(&[0xFF9E, 0x0050, 0xE7FE]);
    cpu.regs.q_write(0, [0x0002_0001, 0x8004_0003, 0xFFFF_0000, 0x1234_5678]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [0, 0x2001_0000, 0x3FFF_0000, 0x048D_159E], "VSHRI.U16 #2 wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEF96, 0x4554, 0xE7FE]);
    cpu.regs.q_write(2, [0x0003_0001, 0x8000_FFFF, 0, 0x00FF_00F0]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0x00C0_0040, 0x0000_FFC0, 0, 0x3FC0_3C00], "VSHLI.I16 #6 wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xFFB2, 0x0050, 0xE7FE]);
    cpu.regs.q_write(0, [0xFFFF_FFFF, 0x0000_4000, 0x8000_0000, 0]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [0x0003_FFFF, 1, 0x0002_0000, 0], "VSHRI.U32 #14 wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEFB8, 0x0050, 0xE7FE]);
    cpu.regs.q_write(0, [0x8000_0000, 0x7F00_0000, 0x0000_0100, 0xFFFF_FFFF]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [0xFF80_0000, 0x007F_0000, 1, 0xFFFF_FFFF], "VSHRI.S32 #8 wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xFF9E, 0x0250, 0xE7FE]);
    cpu.regs.q_write(0, [0x0080_00FF, 0x0000_003F, 0x8000_FFFF, 0x0002_0001]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [0x0020_0040, 0x0000_0010, 0x2000_4000, 0x0001_0000], "VRSHRI.U16 #2 wrong");
}

#[test]
fn mve_tail_vminnm_vector() {
    let _g = lock_boot();
    // vminnm.f32 q0,q0,q5 = FF20 0F5A (AE3 verbatim, 8013b8fc):
    // sz=2 template — the FpMaxNm gate required b21=0, impossible for
    // sz=2 (b21 is sz[1]), so VMINNM vector faulted pre-fix while
    // VMAXNM (sz=0) worked. NaN yields the other operand; min(-0,+0)
    // keeps -0.
    let (mut cpu, mut mem) = mve_boot(&[0xFF20, 0x0F5A, 0xE7FE]);
    cpu.regs.q_write(0, [0x3F80_0000, 0x7FC0_0000, 0x8000_0000, 0x40A0_0000]);
    cpu.regs.q_write(5, [0x4000_0000, 0x4040_0000, 0x0000_0000, 0xBF80_0000]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(
        mve_q(&cpu, 0),
        [0x3F80_0000, 0x4040_0000, 0x8000_0000, 0xBF80_0000],
        "VMINNM.F32 wrong"
    );
}

#[test]
fn mve_tail_vcmp_cond_bits() {
    let _g = lock_boot();
    // GAS grid (.pw-scratch/mvetail/gas/probe1.s): vcmp.i32 ne,q1,r3 =
    // FE23 0FC3, vcmp.s16 lt,q3,q0 = FE17 1F80, vcmp.u32 hi,q6,q5 =
    // FE2D 0F8B (all AE3 verbatim, faulted pre-fix). Root cause: the
    // decode folded cond bit7 into the 4-bit Qn field and rejected
    // Qn>=8; in VCMP bit7 is cond[1] and Qn is bits19:17 only.
    // Scalar NE (cond=010 unsigned): lanes 1,3 differ from r3=3.
    let (mut cpu, mut mem) = mve_boot(&[0xFE23, 0x0FC3, 0xE7FE]);
    cpu.regs.q_write(1, [3, 4, 3, 4]);
    cpu.regs.r[3] = 3;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.vpr & 0xFFFF, 0xF0F0, "VCMP.I32 NE scalar P0 wrong");
    // Vector LT signed (cond=110): halfword lanes 0,3 are -1 < 0.
    let (mut cpu, mut mem) = mve_boot(&[0xFE17, 0x1F80, 0xE7FE]);
    cpu.regs.q_write(3, [0x0005_FFFF, 0xFFFF_0005, 0, 0]);
    cpu.regs.q_write(0, [0, 0, 0, 0]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.vpr & 0xFFFF, 0x00C3, "VCMP.S16 LT vector P0 wrong");
    // Vector HI unsigned (cond=011): lanes 0,2 are 10 > 5.
    let (mut cpu, mut mem) = mve_boot(&[0xFE2D, 0x0F8B, 0xE7FE]);
    cpu.regs.q_write(6, [10, 1, 10, 1]);
    cpu.regs.q_write(5, [5, 5, 5, 5]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.vpr & 0xFFFF, 0x0F0F, "VCMP.U32 HI vector P0 wrong");
}

#[test]
fn mve_tail_ed_widening_loads_verify() {
    let _g = lock_boot();
    // §164 census recount (decoder ground truth): the ED-space
    // widening forms were already claimed by the phase-1 widening
    // LdSt arm — this pin verifies execution semantics for the two
    // shapes the §164 list named (.s32/.u32 dst elements) that the
    // existing mve_vldrw_and_widening_loads pin does not cover:
    // vldrh.u32 q3,[r1] = FD99 6F00 (AE3 8002145c) and
    // vldrh.s32 q5,[r1],#8 = ECB9 AF04 (AE3 80068900).
    let (mut cpu, mut mem) = mve_boot(&[0xFD99, 0x6F00, 0xE7FE]);
    cpu.regs.r[1] = 0x2000_8000;
    for (i, v) in [0x8000u16, 0x7FFF, 0x0001, 0xFFFF].iter().enumerate() {
        mem.write16(0x2000_8000 + 2 * i as u32, *v);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 3), [0x8000, 0x7FFF, 1, 0xFFFF], "VLDRH.U32 wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xECB9, 0xAF04, 0xE7FE]);
    cpu.regs.r[1] = 0x2000_8100;
    for (i, v) in [0x8000u16, 0x7FFF, 0xFFFF, 0x0001].iter().enumerate() {
        mem.write16(0x2000_8100 + 2 * i as u32, *v);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 5), [0xFFFF_8000, 0x7FFF, 0xFFFF_FFFF, 1], "VLDRH.S32 wrong");
    assert_eq!(cpu.regs.r[1], 0x2000_8108, "VLDRH.S32 post-index writeback wrong");
}

#[test]
fn mve_tail2_sg_imm_word() {
    let _g = lock_boot();
    // GAS grid (.pw-scratch/mvetail2/gas/grid.s, cortex-m55):
    // vldrw.u32 q2,[q0,#16] = FD90 5E04 (AE3 verbatim, arm_cfft),
    // vstrw.32 q4,[q0,#-40] = FD00 9E0A (AE3 verbatim),
    // vldrw.u32 q1,[q0,#64]! = FDB0 3E10 (AE3 verbatim).
    // Semantics (QEMU mve_helper DO_VLDR_SG/DO_VSTR_SG ADDR_ADD):
    // addr[e] = Qm[e] + signed imm; WB form writes addr[e] back
    // into Qm[e] per lane. All four faulted pre-fix (FD space fell
    // into the widening LdSt gate, size=0 -> hard None).
    let (mut cpu, mut mem) = mve_boot(&[0xFD90, 0x5E04, 0xE7FE]);
    cpu.regs.q_write(0, [0x2000_1000, 0x2000_1100, 0x2000_1200, 0x2000_1300]);
    for i in 0..4u32 {
        mem.write32(0x2000_1000 + i * 0x100 + 16, 0xA000_0000 + i);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0xA000_0000, 0xA000_0001, 0xA000_0002, 0xA000_0003], "VLDRW sg_imm load wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xFD00, 0x9E0A, 0xE7FE]);
    cpu.regs.q_write(0, [0x2000_1000, 0x2000_1100, 0x2000_1200, 0x2000_1300]);
    cpu.regs.q_write(4, [11, 22, 33, 44]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    for i in 0..4u32 {
        assert_eq!(mem.read32(0x2000_1000 + i * 0x100 - 40), 11 * (i + 1), "VSTRW sg_imm store lane{i} wrong");
    }
    // Writeback form: Qm lanes each += +64.
    let (mut cpu, mut mem) = mve_boot(&[0xFDB0, 0x3E10, 0xE7FE]);
    cpu.regs.q_write(0, [0x2000_1000, 0x2000_1100, 0x2000_1200, 0x2000_1300]);
    for i in 0..4u32 {
        mem.write32(0x2000_1000 + i * 0x100 + 64, 0xB000_0000 + i);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 1), [0xB000_0000, 0xB000_0001, 0xB000_0002, 0xB000_0003], "VLDRW sg_imm wb load wrong");
    assert_eq!(mve_q(&cpu, 0), [0x2000_1040, 0x2000_1140, 0x2000_1240, 0x2000_1340], "VLDRW sg_imm wb writeback wrong");
}

#[test]
fn mve_tail2_sg_imm_dword() {
    let _g = lock_boot();
    // GAS grid: vldrd.u64 q2,[q0,#16] = FD90 5F02; WB form FD90 with
    // bit21 set = FDB0 5F02 (grid: vldrd.u64 q1,[q0,#504]! = FDB0 3F3F).
    // .64 lane law (QEMU DO_VLDR64_SG): pair e uses the even .32 word
    // of Qm as address base; WB updates that even word.
    let (mut cpu, mut mem) = mve_boot(&[0xFD90, 0x5F02, 0xE7FE]);
    cpu.regs.q_write(0, [0x2000_1000, 0xDEAD_BEEF, 0x2000_1100, 0xCAFE_BABE]);
    for i in 0..4u32 {
        mem.write32(0x2000_1000 + 16 + i * 4, 0xC000_0000 + i);
        mem.write32(0x2000_1100 + 16 + i * 4, 0xC100_0000 + i);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0xC000_0000, 0xC000_0001, 0xC100_0000, 0xC100_0001], "VLDRD sg_imm wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xFDB0, 0x5F02, 0xE7FE]);
    cpu.regs.q_write(0, [0x2000_1000, 0x1111_2222, 0x2000_1100, 0x3333_4444]);
    for i in 0..4u32 {
        mem.write32(0x2000_1000 + 16 + i * 4, 0xD000_0000 + i);
        mem.write32(0x2000_1100 + 16 + i * 4, 0xD100_0000 + i);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0xD000_0000, 0xD000_0001, 0xD100_0000, 0xD100_0001], "VLDRD sg_imm wb wrong");
    assert_eq!(mve_q(&cpu, 0), [0x2000_1010, 0x1111_2222, 0x2000_1110, 0x3333_4444], "VLDRD sg_imm wb base wrong");
    // vstrd.64 q4,[q1,#-48] = FD02 9F06 (grid): stores by pair bases.
    let (mut cpu, mut mem) = mve_boot(&[0xFD02, 0x9F06, 0xE7FE]);
    cpu.regs.q_write(1, [0x2000_1000, 0xEEEE_EEEE, 0x2000_1100, 0xDDDD_DDDD]);
    cpu.regs.q_write(4, [1, 2, 3, 4]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mem.read32(0x2000_1000 - 48), 1, "VSTRD sg_imm lane0 wrong");
    assert_eq!(mem.read32(0x2000_1000 - 48 + 4), 2, "VSTRD sg_imm lane1 wrong");
    assert_eq!(mem.read32(0x2000_1100 - 48), 3, "VSTRD sg_imm lane2 wrong");
    assert_eq!(mem.read32(0x2000_1100 - 48 + 4), 4, "VSTRD sg_imm lane3 wrong");
}

#[test]
fn mve_tail2_signed_gather() {
    let _g = lock_boot();
    // GAS grid: vldrbt.s32 q3,[r0,q1] = EC90 6F02 (AE3 verbatim, the
    // 1 remaining signed gather), vldrh.s32 q3,[r0,q1] = EC90 6F12,
    // vldrb.u32 q3,[r0,q1] = FC90 6F02 (unsigned widening gather:
    // 1-byte transfers zero-extended to .32 lanes — the pre-fix
    // Gather arm loaded esize bytes instead of msize bytes).
    let (mut cpu, mut mem) = mve_boot(&[0xEC90, 0x6F02, 0xE7FE]);
    cpu.regs.r[0] = 0x2000_1000;
    cpu.regs.q_write(1, [0, 4, 8, 12]);
    for (i, b) in [0x80u8, 0x7F, 0xFF, 0x01].iter().enumerate() {
        mem.write8(0x2000_1000 + 4 * i as u32, *b);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 3), [0xFFFF_FF80, 0x7F, 0xFFFF_FFFF, 1], "VLDRB.S32 gather sign-extend wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEC90, 0x6F12, 0xE7FE]);
    cpu.regs.r[0] = 0x2000_1000;
    cpu.regs.q_write(1, [0, 4, 8, 12]);
    for (i, v) in [0x8000u16, 0x7FFF, 0xFFFF, 0x0001].iter().enumerate() {
        mem.write16(0x2000_1000 + 4 * i as u32, *v);
    }
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 3), [0xFFFF_8000, 0x7FFF, 0xFFFF_FFFF, 1], "VLDRH.S32 gather sign-extend wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xFC90, 0x6F02, 0xE7FE]);
    cpu.regs.r[0] = 0x2000_1000;
    cpu.regs.q_write(1, [0, 4, 8, 12]);
    mem.write32(0x2000_1000, 0x11223344);
    mem.write32(0x2000_1004, 0x55667788);
    mem.write32(0x2000_1008, 0x99AABBCC);
    mem.write32(0x2000_100C, 0xDDEEFF00);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 3), [0x44, 0x88, 0xCC, 0x00], "VLDRB.U32 gather msize wrong");
}

#[test]
fn mve_tail2_fp_scalar() {
    let _g = lock_boot();
    // GAS grid (.pw-scratch/mvetail2/gas/grid.s): vmul.f32 q2,q2,r8 =
    // EE35 4E68 (AE3 verbatim), vfma.f32 q0,q2,r1 = EE35 0E41 (AE3),
    // vfmas.f32 q0,q2,r1 = EE35 1E41, vadd.f32 q0,q2,r1 = EE34 0F41,
    // vsub.f32 q0,q2,r1 = EE34 1F41. GP scalar broadcasts to all
    // lanes; VFMA = Qn*Rm+Qd, VFMAS = Qn*Qd+Rm (fused, one rounding).
    let f = |x: f32| x.to_bits();
    let (mut cpu, mut mem) = mve_boot(&[0xEE35, 0x4E68, 0xE7FE]);
    cpu.regs.q_write(2, [f(1.5), f(-2.0), f(0.5), f(4.0)]);
    cpu.regs.r[8] = f(2.0);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [f(3.0), f(-4.0), f(1.0), f(8.0)], "VMUL.F32 scalar wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEE35, 0x0E41, 0xE7FE]);
    cpu.regs.q_write(0, [f(10.0), f(10.0), f(10.0), f(10.0)]);
    cpu.regs.q_write(2, [f(1.0), f(2.0), f(3.0), f(4.0)]);
    cpu.regs.r[1] = f(0.5);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [f(10.5), f(11.0), f(11.5), f(12.0)], "VFMA.F32 scalar wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEE35, 0x1E41, 0xE7FE]);
    cpu.regs.q_write(0, [f(10.0), f(10.0), f(10.0), f(10.0)]);
    cpu.regs.q_write(2, [f(1.0), f(2.0), f(3.0), f(4.0)]);
    cpu.regs.r[1] = f(0.5);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [0x4128_0000, 0x41A4_0000, 0x41F4_0000, 0x4222_0000], "VFMAS.F32 scalar wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEE34, 0x0F41, 0xE7FE]);
    cpu.regs.q_write(0, [f(1.0), f(1.0), f(3.0), f(4.0)]);
    cpu.regs.q_write(2, [f(0.5), f(0.5), f(0.5), f(0.5)]);
    cpu.regs.r[1] = f(0.5);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    // vadd q0=q2+r1: Qn field is q2 (bits19:17=010); dest q0.
    assert_eq!(mve_q(&cpu, 0), [f(1.0), f(1.0), f(1.0), f(1.0)], "VADD.F32 scalar wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEE34, 0x1F41, 0xE7FE]);
    cpu.regs.q_write(0, [f(1.0), f(2.0), f(3.0), f(4.0)]);
    cpu.regs.q_write(2, [f(0.5), f(2.5), f(2.5), f(3.5)]);
    cpu.regs.r[1] = f(0.5);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 0), [f(0.0), f(2.0), f(2.0), f(3.0)], "VSUB.F32 scalar wrong");
}

#[test]
fn mve_tail2_fp_cmp_scalar() {
    let _g = lock_boot();
    // GAS grid: vcmp.f32 lt,q5,zr = EE3B 1FCF (AE3 verbatim),
    // eq = EE3B 0F41, ne = EE3B 0FC1, ge = EE3B 1F41,
    // gt = EE3B 1F61, le = EE3B 1FE1. Predicate bits replicate per
    // .32 lane (4 bits/lane), mirroring the integer VCMP law.
    let f = |x: f32| x.to_bits();
    let (mut cpu, mut mem) = mve_boot(&[0xEE3B, 0x1FCF, 0xE7FE]);
    cpu.regs.q_write(5, [f(-1.0), f(0.0), f(1.0), f(-0.5)]);
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(cpu.regs.vpr & 0xFFFF, 0xF00F, "VCMP.F32 LT vs zr P0 wrong");
    for (h2, want, name) in [
        (0x0F41u16, 0x0F00u32, "EQ"),
        (0x0FC1, 0xF0FF, "NE"),
        (0x1F41, 0xFF00, "GE"),
        (0x1F61, 0xF000, "GT"),
        (0x1FE1, 0x0FFF, "LE"),
        (0x1FC1, 0x00FF, "LT"),
    ] {
        let (mut cpu, mut mem) = mve_boot(&[0xEE3B, h2, 0xE7FE]);
        cpu.regs.q_write(5, [f(1.0), f(2.0), f(3.0), f(4.0)]);
        cpu.regs.r[1] = f(3.0);
        let sys = crate::sys();
        cpu.run(sys, &mut mem, 6);
        no_fault(&cpu, &mem);
        assert_eq!(cpu.regs.vpr & 0xFFFF, want, "VCMP.F32 {name} scalar P0 wrong");
    }
}

#[test]
fn mve_tail2_shl_scalar() {
    let _g = lock_boot();
    // GAS grid: vshl.s32 q2,r4 = EE39 5E64 (AE3 verbatim),
    // vrshl.s32 q2,r4 = EE3B 5E64, vqshl.s32 q2,r4 = EE39 5EE4,
    // vshl.s16 q2,r4 = EE35 5E64. In-place Qd shift by GP Rm
    // (sign-extended at element size); VQSHL saturates + QC.
    let (mut cpu, mut mem) = mve_boot(&[0xEE39, 0x5E64, 0xE7FE]);
    cpu.regs.q_write(2, [1, 0xFFFF_FFFF, 0x4000_0000, 0x1234_5678]);
    cpu.regs.r[4] = 1;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [2, 0xFFFF_FFFE, 0x8000_0000, 0x2468_ACF0], "VSHL.S32 scalar wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEE39, 0x5E64, 0xE7FE]);
    cpu.regs.q_write(2, [0x0000_0100, 0xFFFF_FF00, 0x8000_0000, 0x7FFF_FFFF]);
    cpu.regs.r[4] = 0xFFFF_FFFF; // -1: arithmetic right shift
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0x80, 0xFFFF_FF80, 0xC000_0000, 0x3FFF_FFFF], "VSHL.S32 scalar negative shift wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEE3B, 0x5E64, 0xE7FE]);
    cpu.regs.q_write(2, [3, 0xFFFF_FFFD, 0x8000_0000, 7]);
    cpu.regs.r[4] = 0xFFFF_FFFF; // -1: rounding right shift by 1 (positive = left, as vector)
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [2, 0xFFFF_FFFF, 0xC000_0000, 4], "VRSHL.S32 scalar wrong");
    let (mut cpu, mut mem) = mve_boot(&[0xEE39, 0x5EE4, 0xE7FE]);
    cpu.regs.q_write(2, [0x7FFF_FFFF, 0x8000_0000, 1, 0xFFFF_FFFF]);
    cpu.regs.r[4] = 1;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0x7FFF_FFFF, 0x8000_0000, 2, 0xFFFF_FFFE], "VQSHL.S32 scalar sat wrong");
    assert_eq!(cpu.regs.fpscr & (1 << 27), 1 << 27, "VQSHL.S32 scalar must set QC");
    let (mut cpu, mut mem) = mve_boot(&[0xEE35, 0x5E64, 0xE7FE]);
    cpu.regs.q_write(2, [0x0001_0002, 0x8000_7FFF, 0xFFFF_0001, 0x4000_C000]);
    cpu.regs.r[4] = 2;
    let sys = crate::sys();
    cpu.run(sys, &mut mem, 6);
    no_fault(&cpu, &mem);
    assert_eq!(mve_q(&cpu, 2), [0x0004_0008, 0x0000_FFFC, 0xFFFC_0004, 0], "VSHL.S16 scalar wrong");
}

// ── Debug fabric pins (SWD DP + halt/step/breakpoints/watchpoints/FPB) ──
// Synthetic hand-encoded programs (dual_img layout): image at
// 0x08000000, reset PC 0x08000101, code at img offset 0x100.

fn dbg_img(code: &[u16], pool: &[(usize, u32)]) -> Vec<u8> {
    dual_img(code, pool)
}

fn dbg_wasmcpu(code: &[u16], pool: &[(usize, u32)]) -> crate::WasmCpu {
    let sys = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys);
    crate::debug_fabric::reset_all();
    let mut cpu = crate::WasmCpu::new(0x2003_0000, 0x0800_0101, 0x100000, 0x40000);
    cpu.load_firmware(&dbg_img(code, pool), 0x0800_0000);
    cpu
}

/// Halt freezes PC/regs across steps; single-step executes exactly one
/// instruction (fusions stand down — the subs loop is a fused shape);
/// run resumes. Values captured BEFORE asserts, fabric reset first so
/// a failure cannot leak an armed halt into parallel tests.
#[test]
fn debug_halt_step_resume_exact() {
    let _g = lock_boot();
    let _f = crate::debug_fabric::fab_lock();
    // 0100 movs r0,#3 ; 0102 subs r0,#1 ; 0104 bne 0102 ; 0106 b .
    let code: [u16; 4] = [0x2003, 0x3801, 0xD1FD, 0xE7FE];
    let mut cpu = dbg_wasmcpu(&code, &[]);
    cpu.step(1); // movs
    cpu.debug_halt();
    let (pc0, r0_0) = (cpu.get_pc(), cpu.get_regs()[0]);
    let n_frozen = cpu.step(1000);
    let pc1 = cpu.get_pc();
    let n_step = cpu.debug_step(); // exactly the subs (fusion off)
    let (pc2, r0_1) = (cpu.get_pc(), cpu.get_regs()[0]);
    cpu.debug_run();
    let n_run = cpu.step(50);
    let (pc3, r0_2, halted) = (cpu.get_pc(), cpu.get_regs()[0], cpu.debug_halted());
    crate::debug_fabric::reset_all();
    assert_eq!(r0_0, 3, "setup: r0=3 after movs");
    assert_eq!(n_frozen, 0, "halted step executes nothing");
    assert_eq!(pc1, pc0, "PC frozen while halted");
    assert_eq!(n_step, 1, "debug_step executes exactly one instruction");
    assert_eq!(r0_1, 2, "one subs executed (no fusion run-out)");
    assert_eq!(pc2 & !1, 0x0800_0104, "PC at the bne after one step");
    assert!(n_run > 1, "resume runs again: {n_run}");
    assert_eq!(r0_2, 0, "loop completes after resume");
    assert!(!halted, "not halted after resume");
}

/// Breakpoint halts BEFORE the instruction at BP (PC reads the BP
/// address, the instruction has not executed), resume steps over it,
/// next loop arrival trips again. Trip log carries [code, addr, pc].
#[test]
fn debug_breakpoint_halts_before_exec() {
    let _g = lock_boot();
    let _f = crate::debug_fabric::fab_lock();
    // 0100 movs r0,#0 ; 0102 adds r0,#1 ; 0104 b 0102
    let code: [u16; 3] = [0x2000, 0x3001, 0xE7FD];
    let mut cpu = dbg_wasmcpu(&code, &[]);
    let slot = cpu.debug_set_breakpoint(0x0800_0102);
    cpu.step(10000);
    let (pc_hit, r0_hit, halted) = (cpu.get_pc(), cpu.get_regs()[0], cpu.debug_halted());
    let trips1 = cpu.debug_take_trips();
    let n_over = cpu.debug_step(); // executes the adds exactly once
    let (pc_over, r0_over) = (cpu.get_pc(), cpu.get_regs()[0]);
    cpu.debug_run();
    cpu.step(10000); // next arrival trips again
    let (r0_hit2, halted2) = (cpu.get_regs()[0], cpu.debug_halted());
    let trips2 = cpu.debug_take_trips();
    let removed = cpu.debug_clear_breakpoint(slot);
    cpu.debug_run();
    cpu.step(20);
    let r0_after = cpu.get_regs()[0];
    crate::debug_fabric::reset_all();
    assert!(halted, "breakpoint halted the core");
    assert_eq!(pc_hit & !1, 0x0800_0102, "PC reads the breakpoint address");
    assert_eq!(r0_hit, 0, "adds at BP not yet executed");
    assert_eq!(trips1, vec![1, 0x0800_0102, 0x0800_0102], "host BP trip triple");
    assert_eq!(n_over, 1, "step-over executes one instruction");
    assert_eq!(r0_over, 1, "step-over executed the adds once");
    assert_eq!(pc_over & !1, 0x0800_0104, "PC past the BP after step-over");
    assert!(halted2 && r0_hit2 == 1, "next arrival trips again (r0={r0_hit2})");
    assert_eq!(trips2.len(), 3, "second trip recorded");
    assert!(removed, "breakpoint removed");
    assert!(r0_after > 1, "runs free after removal (r0={r0_after})");
}

/// Guest-programmed FPB: FP_CTRL keyed enable + FP_COMP0 arms a real
/// breakpoint that halts the core (trip code 2). FP_CTRL reads back
/// NUM_COMP0=6/NUM_CODE1=6 + ENABLE.
#[test]
fn debug_fpb_program_halts() {
    let _g = lock_boot();
    let _f = crate::debug_fabric::fab_lock();
    // 0100 ldr r0,=0xE0002000 ; 0102 ldr r1,=0xA501 ; 0104 str r1,[r0]
    // 0106 ldr r1,=0x0800010D ; 0108 str r1,[r0,#8] ; 010A movs r2,#0
    // 010C adds r2,#1 (FPB target) ; 010E b 010C
    let code: [u16; 8] = [0x4804, 0x4905, 0x6001, 0x4905, 0x6081, 0x2200, 0x3201, 0xE7FD];
    let pool: [(usize, u32); 3] = [
        (0x114, 0xE000_2000),
        (0x118, 0x0000_A501),
        (0x11C, 0x0800_010D),
    ];
    let mut cpu = dbg_wasmcpu(&code, &pool);
    cpu.step(10000);
    let (pc_hit, r2_hit, halted) = (cpu.get_pc(), cpu.get_regs()[2], cpu.debug_halted());
    let trips = cpu.debug_take_trips();
    let fp_ctrl = cpu.read32(0xE000_2000);
    let fp_comp0 = cpu.read32(0xE000_2008);
    crate::debug_fabric::reset_all();
    assert!(halted, "FPB breakpoint halted the core");
    assert_eq!(pc_hit & !1, 0x0800_010C, "PC at the FPB comparator address");
    assert_eq!(r2_hit, 0, "adds at FPB target not yet executed");
    assert_eq!(trips, vec![2, 0x0800_010C, 0x0800_010C], "FPB trip triple (code 2)");
    assert_eq!(fp_ctrl, 0x661, "FP_CTRL: NUM=6/6 + ENABLE");
    assert_eq!(fp_comp0, 0x0800_010D, "FP_COMP0 storage");
}

/// Watchpoint on a guest store: halts after the accessing instruction
/// (trip addr = watched addr, trip pc = the store), the stored value
/// has landed, resume trips again on the second store. Host probe
/// reads of the watched word do not self-trip (suppress).
#[test]
fn debug_watchpoint_write_trips() {
    let _g = lock_boot();
    let _f = crate::debug_fabric::fab_lock();
    // 0100 ldr r0,=0x20000040 ; 0102 movs r1,#0x11 ; 0104 str r1,[r0]
    // 0106 movs r1,#0x22 ; 0108 str r1,[r0] ; 010A b .
    let code: [u16; 6] = [0x4803, 0x2111, 0x6001, 0x2122, 0x6001, 0xE7FE];
    let pool: [(usize, u32); 1] = [(0x110, 0x2000_0040)];
    let mut cpu = dbg_wasmcpu(&code, &pool);
    let slot = cpu.debug_set_watchpoint(2, 0x2000_0040, 4); // write-only
    cpu.step(10000);
    let (halted, word) = (cpu.debug_halted(), cpu.read32(0x2000_0040));
    let trips1 = cpu.debug_take_trips();
    cpu.debug_run();
    cpu.step(10000);
    let (halted2, word2) = (cpu.debug_halted(), cpu.read32(0x2000_0040));
    let trips2 = cpu.debug_take_trips();
    let removed = cpu.debug_clear_watchpoint(slot);
    crate::debug_fabric::reset_all();
    assert!(halted, "watchpoint halted the core");
    assert_eq!(word, 0x11, "first store landed before the halt");
    assert_eq!(trips1, vec![4, 0x2000_0040, 0x0800_0104], "watch-W trip triple");
    assert!(halted2 && word2 == 0x22, "second store trips again");
    assert_eq!(trips2, vec![4, 0x2000_0040, 0x0800_0108], "second watch trip");
    assert!(removed, "watchpoint removed");
}

/// SWD DP against the live F407 system: DPIDR is the DBGMCU word,
/// CTRL/STAT ACKs follow REQs, AP0 DRW/SELECT route, RDBUFF mirrors.
#[test]
fn debug_swd_dp_ap_live() {
    let _g = lock_boot();
    let _f = crate::debug_fabric::fab_lock();
    let code: [u16; 1] = [0xE7FE];
    let mut cpu = dbg_wasmcpu(&code, &[]);
    cpu.write32(0x2000_0040, 0xCAFE_BABE);
    let (dpidr, cs_pre, base, idr) = {
        let a = cpu.swd_dp_read(0x00);
        cpu.swd_dp_write(0x08, 0xC000_0000);
        let b = cpu.swd_dp_read(0x08);
        cpu.swd_dp_write(0x0C, 0x0000_0000); // SELECT: AP0 bank0
        cpu.swd_ap_write(0, 0x04, 0x2000_0040); // TAR
        cpu.swd_ap_write(0, 0x00, 0x10); // CSW AddrInc=single
        let base = cpu.swd_ap_read(0, 0xF8);
        let idr = cpu.swd_ap_read(0, 0xFC);
        (a, b, base, idr)
    };
    let (drw, rdbuff, tar_after) = {
        let v = cpu.swd_ap_read(0, 0x08); // DRW @ TAR
        let r = cpu.swd_dp_read(0x0C); // RDBUFF mirror
        let t = cpu.swd_ap_read(0, 0x04); // TAR advanced by AddrInc
        (v, r, t)
    };
    let ap1 = cpu.swd_ap_read(0, 0x00); // APSEL still 0 here; select AP1 below
    cpu.swd_dp_write(0x0C, 0x0100_0000);
    let ap1_after = cpu.swd_ap_read(0, 0x00);
    let sel = cpu.swd_select();
    crate::debug_fabric::reset_all();
    assert_eq!(dpidr, 0x1001_6413, "DPIDR = F407 DBGMCU IDCODE");
    assert_eq!(cs_pre & 0x3000_0000, 0x3000_0000, "CTRL/STAT ACKs live");
    assert_eq!(base, 0xE00E_1000, "AP0 BASE");
    assert_eq!(idr, 0x0477_0001, "AP0 IDR");
    assert_eq!(drw, 0xCAFE_BABE, "DRW reads guest memory at TAR");
    assert_eq!(rdbuff, 0xCAFE_BABE, "RDBUFF mirrors the AP read");
    assert_eq!(tar_after, 0x2000_0044, "TAR post-incremented (AddrInc single)");
    assert_eq!(ap1, 0x10, "CSW storage on AP0");
    assert_eq!(ap1_after, 0, "AP1 has no fabric (reads 0)");
    assert_eq!(sel, 0x0100_0000, "SELECT stored");
}

// DMA-master GTZC attribution (RM0438 Table 12/13; .pw-scratch/dmaattr/):
// L5 classic DMA channels carry SECM(17)/SSEC(18)/DSEC(19)/PRIV(20) in
// CCRx. The stage-time channel snapshot — not the drain-time CPU ctx —
// judges both sides of the transfer in the Rust sync drain: a denied
// read returns zeros, a denied write is dropped, the transfer still
// completes, and the TZIC flag of the denied resource raises.
#[test]
fn dmaattr_l5_snapshot_judge() {
    let _g = lock_boot();
    crate::system::set_tz_active(true);
    crate::system::set_v8m_active(true);
    crate::system::set_gtzc_tzen(true);
    crate::system::set_mpu_enabled(false);
    crate::system::set_unalign_trp(false);
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32l552.svd"));
    crate::init_svd_for_test(sys_new);
    let sys = crate::sys();
    assert!(crate::system::gtzc_present(), "L552 map must latch GTZC presence");
    let mut mem = FlatMemory::new(0x1000, 0x30000);
    // SAU ALLNS (MPU CTRL bit1) so NS register writes reach the DMA model.
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 0x2);
    let _ = crate::system::take_bus_fault();
    let _ = crate::system::take_secure_fault();
    const DMA1: u32 = 0x4002_0000;
    const CCR1: u32 = DMA1 + 0x08;
    const SRC: u32 = 0x2000_0100; // MPCBB1 block0: Secure at reset (TZEN=1)
    const DST: u32 = 0x2000_0200;
    mem.load(&[0x11, 0x22, 0x33, 0x44], SRC);
    let stage = |mem: &mut FlatMemory, ccr: u32| {
        mem.write32(DMA1 + 0x10, SRC); // CPAR1
        mem.write32(DMA1 + 0x14, DST); // CM0AR1
        mem.write32(DMA1 + 0x0C, 4);   // CNDTR1: 4 x 1 byte
        mem.write32(CCR1, ccr);
    };
    let dst_bytes = |mem: &mut FlatMemory| -> [u8; 4] {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        let v = mem.read32(DST);
        v.to_le_bytes()
    };
    // A: non-secure channel (SECM=0) memcopy into Secure block0. Drain
    // under Secure+Priv CPU ctx — the NS snapshot must still block.
    mem.load(&[0xEE, 0xEE, 0xEE, 0xEE], DST);
    stage(&mut mem, (1 << 14) | (1 << 7) | 1); // MEM2MEM|MINC|EN
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    mem.service_sync_dma();
    assert_eq!(dst_bytes(&mut mem), [0xEE, 0xEE, 0xEE, 0xEE],
        "NS channel writes to Secure SRAM ignored (snapshot judged)");
    let sr3 = sys.p.read(sys, 0x4003_2800 + 0x18, 4);
    assert_ne!(sr3 & (1 << 4), 0, "L5 SRAM1F raised (SR3 b4), sr3={sr3:#x}");
    // B: secure channel (SECM|SSEC|DSEC|PRIV) — CCR security bits store,
    // and the copy lands even when the drain runs under NS CPU ctx.
    mem.load(&[0xEE, 0xEE, 0xEE, 0xEE], DST);
    stage(&mut mem, (1 << 14) | (1 << 7) | (0xF << 17) | 1);
    assert_eq!(mem.read32(CCR1) & (0xF << 17), 0xF << 17,
        "CCR1 SECM/SSEC/DSEC/PRIV store on L5");
    crate::system::set_current_secure(false); // drain-time ctx must not matter
    crate::system::set_cpu_context(true, false);
    mem.service_sync_dma();
    assert_eq!(dst_bytes(&mut mem), [0x11, 0x22, 0x33, 0x44],
        "secure channel copy lands under NS drain ctx (snapshot wins)");
    // C: split attrs — SECM=1, SSEC=0 (NS source), DSEC=1 (Secure dest):
    // the read side is judged NS against Secure block0 -> zeros land.
    mem.load(&[0xEE, 0xEE, 0xEE, 0xEE], DST);
    stage(&mut mem, (1 << 14) | (1 << 7) | (1 << 17) | (1 << 19) | 1);
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    mem.service_sync_dma();
    assert_eq!(dst_bytes(&mut mem), [0, 0, 0, 0],
        "SSEC=0 read of Secure source returns zeros, DSEC=1 write lands");
    // teardown for the shared-global batteries
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    crate::system::set_tz_active(false);
    crate::system::set_v8m_active(false);
    crate::system::set_mpu_enabled(false);
}

// Wave-2 (2026-12-15): dmaattr_l5_snapshot_judge rows A+B replicated on
// the STM32L562 map (same L5 GTZC geom; service_sync_dma is
// cpu-module-private, hence this pin lives beside the L552 original).
#[test]
fn m33_l562_dma_mem2mem_judged() {
    let _g = lock_boot();
    crate::system::set_tz_active(true);
    crate::system::set_v8m_active(true);
    crate::system::set_gtzc_tzen(true);
    crate::system::set_mpu_enabled(false);
    crate::system::set_unalign_trp(false);
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32l562.svd"));
    crate::init_svd_for_test(sys_new);
    let sys = crate::sys();
    assert!(crate::system::gtzc_present(), "L562 map must latch GTZC presence");
    let mut mem = FlatMemory::new(0x1000, 0x30000);
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    sys.p.write(sys, 0xE000_EDD0, 4, 0x2);
    let _ = crate::system::take_bus_fault();
    let _ = crate::system::take_secure_fault();
    const DMA1: u32 = 0x4002_0000;
    const CCR1: u32 = DMA1 + 0x08;
    const SRC: u32 = 0x2000_0100;
    const DST: u32 = 0x2000_0200;
    mem.load(&[0x11, 0x22, 0x33, 0x44], SRC);
    let stage = |mem: &mut FlatMemory, ccr: u32| {
        mem.write32(DMA1 + 0x10, SRC);
        mem.write32(DMA1 + 0x14, DST);
        mem.write32(DMA1 + 0x0C, 4);
        mem.write32(CCR1, ccr);
    };
    let dst_bytes = |mem: &mut FlatMemory| -> [u8; 4] {
        crate::system::set_current_secure(true);
        crate::system::set_cpu_context(true, false);
        mem.read32(DST).to_le_bytes()
    };
    mem.load(&[0xEE, 0xEE, 0xEE, 0xEE], DST);
    stage(&mut mem, (1 << 14) | (1 << 7) | 1);
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    mem.service_sync_dma();
    assert_eq!(dst_bytes(&mut mem), [0xEE, 0xEE, 0xEE, 0xEE],
        "L562 NS DMA channel write to Secure SRAM ignored");
    mem.load(&[0xEE, 0xEE, 0xEE, 0xEE], DST);
    stage(&mut mem, (1 << 14) | (1 << 7) | (0xF << 17) | 1);
    assert_eq!(mem.read32(CCR1) & (0xF << 17), 0xF << 17,
        "L562 DMA1 CCR1 SECM/SSEC/DSEC/PRIV store");
    crate::system::set_current_secure(false);
    crate::system::set_cpu_context(true, false);
    mem.service_sync_dma();
    assert_eq!(dst_bytes(&mut mem), [0x11, 0x22, 0x33, 0x44],
        "L562 secure DMA channel copy lands under NS drain ctx");
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    crate::system::set_tz_active(false);
    crate::system::set_v8m_active(false);
    crate::system::set_mpu_enabled(false);
}

// §177 residual (1): WB0 DMA mem2mem sourced from the OTP window must
// read the programmed OTP backing store, not the RAM-view fallback
// (read_ram_byte returned 0 there). Mirrors the §177 e2e probe setup
// (0x0BADF00D programmed at OTP+0x10 via the FLASH_CTRL apply path).
// Fail-pre: dst lands 0x00000000 (CPU readback below already passes).
#[test]
fn wb0_dma_mem2mem_from_otp_lands_programmed_word() {
    let _g = lock_boot();
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32wb09.svd"));
    crate::init_svd_for_test(sys_new);
    let mut mem = FlatMemory::new(0x800, 0x10000);
    mem.set_flash_base(0x1004_0000); // WB0 app-flash base gates the OTP store
    const OTP_SRC: u32 = crate::cpu::mem::WB0_OTP_BASE + 0x10;
    const DST: u32 = 0x2000_0100;
    mem.flash_program_word(OTP_SRC, 0x0BAD_F00D);
    assert_eq!(mem.read32(OTP_SRC), 0x0BAD_F00D,
        "CPU readback sees the programmed OTP word (store programmed)");
    mem.load(&[0xEE, 0xEE, 0xEE, 0xEE], DST);
    const DMA: u32 = 0x4870_0000; // WB0 DMA (stm32wb09.svd), F1 channel layout
    mem.write32(DMA + 0x10, OTP_SRC); // CPAR1 = OTP source
    mem.write32(DMA + 0x14, DST);     // CMAR1 = RAM dest
    mem.write32(DMA + 0x0C, 1);       // CNDTR1: 1 x 32-bit
    let ccr = (1 << 14) | (2 << 10) | (2 << 8) | (1 << 7) | (1 << 1) | 1;
    mem.write32(DMA + 0x08, ccr);     // CCR1 EN|TCIE|MINC|PSIZE32|MSIZE32|MEM2MEM
    mem.service_sync_dma();
    assert_eq!(mem.read32(DST), 0x0BAD_F00D,
        "DMA mem2mem from OTP lands the programmed word (read_ram_byte consults wb0_otp)");
    crate::system::set_current_secure(true);
    crate::system::set_cpu_context(true, false);
    crate::system::set_tz_active(false);
    crate::system::set_v8m_active(false);
    crate::system::set_mpu_enabled(false);
}

// Crazyflie cf2 RX ownership (§251 follow-up): a classic-DMA peripheral
// read from I2C DR staged BEFORE CR2.DMAEN rises (cf2's DMA_Cmd pre-STart
// + EV-ISR I2C_DMACmd arm) must drain in-step at the DMAEN write — the
// memory owner (service_sync_dma, run after every peripheral store)
// consumes the beats at request time, so later CPU DR reads / STOP /
// buffer reuse cannot poison the landing with shifted or stuck bytes.
// Fail-pre: service_sync_dma only drains MemCopy, so the transfer sat
// queued for the step-end JS drain and DST kept the sentinel forever.
#[test]
fn i2c_rx_dma_drains_in_step_at_request_time_cfrxown() {
    let _g = lock_boot();
    // Global-ext registration (removed at pin end): FlatMemory routes
    // peripheral stores through the process sys(), which new_svd builds
    // from the global device list.
    let regfile = std::rc::Rc::new(std::cell::RefCell::new(
        crate::ext_devices::i2c_regfile::I2cRegFile::new(
            crate::ext_devices::i2c_regfile::I2cRegFileConfig {
                peripheral: "I2C1".into(),
                address: 0x50,
                size: 16,
                init: (0..16u8).map(|i| 0xA0 + i).collect(),
                clear_on_read: vec![],
                ptr_bytes: 1,
            },
        ),
    ));
    crate::system::get_ext_devices().lock().unwrap().i2c_regfiles.push(regfile.clone());
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys_new);
    let sys = crate::sys();
    let mut mem = FlatMemory::new(0x100000, 0x20000);
    const I2C1: u32 = 0x4000_5400;
    const DMA1: u32 = 0x4002_6000; // F407 DMA1 (stm32f407.svd)
    const DST: u32 = 0x2000_0100;
    mem.load(&[0xEE; 6], DST);
    // Master-read transaction: PE + START + addr-read (byte0 prefetched).
    mem.write32(I2C1, 1);
    mem.write32(I2C1, 1 | (1 << 8));
    mem.write32(I2C1 + 0x10, 0xA1);
    // Stage DMA1 stream0 peripheral-read (DIR=00), 6 byte beats -> DST.
    mem.write32(DMA1 + 0x18, I2C1 + 0x10); // PAR0 = I2C1_DR
    mem.write32(DMA1 + 0x1C, DST); // M0AR0
    mem.write32(DMA1 + 0x14, 6); // NDTR0
    mem.write32(DMA1 + 0x10, (1 << 10) | (1 << 4) | 1); // CR0 MINC|TCIE|EN
    assert_eq!(sys.pending_dma_count(), 1, "transfer staged at EN (DMAEN still off)");
    assert_eq!(&mem.read32(DST).to_le_bytes()[..4], &[0xEE; 4][..], "nothing landed before DMAEN");
    // EV-ISR arm: CR2 DMAEN|BUF|EVT. The store boundary itself must
    // drain (no explicit service call here — in-step is the law).
    mem.write32(I2C1 + 0x04, (1 << 11) | (1 << 10) | (1 << 9)); // DMAEN@11 (SVD) | BUF | EVT
    let landed: Vec<u8> = (0..6).map(|i| mem.read8(DST + i)).collect();
    assert_eq!(landed, vec![0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5],
        "RX beats land request-time bytes at the DMAEN write");
    assert_eq!(sys.pending_dma_count(), 0, "Rust drain consumed the transfer (JS must not re-drain)");
    assert_ne!(mem.read32(DMA1) & (1 << 5), 0, "TCIF0 latches at completion");
    // Intervening CPU consumption + STOP (the cf2 race): landed bytes
    // are immune — they were sampled at request time, not step-end.
    let _ = mem.read8(I2C1 + 0x10);
    let _ = mem.read8(I2C1 + 0x10);
    mem.write32(I2C1, 1 | (1 << 9)); // STOP
    mem.service_sync_dma();
    let landed2: Vec<u8> = (0..6).map(|i| mem.read8(DST + i)).collect();
    assert_eq!(landed2, vec![0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5],
        "landed bytes survive later DR reads/STOP (no late re-scatter)");
    // Deregister the global peer (identity-clean under BOOT_LOCK).
    let ptr = std::rc::Rc::as_ptr(&regfile);
    crate::system::get_ext_devices().lock().unwrap().i2c_regfiles
        .retain(|d| std::rc::Rc::as_ptr(d) != ptr);
}

// SDIO TX wire phase (§285 residuals): a Write-direction DMA transfer
// to the SDIO FIFO port, staged before CMD24 (deferred queue), must
// drain IN-STEP when its wire window elapses during a plain Cpu::run
// spin — TC pends (DMA IRQ69 ISPR) and DATAEND latches (STA field,
// read without a STA poll) at that boundary, with no JS step-end
// drain, no tick(), and no STA read. Fail-pre: the transfer sat in
// the deferred/pending queue for the JS drain, so after the run ISPR
// stayed clear and DATAEND never latched.
#[test]
fn sdio_tx_dma_drains_in_step_at_wire_window() {
    let _g = lock_boot();
    // Minimal image: vector SP + reset into a spin loop at 0x08000100.
    let mut bin = vec![0u8; 0x102];
    bin[0..4].copy_from_slice(&0x2000_8000u32.to_le_bytes());
    bin[4..8].copy_from_slice(&0x0800_0101u32.to_le_bytes());
    bin[0x100..0x102].copy_from_slice(&0xE7FEu16.to_le_bytes()); // b .
    let (mut cpu, mut mem) = boot(&bin);
    let sys = crate::sys();
    sys.p.sdio_bind_card(8);
    const SDIO: u32 = 0x4001_2C00;
    const FIFO: u32 = SDIO + 0x80;
    const SRC: u32 = 0x2000_0100;
    let sta_bits = |sys: &WasmSystem| -> u32 {
        for slot in &sys.p.peripherals {
            if slot.start == SDIO {
                let mut b = slot.peripheral.borrow_mut();
                return b.as_any_mut().downcast_mut::<crate::peripherals::sdio::Sdio>()
                    .unwrap().sta_bits();
            }
        }
        panic!("SDIO slot missing");
    };
    let cmd = |mem: &mut FlatMemory, idx: u32, arg: u32| {
        mem.write32(SDIO + 0x08, arg);
        mem.write32(SDIO + 0x0C, 0x40 | idx);
    };
    cmd(&mut mem, 0, 0);
    cmd(&mut mem, 2, 0);
    cmd(&mut mem, 3, 0);
    cmd(&mut mem, 7, 0x01D0_0000);
    // Source pattern: word i = 0xA5000000 + i.
    let mut pat = Vec::with_capacity(512);
    for i in 0..128u32 {
        pat.extend_from_slice(&(0xA500_0000u32.wrapping_add(i)).to_le_bytes());
    }
    mem.load(&pat, SRC);
    // Stage DMA2-stream6-shaped TX transfer (global slot 14, IRQ69 TCIE)
    // BEFORE the data command: the FIFO queue gate defers it.
    let t = crate::system::DmaTransfer {
        direction: crate::system::DmaDir::Write, stream_idx: 14,
        dma_name: "DMA2".to_string(), src: SRC, dst: FIFO, size: 512,
        peri_addr: FIFO, peripheral: true, pinc: false, p_size: 4, d_size: 0,
        pack_mode: 0, src_stride: 0, dst_stride: 0, strided_flags: 0,
        endian_mask: 0, endian_width: 0, exch_mode: 0, src_burst: 0,
        dst_burst: 0, sao: 0, dao: 0, brsao: 0, brdao: 0, block_src: 0,
        nblocks: 0, sinc: false, dinc: false,
        src_secure: true, dst_secure: true, privileged: true,
    };
    crate::system::set_dma_intr_info(14, 69, 1);
    crate::system::set_dma_peri_info(14, FIFO, 128, t.clone());
    sys.queue_dma_transfer(t);
    assert_eq!(sys.pending_dma_count(), 0, "SDIO FIFO TX deferred before CMD arm");
    // Arm CMD24 (DMAEN live, generous DTIMER, DLEN 512).
    mem.write32(SDIO + 0x24, 0xFFFFF);
    mem.write32(SDIO + 0x28, 512);
    mem.write32(SDIO + 0x2C, 0x8);
    cmd(&mut mem, 24, 2);
    // Wire window open: nothing may have completed yet (the CMD store's
    // own service_sync_dma boundary included).
    assert_eq!(sys.p.sdio_fifo_tx_state_at(FIFO), Some(0),
        "TX state holds while the wire window is open");
    assert_eq!(sta_bits(sys) & (1 << 8), 0, "no DATAEND at arm");
    assert_eq!((mem.read32(0xE000_E208) >> 5) & 1, 0, "no DMA TC pend at arm");
    // Long in-step run across the window (~4160 insts at CLKDIV=0/1-bit).
    let done = cpu.run(sys, &mut mem, 100_000);
    assert!(done > 20_000, "spin made progress: done={done}");
    no_fault(&cpu, &mem);
    // TC pended in-step (ISPR2 bit5 = IRQ69) and the transfer is gone
    // from the pending queue (JS must not re-drain it).
    assert_eq!((mem.read32(0xE000_E208) >> 5) & 1, 1, "DMA TC pended in-step at wire window");
    assert_eq!(sys.pending_dma_count(), 0, "Rust drain consumed the TX transfer");
    // DATAEND latched at the same boundary (field read — no STA poll ran).
    assert_ne!(sta_bits(sys) & (1 << 8), 0, "DATAEND latched in-step after TC note");
    // Staged words committed to the card image at DATAEND.
    for slot in &sys.p.peripherals {
        if slot.start == SDIO {
            let mut b = slot.peripheral.borrow_mut();
            let sd = b.as_any_mut().downcast_mut::<crate::peripherals::sdio::Sdio>().unwrap();
            let blk = sd.read_block(2);
            assert_eq!(&blk[0..4], &pat[0..4], "card block word0 committed");
            assert_eq!(&blk[508..512], &pat[508..512], "card block word127 committed");
        }
    }
}

// ---- aligndual (§260-adjacent rand923 residual): mandatory word alignment
// for LDRD/STRD + LDREX/STREX (and halfword exclusives) ----
struct AdOut {
    usg: u32,
    bf: u32,
    hf: u32,
    cfsr: u32,
    r0: u32,
    r1: u32,
    r2: u32,
    r3: u32,
    stacked_pc: u32,
    frame_r0: u32,
    frame_r1: u32,
    frame_r2: u32,
    ram: [u8; 8],
}

fn ad_case(insn: [u16; 2], addr: u32, trp: bool) -> AdOut {
    let main = [insn[0], insn[1], 0xE7FE];
    let img = m0_img(&main, 0x0800_0101);
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, (1 << 17) | (1 << 18)); // BUSFAULTENA|USGFAULTENA
    mem.write32(0xE000ED14, if trp { 0x208 } else { 0 }); // CCR UNALIGN_TRP
    // RAM pattern at 0x20001100 (clear of the m0 counters at 0x20001000).
    for (i, b) in [0x00u8, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77].iter().enumerate() {
        mem.write8(0x2000_1100 + i as u32, *b);
    }
    cpu.regs.r[0] = 0xE000_0000;
    cpu.regs.r[1] = 0xA111_1111;
    cpu.regs.r[2] = 0xB222_2222;
    cpu.regs.r[3] = addr;
    cpu.regs.r[15] = 0x0800_0101;
    cpu.run(sys, &mut mem, 40);
    let stacked_pc = if mem.read32(M0_USG_CTR) != 0 {
        mem.read32(0x2000_2000 - 32 + 24) & !1
    } else {
        0
    };
    // Stacked frame regs (handler clobbers live r0/r1 after stacking).
    let frame_r0 = mem.read32(0x2000_2000 - 32);
    let frame_r1 = mem.read32(0x2000_2000 - 32 + 4);
    let frame_r2 = mem.read32(0x2000_2000 - 32 + 8);
    let mut ram = [0u8; 8];
    for i in 0..8 {
        ram[i] = mem.read8(0x2000_1100 + i as u32);
    }
    AdOut {
        usg: mem.read32(M0_USG_CTR),
        bf: mem.read32(M0_BF_CTR),
        hf: mem.read32(M0_HF_CTR),
        cfsr: mem.read32(0xE000ED28),
        r0: cpu.regs.r[0],
        r1: cpu.regs.r[1],
        r2: cpu.regs.r[2],
        r3: cpu.regs.r[3],
        stacked_pc,
        frame_r0,
        frame_r1,
        frame_r2,
        ram,
    }
}

fn ad_assert_usg(o: &AdOut, cell: &str) {
    assert_eq!(o.usg, 1, "{cell}: mandatory alignment must take UsageFault");
    assert_eq!(o.bf, 0, "{cell}: BusFault must not preempt the alignment trap");
    assert_eq!(o.hf, 0, "{cell}: must not escalate to HardFault");
    assert_ne!(o.cfsr & (1 << 24), 0, "{cell}: UFSR.UNALIGNED latched: cfsr={:#x}", o.cfsr);
    assert_eq!(o.stacked_pc, 0x0800_0100, "{cell}: stacked PC is the faulting insn");
}

// Mandatory-alignment law (rsemu v7m exec.rs:4326-4358 `check_alignment(..,
// true)` before read_mem/write_mem; DDI 0403 LDRD/STRD A7.7.49 + LDREX/STREX
// always-fault class): word dual/exclusive accesses fault UNALIGNED at any
// address (mapped RAM, hole, Device aperture) regardless of CCR.UNALIGN_TRP,
// before any register bind/store/writeback. Halfword exclusives fault only
// when odd. Pre-fix ours relied on mem unaligned_deny (mapped + TRP/Device
// gated, deferred): TRP=0 RAM split-completed, hole took BusFault, the
// peripheral aperture completed shifted — all cells below fail-pre verified
// against that behavior (scratch .pw-scratch/aligndual/diag_prefix.log +
// probe_rsemu.log). TB declines these shapes (tb_xlate classify Stop), so
// the interpreter decoder check is the whole path.
const AD_LDRD: [u16; 2] = [0xE9D3, 0x1200];
const AD_STRD: [u16; 2] = [0xE9C3, 0x1200];
const AD_LDREX: [u16; 2] = [0xE853, 0x1F00];
const AD_STREX: [u16; 2] = [0xE843, 0x1000];
const AD_LDREXH: [u16; 2] = [0xE8D3, 0x1F5F];
const AD_STREXH: [u16; 2] = [0xE8C3, 0x1F50];
const AD_RAM_TAIL: [u8; 8] = [0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77];

#[test]
fn aligndual_ldrd_word_align_traps_usg() {
    let _g = lock_boot();
    for (cell, a, trp) in [
        ("LDRD ram2 trp0", 0x2000_1102u32, false),
        ("LDRD ramOdd trp0", 0x2000_1101, false),
        ("LDRD ram2 trp1", 0x2000_1102, true),
        ("LDRD hole2 trp0", 0x2003_0002, false),
        ("LDRD hole2 trp1", 0x2003_0002, true),
        ("LDRD per2 trp0", 0x4002_0012, false),
        ("LDRD per2 trp1", 0x4002_0012, true),
    ] {
        let o = ad_case(AD_LDRD, a, trp);
        ad_assert_usg(&o, cell);
        assert_eq!(o.frame_r1, 0xA111_1111, "{cell}: Rt preserved");
        assert_eq!(o.frame_r2, 0xB222_2222, "{cell}: Rt2 preserved");
        assert_eq!(o.r3, a, "{cell}: base preserved (no writeback)");
    }
}

#[test]
fn aligndual_strd_word_align_traps_usg() {
    let _g = lock_boot();
    for (cell, a, trp) in [
        ("STRD ram2 trp0", 0x2000_1102u32, false),
        ("STRD ramOdd trp0", 0x2000_1101, false),
        ("STRD ram2 trp1", 0x2000_1102, true),
        ("STRD hole2 trp0", 0x2003_0002, false),
        ("STRD per2 trp0", 0x4002_0012, false),
    ] {
        let o = ad_case(AD_STRD, a, trp);
        ad_assert_usg(&o, cell);
        assert_eq!(o.frame_r1, 0xA111_1111, "{cell}: Rt preserved");
        assert_eq!(o.frame_r2, 0xB222_2222, "{cell}: Rt2 preserved");
        assert_eq!(o.ram, AD_RAM_TAIL, "{cell}: no store landed");
    }
}

#[test]
fn aligndual_ldrex_word_align_traps_usg() {
    let _g = lock_boot();
    for (cell, a, trp) in [
        ("LDREX ram2 trp0", 0x2000_1102u32, false),
        ("LDREX ramOdd trp0", 0x2000_1101, false),
        ("LDREX hole2 trp0", 0x2003_0002, false),
        ("LDREX hole2 trp1", 0x2003_0002, true),
        ("LDREX per2 trp0", 0x4002_0012, false),
    ] {
        let o = ad_case(AD_LDREX, a, trp);
        ad_assert_usg(&o, cell);
        assert_eq!(o.frame_r1, 0xA111_1111, "{cell}: Rt preserved");
    }
}

#[test]
fn aligndual_strex_word_align_traps_usg() {
    let _g = lock_boot();
    for (cell, a, trp) in [
        ("STREX ram2 trp0", 0x2000_1102u32, false),
        ("STREX ramOdd trp0", 0x2000_1101, false),
        ("STREX ram2 trp1", 0x2000_1102, true),
        ("STREX hole2 trp0", 0x2003_0002, false),
        ("STREX per2 trp0", 0x4002_0012, false),
    ] {
        let o = ad_case(AD_STREX, a, trp);
        ad_assert_usg(&o, cell);
        assert_eq!(o.frame_r0, 0xE000_0000, "{cell}: Rd status preserved (no success write)");
        assert_eq!(o.ram, AD_RAM_TAIL, "{cell}: no store landed");
    }
}

#[test]
fn aligndual_excl_half_align_traps_usg() {
    let _g = lock_boot();
    for (cell, insn, a, trp) in [
        ("LDREXH ramOdd trp0", AD_LDREXH, 0x2000_1101u32, false),
        ("LDREXH ramOdd trp1", AD_LDREXH, 0x2000_1101, true),
        ("LDREXH holeOdd trp0", AD_LDREXH, 0x2003_0001, false),
        ("STREXH ramOdd trp0", AD_STREXH, 0x2000_1101, false),
        ("STREXH ramOdd trp1", AD_STREXH, 0x2000_1101, true),
        ("STREXH holeOdd trp0", AD_STREXH, 0x2003_0001, false),
    ] {
        let o = ad_case(insn, a, trp);
        ad_assert_usg(&o, cell);
        assert_eq!(o.frame_r1, 0xA111_1111, "{cell}: Rt preserved");
        assert_eq!(o.frame_r0, 0xE000_0000, "{cell}: Rd preserved");
        assert_eq!(o.ram, AD_RAM_TAIL, "{cell}: no store landed");
    }
}

#[test]
fn aligndual_aligned_controls_complete() {
    let _g = lock_boot();
    let o = ad_case(AD_LDRD, 0x2000_1100, false);
    assert_eq!((o.usg, o.bf), (0, 0), "LDRD aligned: no fault");
    assert_eq!(o.r1, 0x3322_1100, "LDRD aligned Rt");
    assert_eq!(o.r2, 0x7766_5544, "LDRD aligned Rt2");
    let o = ad_case(AD_STRD, 0x2000_1100, false);
    assert_eq!((o.usg, o.bf), (0, 0), "STRD aligned: no fault");
    assert_eq!(o.ram, [0x11, 0x11, 0x11, 0xA1, 0x22, 0x22, 0x22, 0xB2], "STRD aligned stores");
    let o = ad_case(AD_LDREX, 0x2000_1100, false);
    assert_eq!((o.usg, o.bf), (0, 0), "LDREX aligned: no fault");
    assert_eq!(o.r1, 0x3322_1100, "LDREX aligned Rt");
    let o = ad_case(AD_STREX, 0x2000_1100, false);
    assert_eq!((o.usg, o.bf), (0, 0), "STREX aligned: no fault");
    assert_eq!(o.r0, 0, "STREX aligned Rd success (single-thread model)");
    assert_eq!(o.ram[..4], [0x11, 0x11, 0x11, 0xA1], "STREX aligned store");
    let o = ad_case(AD_LDREXH, 0x2000_1100, false);
    assert_eq!((o.usg, o.bf), (0, 0), "LDREXH aligned: no fault");
    assert_eq!(o.r1, 0x1100, "LDREXH aligned Rt");
    let o = ad_case(AD_LDREXH, 0x2000_1102, false);
    assert_eq!((o.usg, o.bf), (0, 0), "LDREXH 2mod4 is half-aligned: no fault");
    assert_eq!(o.r1, 0x3322, "LDREXH 2mod4 Rt");
    let o = ad_case(AD_STREXH, 0x2000_1100, false);
    assert_eq!((o.usg, o.bf), (0, 0), "STREXH aligned: no fault");
    assert_eq!(o.r0, 0, "STREXH aligned Rd success");
    assert_eq!(o.ram[..2], [0x11, 0x11], "STREXH aligned store");
}

// ---- SP[1:0] RAZ/WI (DDI0403E B1: "Armv7-M implementations treat SP
// bits[1:0] as RAZ/WI"; A5.1.3: "Reading bits[1:0] returns zero") ----
// PX4 FMUv6C/FMUv3 link their initial SP with [1:0]=2 (0x24010B52 /
// 0x20008572) and their bootloader does `msr msp, stacktop` verbatim —
// on silicon the banked SP drops [1:0], so the boot PUSH/LDRD stack
// traffic is word-aligned. A model preserving [1:0] faults the first
// mandatory-aligned LDRD [sp] (PX4 boot census: CFSR UNALIGNED at
// 0x80238CE, SP mod4=2 from the vector, CCR.UNALIGN_TRP=0; §264 made
// the LDRD check mandatory so this became a boot fault). Same shape
// in Crazyflie cf2: production `_estack = 0x2001FFFF` (Bitcraze
// DEF_CLOAD.ld), bootloader `__set_MSP` verbatim — §266 ruling.)
#[test]
fn sp_low_bits_raz_wi_reset_msr_and_ldrd_stack() {
    let _g = lock_boot();
    // Reset load: vector SP 0x20001002 -> banked/visible 0x20001000.
    let r = super::regs::Regs::new(0x2000_1002, 0x0800_0101);
    assert_eq!(r.r[13], 0x2000_1000, "reset SP[1:0] RAZ");
    assert_eq!(r.msp, 0x2000_1000, "reset MSP[1:0] RAZ");
    // Guest shape: SP from vector 0x20002002; movs r3,#0x42; push {r3,lr};
    // ldrd r0,r1,[sp]; b . -- must complete fault-free on the masked SP
    // (pre-fix: mandatory LDRD alignment traps UNALIGNED at [sp]).
    let main: [u16; 5] = [0x2342, 0xB508, 0xE9DD, 0x0100, 0xE7FE];
    let mut img = m0_img(&main, 0x0800_0101);
    img[0..4].copy_from_slice(&0x2000_2002u32.to_le_bytes());
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    cpu.deliver_irqs = true;
    mem.write32(0xE000ED24, (1 << 17) | (1 << 18)); // BUSFAULTENA|USGFAULTENA
    assert_eq!(cpu.regs.r[13], 0x2000_2000, "boot SP masked before first insn");
    cpu.run(sys, &mut mem, 40);
    assert_eq!(mem.read32(M0_USG_CTR), 0, "LDRD [sp] on masked SP must not UsageFault");
    assert_eq!(mem.read32(M0_HF_CTR), 0, "no HardFault escalation");
    assert_eq!(cpu.regs.r[0], 0x42, "LDRD Rt = pushed r3");
    assert_eq!(cpu.regs.r[1], 0xFFFF_FFFD, "LDRD Rt2 = pushed LR (reset value)");
    assert_eq!(cpu.regs.r[13], 0x2000_1FF8, "SP after push on masked base");
    // MSR choke: write_psp/write_msp drop [1:0] too.
    cpu.write_psp(0x2000_1003);
    assert_eq!(cpu.regs.psp, 0x2000_1000, "MSR PSP[1:0] RAZ (bank)");
    cpu.write_msp(0x2000_1001);
    assert_eq!(cpu.regs.msp, 0x2000_1000, "MSR MSP[1:0] RAZ (bank)");
}

// ---- invstate (FMUv3 §267) discriminator pins ----
// NuttX common-handler shape (scratch .pw-scratch/invstate/repro_nuttx.s):
// PSP thread -> push{lr}; svc #0; pop{pc} trampoline; handler reserves the
// 64B s16 area + ctx block, callee returns the same ctx, restore MSRs the
// bank by EXC_RETURN bit2 and bx lr. Variants: FP-use (vmov) x FPCCR
// (0 / ASPEN / ASPEN|LSPEN). Asserts per iteration at the loop head:
// thread mode, SPSEL, PSP bank exact, no fault (pop{pc} to an even slot
// would INVSTATE). PSP top 0x20003000; IRQ stack top 0x200023d0.
fn invstate_image(with_fp: bool) -> Vec<u8> {
    let mut code: [u16; 82] = [
        0x4824, 0xF44F, 0x0170, 0x6001, 0x4823, 0xF380, 0x8809, 0x2002, 0xF380, 0x8814, 0xF3BF, 0x8F6F,
        0x2100, 0xEE00, 0x1A10, 0x2307, 0xF000, 0xF805, 0x491D, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xB500,
        0x2002, 0x4619, 0xDF00, 0xBD00, 0xF3EF, 0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF, 0x8109, 0x468D,
        0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311, 0xF01E, 0x0F10, 0xBF0C, 0xED2D, 0x8A10, 0xB090, 0xE92D,
        0x4FFC, 0x4669, 0xF8DF, 0xD038, 0xF000, 0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10, 0xBF0C, 0xECB0,
        0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C, 0xF380, 0x8808, 0xF380, 0x8809, 0xF383, 0x8811, 0x4770,
        0x4608, 0x4770, 0xED88, 0xE000, 0x3000, 0x2000, 0x1000, 0x2000, 0x23D0, 0x2000,
    ];
    if !with_fp {
        code[13] = 0xBF00; // vmov s0,r1 -> nop
        code[14] = 0xBF00;
    }
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101); // reset -> _start
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000139); // all -> common_handler|1
    }
    w32(&mut img, 11 * 4, 0x08000139); // SVC -> common_handler
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    img
}

fn invstate_run(with_fp: bool, fpccr: u32, tag: &str) {
    let (mut cpu, mut mem) = boot(&invstate_image(with_fp));
    let sys = crate::sys();
    mem.write32(0xE000EF34, fpccr);
    cpu.deliver_irqs = true;
    let mut seen = 0u32;
    for _step in 0..200_000 {
        cpu.run(sys, &mut mem, 1);
        let cnt = mem.read32(0x20001000);
        if cnt > seen && (cpu.regs.r[15] & !1) == 0x0800_0120 {
            seen = cnt;
            assert_eq!(cpu.ipsr, 0, "{tag}: thread at iter {seen}");
            assert_eq!(
                cpu.read_psp(),
                0x2000_3000,
                "{tag}: PSP bank drift iter {seen} (psp {:#010x})",
                cpu.read_psp()
            );
            assert_eq!(cpu.regs.control & 2, 2, "{tag}: SPSEL iter {seen}");
            assert_eq!(cpu.regs.r[13], 0x2000_3000, "{tag}: live SP iter {seen}");
            if seen >= 50 {
                break;
            }
        }
        if cpu.fault.is_some() {
            break;
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen, 50, "{tag}: completed 50 trampoline cycles (seen {seen})");
}

#[test]
fn invstate_nuttx_handler_shape_balance() {
    let _g = lock_boot();
    invstate_run(false, 0, "nofp/fpccr0");
    invstate_run(false, 0xC000_0000, "nofp/lazy");
    invstate_run(true, 0, "fp/fpccr0");
    invstate_run(true, 0x8000_0000, "fp/eager-aspen");
    invstate_run(true, 0xC000_0000, "fp/lazy");
}

// Two-task ping-pong through the same NuttX-shape handler: callee toggles
// A<->B contexts (scratch .pw-scratch/invstate/repro_sw.s). B's initial
// context is harness-crafted (basic frame PC=Bloop, ctx lr=FD) exactly as
// a guest up_initial_state would lay it out. A loop head 0x08000120 (PSP
// 0x20003000), B loop head 0x0800012E (PSP 0x20004000).
fn invstate_sw_run(fpccr: u32, tag: &str) {
    let code: [u16; 114] = [
        0x4830, 0xF44F, 0x0170, 0x6001, 0x482F, 0xF380, 0x8809, 0x2002, 0xF380, 0x8814, 0xF3BF, 0x8F6F,
        0x2100, 0xEE00, 0x1A10, 0x2307, 0xF000, 0xF80C, 0x4929, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xF000,
        0xF805, 0x4927, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xB500, 0x2002, 0x4619, 0xDF00, 0xBD00, 0xF3EF,
        0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF, 0x8109, 0x468D, 0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311,
        0xF01E, 0x0F10, 0xBF0C, 0xED2D, 0x8A10, 0xB090, 0xE92D, 0x4FFC, 0x4669, 0xF8DF, 0xD060, 0xF000,
        0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10, 0xBF0C, 0xECB0, 0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C,
        0xF380, 0x8808, 0xF380, 0x8809, 0xF383, 0x8811, 0x4770, 0x4B0E, 0x681A, 0x2A00, 0xD006, 0x4C0D,
        0x6021, 0x2200, 0x601A, 0x4C0C, 0x6820, 0x4770, 0x4C0A, 0x6021, 0x2201, 0x601A, 0x4C07, 0x6820,
        0x4770, 0x0000, 0xED88, 0xE000, 0x3000, 0x2000, 0x1000, 0x2000, 0x1010, 0x2000, 0x23D0, 0x2000,
        0x100C, 0x2000, 0x1004, 0x2000, 0x1008, 0x2000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000149); // all -> common_handler|1
    }
    w32(&mut img, 11 * 4, 0x08000149);
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    mem.write32(0xE000EF34, fpccr);
    cpu.deliver_irqs = true;
    // Craft task B initial context (top 0x20004000, basic frame at -32).
    let btop = 0x2000_4000u32;
    let bframe = btop - 32;
    mem.write32(bframe + 20, 0x0800_012F); // LR slot (odd)
    mem.write32(bframe + 24, 0x0800_012E); // PC slot = Bloop
    mem.write32(bframe + 28, 0x0100_0000); // xPSR (no pad bit)
    let bctx = bframe - 108;
    mem.write32(bctx, bframe + 0x68);
    mem.write32(bctx + 40, 0xFFFF_FFFD); // ctx lr = EXC_RETURN PSP basic
    mem.write32(0x2000_1004, bctx); // slotB
    mem.write32(0x2000_1008, 0); // slotA (saved on first switch-out)
    mem.write32(0x2000_100C, 0); // cur = A
    let mut seen_a = 0u32;
    let mut seen_b = 0u32;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            break;
        }
        let pc = cpu.regs.r[15] & !1;
        let ca = mem.read32(0x20001000);
        let cb = mem.read32(0x20001010);
        if ca > seen_a && pc == 0x0800_0120 {
            seen_a = ca;
            assert_eq!(cpu.ipsr, 0, "{tag}: A thread iter {seen_a}");
            assert_eq!(cpu.read_psp(), 0x2000_3000, "{tag}: A PSP drift iter {seen_a} ({:#010x})", cpu.read_psp());
            assert_eq!(cpu.regs.r[13], 0x2000_3000, "{tag}: A live SP iter {seen_a}");
        }
        if cb > seen_b && pc == 0x0800_012E {
            seen_b = cb;
            assert_eq!(cpu.ipsr, 0, "{tag}: B thread iter {seen_b}");
            assert_eq!(cpu.read_psp(), 0x2000_4000, "{tag}: B PSP drift iter {seen_b} ({:#010x})", cpu.read_psp());
            assert_eq!(cpu.regs.r[13], 0x2000_4000, "{tag}: B live SP iter {seen_b}");
        }
        if seen_a >= 25 && seen_b >= 25 {
            break;
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen_a, 25, "{tag}: A completed 25 cycles (seen {seen_a}, B {seen_b})");
    assert_eq!(seen_b, 25, "{tag}: B completed 25 cycles (seen {seen_b}, A {seen_a})");
}

#[test]
fn invstate_nuttx_two_task_switch_balance() {
    let _g = lock_boot();
    invstate_sw_run(0, "sw/fpccr0");
    invstate_sw_run(0x8000_0000, "sw/eager-aspen");
    invstate_sw_run(0xC000_0000, "sw/lazy");
}

// Nested leg: callee pends SysTick (higher prio than SVC) inside the SVC
// handler -> nested common-handler entry + F1 return before the outer
// restore (scratch .pw-scratch/invstate/repro_nest.s).
fn invstate_nest_run(fpccr: u32, tag: &str) {
    let code: [u16; 100] = [
        0x482B, 0xF44F, 0x0170, 0x6001, 0x482A, 0xF380, 0x8809, 0x2002, 0xF380, 0x8814, 0xF3BF, 0x8F6F,
        0x2100, 0xEE00, 0x1A10, 0x2307, 0xF000, 0xF805, 0x4924, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xB500,
        0x2002, 0x4619, 0xDF00, 0xBD00, 0xF3EF, 0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF, 0x8109, 0x468D,
        0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311, 0xF01E, 0x0F10, 0xBF0C, 0xED2D, 0x8A10, 0xB090, 0xE92D,
        0x4FFC, 0x4669, 0xF8DF, 0xD054, 0xF000, 0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10, 0xBF0C, 0xECB0,
        0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C, 0xF380, 0x8808, 0xF380, 0x8809, 0xF383, 0x8811, 0x4770,
        0x4B0B, 0x681A, 0x2A00, 0xD106, 0x2201, 0x601A, 0x4C09, 0xF04F, 0x6280, 0x6022, 0x4B06, 0x2200,
        0x601A, 0x4608, 0x4770, 0x0000, 0xED88, 0xE000, 0x3000, 0x2000, 0x1000, 0x2000, 0x23D0, 0x2000,
        0x1014, 0x2000, 0xED04, 0xE000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000139);
    }
    w32(&mut img, 11 * 4, 0x08000139); // SVC
    w32(&mut img, 15 * 4, 0x08000139); // SysTick -> same handler
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    mem.write32(0xE000EF34, fpccr);
    mem.write32(0xE000ED1C, 0x2000_0000); // SHPR2: SVC prio 0x20
    mem.write32(0xE000ED20, 0x1000_0000); // SHPR3: SysTick prio 0x10 (preempts)
    cpu.deliver_irqs = true;
    let mut seen = 0u32;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            break;
        }
        let cnt = mem.read32(0x20001000);
        if cnt > seen && (cpu.regs.r[15] & !1) == 0x0800_0120 {
            seen = cnt;
            assert_eq!(cpu.ipsr, 0, "{tag}: thread iter {seen}");
            assert_eq!(cpu.read_psp(), 0x2000_3000, "{tag}: PSP drift iter {seen} ({:#010x})", cpu.read_psp());
            assert_eq!(cpu.regs.r[13], 0x2000_3000, "{tag}: live SP iter {seen}");
            assert_eq!(cpu.regs.control & 2, 2, "{tag}: SPSEL iter {seen}");
            if seen >= 50 {
                break;
            }
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen, 50, "{tag}: completed 50 nested cycles (seen {seen})");
}

#[test]
fn invstate_nuttx_nested_systick_balance() {
    let _g = lock_boot();
    invstate_nest_run(0, "nest/fpccr0");
    invstate_nest_run(0x8000_0000, "nest/eager-aspen");
    invstate_nest_run(0xC000_0000, "nest/lazy");
}

// Mixed-flavor ping-pong (scratch .pw-scratch/invstate/repro_mix.s): task A
// is an MSP-flavor thread (SPSEL=0, F9 entries), task B PSP-flavor (FD).
// FMUv3's nsh_main enters its fatal svc with LR=F9 in the model (probe4),
// i.e. the A flavor, while other tasks are FD.
fn invstate_mix_run(fpccr: u32, tag: &str) {
    let code: [u16; 108] = [
        0x482D, 0xF44F, 0x0170, 0x6001, 0x482C, 0xF380, 0x8808, 0x2100, 0xEE00, 0x1A10, 0x2307, 0xF000,
        0xF80C, 0x4929, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xF000, 0xF805, 0x4926, 0x680A, 0x3201, 0x600A,
        0xE7F8, 0xB500, 0x2002, 0x4619, 0xDF00, 0xBD00, 0xF3EF, 0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF,
        0x8109, 0x468D, 0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311, 0xF01E, 0x0F10, 0xBF0C, 0xED2D, 0x8A10,
        0xB090, 0xE92D, 0x4FFC, 0x4669, 0xF8DF, 0xD05C, 0xF000, 0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10,
        0xBF0C, 0xECB0, 0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C, 0xF380, 0x8808, 0xF380, 0x8809, 0xF383,
        0x8811, 0x4770, 0x4B0D, 0x681A, 0x2A00, 0xD006, 0x4C0C, 0x6021, 0x2200, 0x601A, 0x4C0B, 0x6820,
        0x4770, 0x4C0A, 0x6021, 0x2201, 0x601A, 0x4C07, 0x6820, 0x4770, 0xED88, 0xE000, 0x3000, 0x2000,
        0x1000, 0x2000, 0x1010, 0x2000, 0x23D0, 0x2000, 0x100C, 0x2000, 0x1004, 0x2000, 0x1008, 0x2000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x0800013F);
    }
    w32(&mut img, 11 * 4, 0x0800013F);
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    mem.write32(0xE000EF34, fpccr);
    cpu.deliver_irqs = true;
    let btop = 0x2000_4000u32;
    let bframe = btop - 32;
    mem.write32(bframe + 20, 0x0800_0125);
    mem.write32(bframe + 24, 0x0800_0124); // PC = Bloop
    mem.write32(bframe + 28, 0x0100_0000);
    let bctx = bframe - 108;
    mem.write32(bctx, bframe + 0x68);
    mem.write32(bctx + 40, 0xFFFF_FFFD);
    mem.write32(0x2000_1004, bctx);
    mem.write32(0x2000_1008, 0);
    mem.write32(0x2000_100C, 0);
    let mut seen_a = 0u32;
    let mut seen_b = 0u32;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            break;
        }
        let pc = cpu.regs.r[15] & !1;
        let ca = mem.read32(0x20001000);
        let cb = mem.read32(0x20001010);
        if ca > seen_a && pc == 0x0800_0116 {
            seen_a = ca;
            assert_eq!(cpu.ipsr, 0, "{tag}: A thread iter {seen_a}");
            assert_eq!(cpu.read_msp(), 0x2000_3000, "{tag}: A MSP drift iter {seen_a} ({:#010x})", cpu.read_msp());
            assert_eq!(cpu.regs.r[13], 0x2000_3000, "{tag}: A live SP iter {seen_a}");
            assert_eq!(cpu.regs.control & 2, 0, "{tag}: A SPSEL=0 iter {seen_a}");
        }
        if cb > seen_b && pc == 0x0800_0124 {
            seen_b = cb;
            assert_eq!(cpu.ipsr, 0, "{tag}: B thread iter {seen_b}");
            assert_eq!(cpu.read_psp(), 0x2000_4000, "{tag}: B PSP drift iter {seen_b} ({:#010x})", cpu.read_psp());
            assert_eq!(cpu.regs.r[13], 0x2000_4000, "{tag}: B live SP iter {seen_b}");
        }
        if seen_a >= 25 && seen_b >= 25 {
            break;
        }
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen_a, 25, "{tag}: A completed 25 cycles (seen {seen_a}, B {seen_b})");
    assert_eq!(seen_b, 25, "{tag}: B completed 25 cycles (seen {seen_b}, A {seen_a})");
}

#[test]
fn invstate_nuttx_mixed_flavor_switch_balance() {
    let _g = lock_boot();
    invstate_mix_run(0, "mix/fpccr0");
    invstate_mix_run(0x8000_0000, "mix/eager-aspen");
    invstate_mix_run(0xC000_0000, "mix/lazy");
}

// Tail-chain leg: callee masks SysTick (BASEPRI) + pends it; the handler's
// own basepri restore unmasks right before bx lr, so the return tail-chains
// into the SysTick common handler over the SVC frame (scratch repro_tail.s).
fn invstate_tail_run(fpccr: u32, tag: &str) {
    let code: [u16; 102] = [
        0x482C, 0xF44F, 0x0170, 0x6001, 0x482B, 0xF380, 0x8809, 0x2002, 0xF380, 0x8814, 0xF3BF, 0x8F6F,
        0x2100, 0xEE00, 0x1A10, 0x2307, 0xF000, 0xF805, 0x4925, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xB500,
        0x2002, 0x4619, 0xDF00, 0xBD00, 0xF3EF, 0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF, 0x8109, 0x468D,
        0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311, 0xF01E, 0x0F10, 0xBF0C, 0xED2D, 0x8A10, 0xB090, 0xE92D,
        0x4FFC, 0x4669, 0xF8DF, 0xD058, 0xF000, 0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10, 0xBF0C, 0xECB0,
        0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C, 0xF380, 0x8808, 0xF380, 0x8809, 0xF383, 0x8811, 0x4770,
        0x4B0C, 0x681A, 0x2A00, 0xD109, 0x2201, 0x601A, 0x2210, 0xF382, 0x8811, 0x4C09, 0xF04F, 0x6280,
        0x6022, 0xE001, 0x2200, 0x601A, 0x4608, 0x4770, 0xED88, 0xE000, 0x3000, 0x2000, 0x1000, 0x2000,
        0x23D0, 0x2000, 0x1014, 0x2000, 0xED04, 0xE000,
    ];
    let mut img = vec![0u8; 0x200];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000139);
    }
    w32(&mut img, 11 * 4, 0x08000139);
    w32(&mut img, 15 * 4, 0x08000139);
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    mem.write32(0xE000EF34, fpccr);
    mem.write32(0xE000ED20, 0xF000_0000); // SHPR3: SysTick prio 0xF0
    cpu.deliver_irqs = true;
    let mut seen = 0u32;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            break;
        }
        let cnt = mem.read32(0x20001000);
        if cnt > seen && (cpu.regs.r[15] & !1) == 0x0800_0120 {
            seen = cnt;
            assert_eq!(cpu.ipsr, 0, "{tag}: thread iter {seen}");
            assert_eq!(cpu.read_psp(), 0x2000_3000, "{tag}: PSP drift iter {seen} ({:#010x})", cpu.read_psp());
            assert_eq!(cpu.regs.r[13], 0x2000_3000, "{tag}: live SP iter {seen}");
            assert_eq!(cpu.regs.control & 2, 2, "{tag}: SPSEL iter {seen}");
            if seen >= 50 {
                break;
            }
        }
    }
    if seen < 50 {
        eprintln!(
            "{tag}: stall/fault pc={:#010x} ipsr={} sp={:#010x} psp={:#010x} msp={:#010x} lr={:#010x} fault={:?} cnt={}",
            cpu.regs.r[15], cpu.ipsr, cpu.regs.r[13], cpu.read_psp(), cpu.read_msp(), cpu.regs.r[14],
            cpu.fault, mem.read32(0x20001000)
        );
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen, 50, "{tag}: completed 50 tail-chain cycles (seen {seen})");
}

#[test]
fn invstate_nuttx_tailchain_balance() {
    let _g = lock_boot();
    invstate_tail_run(0, "tail/fpccr0");
    invstate_tail_run(0x8000_0000, "tail/eager-aspen");
    invstate_tail_run(0xC000_0000, "tail/lazy");
}

// Combo leg: SVC switch A->B with a BASEPRI-masked SysTick pend, so the SVC
// handler's bx lr tail-chains into the tick handler, which switches back
// B->A over the still-stacked SVC frame (scratch repro_combo.s).
fn invstate_combo_run(fpccr: u32, tag: &str) {
    let code: [u16; 156] = [
        0x4843, 0xF44F, 0x0170, 0x6001, 0x4842, 0xF380, 0x8809, 0x2002, 0xF380, 0x8814, 0xF3BF, 0x8F6F,
        0x2100, 0xEE00, 0x1A10, 0x2307, 0xF000, 0xF80C, 0x493C, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xF000,
        0xF805, 0x493A, 0x680A, 0x3201, 0x600A, 0xE7F8, 0xB500, 0x2002, 0x4619, 0xDF00, 0xBD00, 0xF3EF,
        0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF, 0x8109, 0x468D, 0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311,
        0xF01E, 0x0F10, 0xBF0C, 0xED2D, 0x8A10, 0xB090, 0xE92D, 0x4FFC, 0x4669, 0xF8DF, 0xD0AC, 0xF000,
        0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10, 0xBF0C, 0xECB0, 0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C,
        0xF380, 0x8808, 0xF380, 0x8809, 0xF383, 0x8811, 0x4770, 0xF3EF, 0x8305, 0x2B0B, 0xD118, 0x4B1F,
        0x681A, 0x2A00, 0xD006, 0x4C1E, 0x6021, 0x2200, 0x601A, 0x4C1D, 0x6820, 0xE005, 0x4C1B, 0x6021,
        0x2201, 0x601A, 0x4C18, 0x6820, 0x2210, 0xF382, 0x8811, 0x4C18, 0xF04F, 0x6280, 0x6022, 0x4770,
        0x4B16, 0x681A, 0x2A00, 0xD103, 0x2201, 0x601A, 0x4608, 0x4770, 0x2200, 0x601A, 0x4B0D, 0x681A,
        0x2A00, 0xD006, 0x4C0C, 0x6021, 0x2200, 0x601A, 0x4C0B, 0x6820, 0x4770, 0x4C0A, 0x6021, 0x2201,
        0x601A, 0x4C07, 0x6820, 0x4770, 0xED88, 0xE000, 0x3000, 0x2000, 0x1000, 0x2000, 0x1010, 0x2000,
        0x23D0, 0x2000, 0x100C, 0x2000, 0x1004, 0x2000, 0x1008, 0x2000, 0xED04, 0xE000, 0x1018, 0x2000,
    ];
    let mut img = vec![0u8; 0x300];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    w32(&mut img, 0x00, 0x20002000);
    w32(&mut img, 0x04, 0x08000101);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, 0x08000147);
    }
    w32(&mut img, 11 * 4, 0x08000147);
    w32(&mut img, 15 * 4, 0x08000147);
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x100 + i * 2, *w);
    }
    let (mut cpu, mut mem) = boot(&img);
    let sys = crate::sys();
    mem.write32(0xE000EF34, fpccr);
    mem.write32(0xE000ED20, 0xF000_0000);
    cpu.deliver_irqs = true;
    let btop = 0x2000_4000u32;
    let bframe = btop - 32;
    mem.write32(bframe + 20, 0x0800_012F);
    mem.write32(bframe + 24, 0x0800_012E);
    mem.write32(bframe + 28, 0x0100_0000);
    let bctx = bframe - 108;
    mem.write32(bctx, bframe + 0x68);
    mem.write32(bctx + 40, 0xFFFF_FFFD);
    mem.write32(0x2000_1004, bctx);
    mem.write32(0x2000_1008, 0);
    mem.write32(0x2000_100C, 0);
    let mut seen_a = 0u32;
    let mut seen_b = 0u32;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        if cpu.fault.is_some() {
            break;
        }
        let pc = cpu.regs.r[15] & !1;
        let ca = mem.read32(0x20001000);
        let cb = mem.read32(0x20001010);
        if ca > seen_a && pc == 0x0800_0120 {
            seen_a = ca;
            assert_eq!(cpu.ipsr, 0, "{tag}: A thread iter {seen_a}");
            assert_eq!(cpu.read_psp(), 0x2000_3000, "{tag}: A PSP drift iter {seen_a} ({:#010x})", cpu.read_psp());
            assert_eq!(cpu.regs.r[13], 0x2000_3000, "{tag}: A live SP iter {seen_a}");
        }
        if cb > seen_b && pc == 0x0800_012E {
            seen_b = cb;
            assert_eq!(cpu.ipsr, 0, "{tag}: B thread iter {seen_b}");
            assert_eq!(cpu.read_psp(), 0x2000_4000, "{tag}: B PSP drift iter {seen_b} ({:#010x})", cpu.read_psp());
            assert_eq!(cpu.regs.r[13], 0x2000_4000, "{tag}: B live SP iter {seen_b}");
        }
        if seen_a >= 25 && seen_b >= 25 {
            break;
        }
    }
    if seen_a < 25 || seen_b < 25 {
        eprintln!(
            "{tag}: stall/fault pc={:#010x} ipsr={} sp={:#010x} psp={:#010x} msp={:#010x} lr={:#010x} fault={:?} ca={} cb={}",
            cpu.regs.r[15], cpu.ipsr, cpu.regs.r[13], cpu.read_psp(), cpu.read_msp(), cpu.regs.r[14],
            cpu.fault, mem.read32(0x20001000), mem.read32(0x20001010)
        );
    }
    no_fault(&cpu, &mem);
    assert_eq!(seen_a, 25, "{tag}: A completed 25 cycles (seen {seen_a}, B {seen_b})");
    assert_eq!(seen_b, 25, "{tag}: B completed 25 cycles (seen {seen_b}, A {seen_a})");
}

// FMUv3 fine-cadence census pin (fwhunt12 lane D): nested-B-in-A with B's
// return tail-chaining C, C's F1 return resuming A's continuation
// (scratch .pw-scratch/fmu3fine/repro_nestchain.S, NuttX common-handler
// clone). Variant A pends B with A's stack deep (SysTick worker nested
// take); variant B pends B shallow (A's SP near IRQ-stack top), where the
// chained C handler's stack descent overwrites B's frame pc slot - the
// FMUv3 cad2000 fatal shape (pc slot 0x0c, slide to 0). A must resume
// exactly every cycle; B must not complete its first cycle (guest stack
// overwrite, silicon-identical given the same take SP).
const NESTCHAIN_CODE_A: &[u16] = &[
        0x4848, 0xF44F, 0x0170, 0x6001, 0x2100, 0xEE00, 0x1A10, 0xE7FF,
        0x4845, 0x6801, 0x3101, 0x6001, 0x4844, 0xF04F, 0x6180, 0x6001,
        0xE7F6, 0xF3EF, 0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF, 0x8109,
        0x468D, 0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311, 0xF01E, 0x0F10,
        0xBF0C, 0xED2D, 0x8A10, 0xB090, 0xE92D, 0x4FFC, 0x4669, 0xF8DF,
        0xD0E0, 0xF000, 0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10, 0xBF0C,
        0xECB0, 0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C, 0xF380, 0x8808,
        0xF380, 0x8809, 0xF383, 0x8811, 0x4770, 0xB510, 0x460C, 0xF3EF,
        0x8305, 0x2B0F, 0xD004, 0x2B41, 0xD017, 0x2B55, 0xD01D, 0xE022,
        0x4B28, 0x681A, 0x3201, 0x601A, 0xE92D, 0x0FE0, 0xB090, 0x4B26,
        0x2220, 0x0312, 0x601A, 0xF000, 0xF818, 0xB010, 0xE8BD, 0x0FE0,
        0x4B22, 0x681A, 0x3201, 0x601A, 0xE00D, 0x4B21, 0x681A, 0x3201,
        0x601A, 0x4B20, 0x2220, 0x601A, 0xE005, 0x4B1F, 0x681A, 0x3201,
        0x601A, 0xF000, 0xF814, 0x4620, 0xBD10, 0xE92D, 0x4FF0, 0xB088,
        0xF24A, 0x101A, 0xF2CA, 0x101A, 0xE9CD, 0x0000, 0xE9CD, 0x0002,
        0xE9CD, 0x0004, 0xE9CD, 0x0006, 0xB008, 0xE8BD, 0x8FF0, 0xE92D,
        0x4FF0, 0xB088, 0xF24C, 0x101C, 0xF2CC, 0x101C, 0xE9CD, 0x0000,
        0xE9CD, 0x0002, 0xE9CD, 0x0004, 0xE9CD, 0x0006, 0xB008, 0xE8BD,
        0x8FF0, 0x0000, 0xED88, 0xE000, 0x100C, 0x2000, 0xED04, 0xE000,
        0x23D0, 0x2000, 0x1000, 0x2000, 0xE204, 0xE000, 0x1010, 0x2000,
        0x1004, 0x2000, 0xE208, 0xE000, 0x1008, 0x2000,
];
const NESTCHAIN_CODE_B: &[u16] = &[
        0x485F, 0xF44F, 0x0170, 0x6001, 0x2100, 0xEE00, 0x1A10, 0xE7FF,
        0x485C, 0x6801, 0x3101, 0x6001, 0x485B, 0xF04F, 0x6180, 0x6001,
        0xE7F6, 0xF3EF, 0x8005, 0xF01E, 0x0F04, 0xD002, 0xF3EF, 0x8109,
        0x468D, 0x466A, 0xF102, 0x0268, 0xF3EF, 0x8311, 0xF01E, 0x0F10,
        0xBF0C, 0xED2D, 0x8A10, 0xB090, 0xE92D, 0x4FFC, 0x4669, 0xF8DF,
        0xD13C, 0xF000, 0xF812, 0xE8B0, 0x4FFC, 0xF01E, 0x0F10, 0xBF0C,
        0xECB0, 0x8A10, 0x3040, 0xF01E, 0x0F04, 0xBF0C, 0xF380, 0x8808,
        0xF380, 0x8809, 0xF383, 0x8811, 0x4770, 0xB510, 0x460C, 0xF3EF,
        0x8305, 0x2B0F, 0xD004, 0x2B41, 0xD017, 0x2B55, 0xD01D, 0xE022,
        0x4B3F, 0x681A, 0x3201, 0x601A, 0x4B3E, 0x2220, 0x0312, 0x601A,
        0xE92D, 0x0FE0, 0xB090, 0xF000, 0xF818, 0xB010, 0xE8BD, 0x0FE0,
        0x4B39, 0x681A, 0x3201, 0x601A, 0xE00D, 0x4B38, 0x681A, 0x3201,
        0x601A, 0x4B37, 0x2220, 0x601A, 0xE005, 0x4B36, 0x681A, 0x3201,
        0x601A, 0xF000, 0xF814, 0x4620, 0xBD10, 0xE92D, 0x4FF0, 0xB088,
        0xF24A, 0x101A, 0xF2CA, 0x101A, 0xE9CD, 0x0000, 0xE9CD, 0x0002,
        0xE9CD, 0x0004, 0xE9CD, 0x0006, 0xB008, 0xE8BD, 0x8FF0, 0xE92D,
        0x4FF0, 0xB0B4, 0xF640, 0x30AD, 0xF6C0, 0x30AD, 0xE9CD, 0x0000,
        0xE9CD, 0x0002, 0xE9CD, 0x0004, 0xE9CD, 0x0006, 0xE9CD, 0x0008,
        0xE9CD, 0x000A, 0xE9CD, 0x000C, 0xE9CD, 0x000E, 0xE9CD, 0x0010,
        0xE9CD, 0x0012, 0xE9CD, 0x0014, 0xE9CD, 0x0016, 0xE9CD, 0x0018,
        0xE9CD, 0x001A, 0xE9CD, 0x001C, 0xE9CD, 0x001E, 0xE9CD, 0x0020,
        0xE9CD, 0x0022, 0xE9CD, 0x0024, 0xE9CD, 0x0026, 0xE9CD, 0x0028,
        0xE9CD, 0x002A, 0xE9CD, 0x002C, 0xE9CD, 0x002E, 0xE9CD, 0x0030,
        0xE9CD, 0x0032, 0xE9CD, 0x0034, 0xB034, 0xE8BD, 0x8FF0, 0x0000,
        0xED88, 0xE000, 0x100C, 0x2000, 0xED04, 0xE000, 0x23D0, 0x2000,
        0x1000, 0x2000, 0xE204, 0xE000, 0x1010, 0x2000, 0x1004, 0x2000,
        0xE208, 0xE000, 0x1008, 0x2000,
];

fn nestchain_image(variant_b: bool) -> Vec<u8> {
    let code: &[u16] = if variant_b { NESTCHAIN_CODE_B } else { NESTCHAIN_CODE_A };
    let mut img = vec![0u8; 0x800];
    fn w32(img: &mut Vec<u8>, off: usize, v: u32) {
        img[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn w16(img: &mut Vec<u8>, off: usize, v: u16) {
        img[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
    let common = 0x0800_0223u32; // common_handler @ code 0x22, thumb bit
    w32(&mut img, 0x00, 0x2000_2000);
    w32(&mut img, 0x04, 0x0800_0201);
    for v in 2..16u32 {
        w32(&mut img, (v * 4) as usize, common);
    }
    w32(&mut img, 11 * 4, common);
    w32(&mut img, 15 * 4, common);
    w32(&mut img, 65 * 4, common);
    w32(&mut img, 85 * 4, common);
    for (i, w) in code.iter().enumerate() {
        w16(&mut img, 0x200 + i * 2, *w);
    }
    img
}

fn nestchain_run(variant_b: bool, tag: &str) {
    let _g = lock_boot();
    let (mut cpu, mut mem) = boot(&nestchain_image(variant_b));
    let sys = crate::sys();
    mem.write32(0xE000EF34, 0);
    mem.write32(0xE000ED20, 0x8000_0000); // SHPR3: SysTick prio 0x80
    cpu.deliver_irqs = true;
    mem.write32(0xE000E104, 1 << 17); // ISER1: IRQ49 (B)
    mem.write32(0xE000E108, 1 << 5); // ISER2: IRQ69 (C)
    mem.write8(0xE000E400 + 49, 0x40); // B prio 0x40 (preempts A)
    mem.write8(0xE000E400 + 69, 0x60); // C prio 0x60 (chains on B return)
    let thread_loop = 0x0800_0210u32;
    let mut abnormal = false;
    let mut hf_dumped = false;
    for _step in 0..400_000 {
        cpu.run(sys, &mut mem, 1);
        if cpu.ipsr == 3 && !hf_dumped {
            hf_dumped = true;
            eprintln!(
                "{tag}: HARDFault entry pc={:#010x} lr={:#010x} sp={:#010x} msp={:#010x} psp={:#010x} excLog={:?}",
                cpu.regs.r[15], cpu.regs.r[14], cpu.regs.r[13], cpu.read_msp(), cpu.read_psp(), cpu.dbg_exc_log
            );
            let mut words = String::new();
            for a in (0x2000_2330..0x2000_23e0).step_by(4) {
                words.push_str(&format!("{a:#x}={:#010x} ", mem.read32(a)));
            }
            eprintln!("{tag}: stack {words}");
            if !variant_b {
                break;
            }
        }
        let pc = cpu.regs.r[15] & !1;
        if pc == 0x0BAD_0BAC || (0x2000_2300..0x2000_2400).contains(&pc) || cpu.fault.is_some() {
            abnormal = true;
            if variant_b {
                break;
            }
        }
        if !variant_b {
            assert!(!abnormal, "{tag}: abnormal pc {pc:#010x} before cycle complete");
            if mem.read32(0x2000_1010) >= 20 {
                break;
            }
        }
        if cpu.ipsr == 0 && pc == thread_loop {
            assert_eq!(cpu.read_msp(), 0x2000_2000, "{tag}: MSP drift at thread loop");
            assert_eq!(cpu.read_psp(), 0, "{tag}: PSP drift at thread loop");
        }
    }
    eprintln!(
        "{tag}: end pc={:#010x} lr={:#010x} ipsr={} sp={:#010x} msp={:#010x} psp={:#010x} fault={:?} A={} B={} C={} Aret={} T={} abnormal={}",
        cpu.regs.r[15], cpu.regs.r[14], cpu.ipsr, cpu.regs.r[13], cpu.read_msp(), cpu.read_psp(), cpu.fault,
        mem.read32(0x2000_1000), mem.read32(0x2000_1004), mem.read32(0x2000_1008), mem.read32(0x2000_1010), mem.read32(0x2000_100C), abnormal
    );
    if variant_b {
        assert!(abnormal, "{tag}: shallow-take variant completed without overwrite (geometry miss?)");
        assert_eq!(mem.read32(0x2000_1000), 1, "{tag}: A count");
        assert_eq!(mem.read32(0x2000_1004), 1, "{tag}: B count");
        assert_eq!(mem.read32(0x2000_1008), 1, "{tag}: C count");
        assert_eq!(mem.read32(0x2000_1010), 0, "{tag}: A must never return");
        let mut marker = false;
        for a in (0x2000_2300..0x2000_23e0).step_by(4) {
            if mem.read32(a) == 0x0BAD_0BAD {
                marker = true;
            }
        }
        assert!(marker, "{tag}: C worker marker in IRQ stack region");
    } else {
        no_fault(&cpu, &mem);
        assert_eq!(mem.read32(0x2000_1000), 20, "{tag}: A count");
        assert_eq!(mem.read32(0x2000_1004), 20, "{tag}: B count (nested every cycle)");
        assert_eq!(mem.read32(0x2000_1008), 20, "{tag}: C count (tail-chained every cycle)");
        assert_eq!(mem.read32(0x2000_1010), 20, "{tag}: A returned every cycle");
    }
}

#[test]
fn nestchain_nested_tailchain_resume_balance() {
    nestchain_run(false, "nestchain/deep-take");
    nestchain_run(true, "nestchain/shallow-take-overwrite");
}

#[test]
fn invstate_nuttx_combo_tailchain_switch_balance() {
    let _g = lock_boot();
    invstate_combo_run(0, "combo/fpccr0");
    invstate_combo_run(0x8000_0000, "combo/eager-aspen");
    invstate_combo_run(0xC000_0000, "combo/lazy");
}

#[test]
fn dma2_mem2mem_flash_source_lands_bytes() {
    // CubeF4 DMA_FLASHToRAM shape: DMA2 S0 mem2mem (DIR=10) copying a
    // flash-resident source buffer to RAM. Fail-pre: the MemCopy drain
    // read the source through the RAM-only view (read_ram_byte), so
    // flash bytes landed as zeros while TC still completed.
    let _g = lock_boot();
    let sys_new = WasmSystem::new_svd(include_str!("../../../site/vendor/stm32f407.svd"));
    crate::init_svd_for_test(sys_new);
    crate::system::set_mpu_enabled(false);
    crate::system::set_unalign_trp(false);
    let mut mem = FlatMemory::new(0x100000, 0x20000);
    let (s, d) = (0x0800_1000u32, 0x2000_0100u32);
    for i in 0..8usize {
        mem.flash[0x1000 + i * 4..0x1000 + i * 4 + 4]
            .copy_from_slice(&(0xA0A0_0000u32 + i as u32).to_le_bytes());
    }
    for i in 0..8u32 {
        mem.write32(d + i * 4, 0xEEEE_EEEE);
    }
    // F4 DMA stream0 regs sit past the 16-byte global header:
    // CR@+0x10 NDTR@+0x14 PAR@+0x18 M0AR@+0x1C (Access::from_offset).
    let d2 = 0x4002_6410u32; // DMA2 stream0
    mem.write32(d2 + 0x08, s); // PAR = flash source
    mem.write32(d2 + 0x0c, d); // M0AR = RAM destination
    mem.write32(d2 + 0x04, 8); // NDTR
    // CR0: DIR=10 (mem2mem) | MINC | PINC | MSIZE=32 | PSIZE=32 | TCIE, EN last.
    mem.write32(d2 + 0x00, (2 << 6) | (1 << 10) | (1 << 9) | (2 << 13) | (2 << 11) | (1 << 4));
    mem.write32(d2 + 0x00, (2 << 6) | (1 << 10) | (1 << 9) | (2 << 13) | (2 << 11) | (1 << 4) | 1);
    for i in 0..8u32 {
        assert_eq!(mem.read32(d + i * 4), 0xA0A0_0000 + i, "flash->ram word {i} landed");
    }
    let _ = mem.read32(d2 + 0x00); // ISR latch (completion settle)
    assert_eq!(mem.read32(d2 + 0x04), 0, "NDTR consumed at TC");
}
