use crate::system::System;
use super::Peripheral;

/// Alif Ensemble (STM32N6 / AE3) DWC2-mailbox USB device model.
///
/// The AE3 TinyUSB DWC2 port is NOT register-compatible DWC2 (full
/// census: `.pw-scratch/ae3repl/ALIF_USB_MAP.md`, handler disasm
/// `dcd_handler.dis`): status arrives as u32 words in a guest-RAM ring
/// (SU `0x08001000`, cursor struct @0x20023560 guest-maintained), the
/// hw page (`0x4820c100`) carries GINTSTS @+0x18 (must read 0: bits
/// 6/5/4 gate the handler into a bkpt) and the ring occupancy/credit
/// register @+0x30c, and the PHY page (`0x4820c700`, hw+0x600) carries
/// per-endpoint buffer/control regs at +0x104/+0x108+epidx*16 and the
/// GO-bit command mailbox at +0x10c+epidx*16. epidx = (ep<<1)|dir
/// (dir=1: IN). `_dcd_start_xfer` writes a 32-byte descriptor at
/// `0x08000000+epidx*32` ({buf-alias, 0, len, 0xC03|(flags<<4)}),
/// programs the PHY EP regs, then issues cmd 6 (GO, bit10) which the
/// guest polls to completion. All guest-RAM motion is therefore staged
/// as `AlifUsbJob`s on the system (MDMA-link pattern): peripherals
/// cannot read guest RAM, so the memory owner (`service_sync_dma` /
/// tests) drains jobs through the `AlifUsbMem` trait into completion
/// callbacks here (GO clear, ring append + IRQ101 pend, IN queue).
///
/// RXFIFO word encodings (handler-decoded, see census):
/// - bit31=1, low byte=1, subtype bits[12:8]: 1 = bus reset (also
///   rearms EP0 setup), 2 = setup-arm phy writes, 3 = bcnt-coded events.
/// - bit31=0: pktsts bits[9:6], epf(epidx) bits[5:1], dpf bits[15:12].
///   pktsts=1 is xfer-complete for epf parity both ways (handler reads
///   desc+8 remaining against the guest's per-epidx total16 table, so
///   completions write remaining back). pktsts=3/epidx=1/dpf=2 sets
///   the guest status-IN state bit (posted right after every SETUP so
///   a later len-0 EP0 IN launches the ZLP status stage); pktsts=3/
///   epidx=0/dpf=2 rearms EP0 OUT len64/flags4 (posted, followed by a
///   pktsts=1 word, for the control-read OUT status ZLP).
///
/// Buffer aliases in desc+0 / PHY+0x104 (guest forward map in
/// `_dcd_start_xfer`): buf>=0x80000000 -> 0x50800000|(buf&0xffffff);
/// buf<0x20000000 -> 0x50000000|(buf&0xffffff); else identity. The
/// reverse map below mirrors those windows (the <0x2000000 window
/// shares the 0x500 alias range; AE3 guest buffers live in the
/// 0x08000000 SRAM window, which is what the reverse picks).
pub const AE3_USB_BASE: u32 = crate::peripherals::usb::USB_AE3_BASE;
pub const AE3_USB_IRQ: i32 = crate::peripherals::usb::USB_AE3_IRQ;
/// PHY page offset inside the claim (phy = hw+0x600).
pub const AE3_PHY_OFF: u32 = 0x600;
/// Guest descriptor array base (epidx*32 stride).
pub const AE3_DESC_BASE: u32 = 0x0800_0000;
/// Guest RXFIFO status ring base (4096 bytes).
pub const AE3_RING_BASE: u32 = 0x0800_1000;
const RING_SIZE: u32 = 4096;
const N_EPIDX: usize = 16;
const N_EP: usize = 8;
/// Retention bound for one IN blob (drop-newest past the cap, like
/// the UsbFs queues): guest MPS-sized transfers are far below this.
const IN_QUEUE_CAP: usize = 1 << 16;

/// Memory-owner view for staged AE3 jobs (the CPU core's FlatMemory in
/// runs, a host buffer in model-only tests).
pub trait AlifUsbMem {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> bool;
    fn write(&mut self, addr: u32, data: &[u8]) -> bool;
}

/// One staged guest-RAM job for the AE3 mailbox (queued on the system,
/// drained by the memory owner into `AlifUsb::apply_job`).
#[derive(Clone, Debug)]
pub struct AlifUsbJob {
    pub kind: AlifUsbJobKind,
    pub epidx: usize,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlifUsbJobKind {
    /// GO-bit mailbox cmd6: read the epidx descriptor; IN (odd epidx)
    /// copies buf->IN queue + posts the complete word, OUT (even)
    /// records the arm snapshot. Clears GO either way.
    Cmd6,
    /// Harness SETUP packet: copy into the desc0 buffer, post the
    /// SETUP words (pktsts1/ep0 + pktsts3/ep1/dpf2 state bit).
    InjectSetup,
    /// Harness OUT packet for epnum (epidx = ep*2 in the job): copy
    /// into the armed desc buffer, post completion word(s).
    InjectOut,
    /// Harness bus reset: post subtype1 (bus reset) + subtype2 words.
    ResetWords,
}

#[derive(Clone, Copy, Default)]
struct Arm {
    buf: u32,
    len: u32,
    flags: u32,
    valid: bool,
}

/// RXFIFO word: pktsts=1 (xfer complete), epf=epidx.
fn word_pktsts1(epidx: usize) -> u32 {
    (1 << 6) | ((epidx as u32) << 1)
}
/// RXFIFO word: subtype status (bit31=1, low byte=1, subtype<<8).
fn word_subtype(sub: u32) -> u32 {
    0x8000_0001 | (sub << 8)
}
/// pktsts=3, epidx, dpf=2.
fn word_pktsts3_dpf2(epidx: usize) -> u32 {
    (3 << 6) | ((epidx as u32) << 1) | (2 << 12)
}

/// Reverse the guest buffer alias (desc+0 / PHY+0x104) to guest RAM.
pub fn ae3_reverse_alias(alias: u32) -> u32 {
    if alias & 0xfff0_0000 == 0x5080_0000 {
        // 0x50800000 overlaps buf bit23 in the forward OR; guest
        // buffers never sit at bit23=1 in this window, mask it out.
        0x8000_0000 | (alias & 0x007f_ffff)
    } else if alias & 0xff00_0000 == 0x5000_0000 {
        0x0800_0000 | (alias & 0x00ff_ffff)
    } else {
        alias
    }
}

pub struct AlifUsb {
    /// Generic store for unmodelled offsets in the 0x5000 claim
    /// (hw config @+0x100, phy+0/8/0x20, EP regs +0x104/+0x108, ...).
    regs: Vec<u32>,
    /// Mailbox latch per epidx (cmd/size bits; GO composed on read).
    mailbox: [u32; N_EPIDX],
    go_pending: [bool; N_EPIDX],
    arms: [Arm; N_EPIDX],
    /// Completed IN blobs per endpoint, FIFO. A queue (not a single
    /// slot): cmd6 IN completes synchronously at drain, so the guest
    /// arms the next chunk before the harness drains the previous
    /// one — a single slot would silently drop EP0 chunks (proven:
    /// cfgdesc arrived as only its tail chunk).
    in_ready: [std::collections::VecDeque<Vec<u8>>; N_EP],
    in_stall: [bool; N_EP],
    /// Ring head mirror (byte offset in the 4096 ring): advances once
    /// per pushed word exactly like the guest cursor, so the two stay
    /// in lockstep from dcd_init's cursor=base.
    rx_head: u32,
    /// Occupancy reported at hw+0x30c (bytes). Guest pop credits 4 per
    /// word (the handler writes 4 after every pop); a 0 write clears
    /// (dcd_init bfc).
    rx_pending: u32,
    /// EP0 OUT status stage owed to the guest after an EP0 IN data
    /// completion (see InjectOut epidx0/flags2 arm).
    ep0_expect_out_status: bool,
    /// EP0 OUT data that arrived before the guest armed its flags4
    /// OUT buffer (harness injects faster than the guest's tusb
    /// task arms): held here and delivered when the flags4 arm's
    /// cmd6 drains.
    ep0_out_stash: Option<Vec<u8>>,
}

impl Default for AlifUsb {
    fn default() -> Self {
        Self {
            regs: vec![0; 0x5000 / 4],
            mailbox: [0; N_EPIDX],
            go_pending: [false; N_EPIDX],
            arms: [Arm::default(); N_EPIDX],
            in_ready: Default::default(),
            ep0_out_stash: None,
            in_stall: [false; N_EP],
            rx_head: 0,
            rx_pending: 0,
            ep0_expect_out_status: false,
        }
    }
}

fn mailbox_epidx(off: u32) -> Option<usize> {
    let base = AE3_PHY_OFF + 0x10c;
    if off >= base && (off - base) % 16 == 0 {
        let idx = ((off - base) / 16) as usize;
        if idx < N_EPIDX {
            return Some(idx);
        }
    }
    None
}

impl AlifUsb {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        if name == "USB_AE3" {
            Some(Box::new(Self::default()))
        } else {
            None
        }
    }

    fn pend_irq(&self, sys: &System) {
        sys.p.nvic.borrow_mut().set_intr_pending(AE3_USB_IRQ);
    }

    fn reg(&self, off: u32) -> u32 {
        self.regs.get((off >> 2) as usize).copied().unwrap_or(0)
    }

    fn set_reg(&mut self, off: u32, v: u32) {
        let i = (off >> 2) as usize;
        if i < self.regs.len() {
            self.regs[i] = v;
        }
    }

    // ---- staged-job completion (memory owner drains via system) ----

    fn read_desc<M: AlifUsbMem + ?Sized>(&self, epidx: usize, mem: &mut M) -> Option<(u32, u32, u32)> {
        if epidx >= N_EPIDX {
            return None;
        }
        let mut buf = [0u8; 16];
        if !mem.read(AE3_DESC_BASE + epidx as u32 * 32, &mut buf) {
            return None;
        }
        let w = |i: usize| u32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]]);
        Some((w(0), w(2), w(3)))
    }

    fn write_desc_remaining<M: AlifUsbMem + ?Sized>(&self, epidx: usize, mem: &mut M, remaining: u32) {
        let _ = mem.write(AE3_DESC_BASE + epidx as u32 * 32 + 8, &remaining.to_le_bytes());
    }

    fn append_words<M: AlifUsbMem + ?Sized>(&mut self, words: &[u32], mem: &mut M) {
        for w in words {
            let _ = mem.write(AE3_RING_BASE + self.rx_head, &w.to_le_bytes());
            self.rx_head = (self.rx_head + 4) % RING_SIZE;
            self.rx_pending = self.rx_pending.saturating_add(4);
        }
    }

    /// Apply one staged job (called by the system drain with the
    /// memory owner's view; `sys` only for the IRQ pend).
    pub fn apply_job<M: AlifUsbMem + ?Sized>(&mut self, job: AlifUsbJob, sys: &System, mem: &mut M) {
        // `sys` is only needed for the IRQ pend at the end; keep the
        // borrow out of the RAM closures by pending after the match.
        let mut posted = false;
        match job.kind {
            AlifUsbJobKind::ResetWords => {
                self.append_words(&[word_subtype(1), word_subtype(2)], mem);
                posted = true;
            }
            AlifUsbJobKind::Cmd6 => {
                let epidx = job.epidx;
                let (alias, len, desc12) = self.read_desc(epidx, mem).unwrap_or((0, 0, 0));
                let buf = ae3_reverse_alias(alias);
                let flags = (desc12 >> 4) & 0x3F;
                let len = len.min(IN_QUEUE_CAP as u32);
                if epidx < N_EPIDX {
                    self.arms[epidx] = Arm { buf, len, flags, valid: true };
                }
                if epidx % 2 == 1 {
                    // IN: whole blob from the guest buffer.
                    let mut bytes = vec![0u8; len as usize];
                    if len > 0 {
                        let _ = mem.read(buf, &mut bytes);
                    }
                    let ep = epidx >> 1;
                    if ep < N_EP {
                        self.in_ready[ep].push_back(bytes);
                        self.in_stall[ep] = false;
                    }
                    self.write_desc_remaining(epidx, mem, 0);
                    if epidx == 1 && (flags == 1 || flags == 5) && len > 0 {
                        // EP0 IN data done: the control-read OUT status
                        // ZLP is owed next (InjectOut pair arm).
                        self.ep0_expect_out_status = true;
                    }
                    self.append_words(&[word_pktsts1(epidx)], mem);
                    posted = true;
                } else if epidx == 0 && flags == 4 {
                    // EP0 OUT data arm: deliver any stashed early
                    // OUT packet into this arm's buffer now.
                    if let Some(stashed) = self.ep0_out_stash.take() {
                        let n = stashed.len().min(len as usize);
                        if n > 0 {
                            let _ = mem.write(buf, &stashed[..n]);
                        }
                        self.write_desc_remaining(0, mem, len.saturating_sub(n as u32));
                        self.append_words(&[word_pktsts1(0)], mem);
                        posted = true;
                    }
                }
                if epidx < N_EPIDX {
                    self.go_pending[epidx] = false;
                }
            }
            AlifUsbJobKind::InjectSetup => {
                let (alias, len, _) = self.read_desc(0, mem).unwrap_or((0, 8, 0));
                let buf = if alias == 0 { 0x0800_0100 } else { ae3_reverse_alias(alias) };
                let armed = if len == 0 { 8 } else { len };
                let n = job.payload.len().min(8);
                if n > 0 {
                    let _ = mem.write(buf, &job.payload[..n]);
                }
                if n < 8 {
                    let _ = mem.write(buf + n as u32, &vec![0u8; 8 - n]);
                }
                self.write_desc_remaining(0, mem, armed.saturating_sub(n as u32));
                self.in_stall[0] = false;
                // SETUP event word, then the status-IN state-bit word
                // (handler a402): latches bit0 of the guest's
                // 0x2002354c so a later len-0 EP0 IN (dcd_edpt_xfer sets
                // bit1) launches the ZLP status stage in either order.
                self.append_words(&[word_pktsts1(0), word_pktsts3_dpf2(1)], mem);
                posted = true;
            }
            AlifUsbJobKind::InjectOut => {
                let epidx = job.epidx;
                let ep = epidx >> 1;
                let (alias, dlen, desc12) = self.read_desc(epidx, mem).unwrap_or((0, 0, 0));
                let mut buf = ae3_reverse_alias(alias);
                let mut armed = dlen;
                let mut flags = (desc12 >> 4) & 0x3F;
                if armed == 0 && epidx < N_EPIDX && self.arms[epidx].valid {
                    buf = self.arms[epidx].buf;
                    armed = self.arms[epidx].len;
                    flags = self.arms[epidx].flags;
                }
                let n = job.payload.len().min(armed as usize);
                if n > 0 {
                    let _ = mem.write(buf, &job.payload[..n]);
                }
                self.write_desc_remaining(epidx, mem, armed.saturating_sub(n as u32));
                if epidx == 0 && flags == 2 && !job.payload.is_empty() && !self.ep0_expect_out_status {
                    // Control-WRITE data arrived before the guest's
                    // flags4 arm (its buffer is not in desc0 yet):
                    // stash and deliver at the arm's cmd6 drain.
                    // (The n-byte copy above landed in the setup
                    // buffer — overwritten by the arm's own buf
                    // choice before the guest reads it; harmless.)
                    match &mut self.ep0_out_stash {
                        Some(s) => s.extend_from_slice(&job.payload),
                        None => self.ep0_out_stash = Some(job.payload.clone()),
                    }
                } else if epidx == 0 && flags == 2 {
                    if self.ep0_expect_out_status {
                        // Control-read status ZLP: handler a674 arms
                        // EP0 OUT len64/flags4 (clearing the EP0 OUT
                        // total), then the pktsts1 word completes it
                        // with len 0 and rearms the setup stage.
                        self.ep0_expect_out_status = false;
                        self.append_words(&[word_pktsts3_dpf2(0), word_pktsts1(0)], mem);
                        posted = true;
                    }
                    // else: bare status-ACK OUT after a no-data or
                    // IN-status completion (the harness acks every IN
                    // stage) — the guest is not owed an event; drop.
                } else {
                    self.append_words(&[word_pktsts1(epidx)], mem);
                    posted = true;
                }
                let _ = ep;
            }
        }
        if posted {
            self.pend_irq(sys);
        }
    }

    // ---- host-side API (driven by the test harness, usb_* exports) ----

    /// Bus reset from the host: session state clears (IN queues,
    /// arms, stalls) but the ring head/occupancy and guest-cursor
    /// lockstep survive (the guest cursor is not reset by a bus
    /// reset — only dcd_init's +0x30c write-0 clears it). Posts the
    /// subtype1+2 words; the IRQ pends when the job drains.
    pub fn host_reset(&mut self, sys: &System) {
        self.in_ready = Default::default();
        self.in_stall = [false; N_EP];
        self.arms = [Arm::default(); N_EPIDX];
        self.ep0_expect_out_status = false;
        self.ep0_out_stash = None;
        sys.queue_alif_usb_job(AlifUsbJob { kind: AlifUsbJobKind::ResetWords, epidx: 0, payload: Vec::new() });
        sys.p.nvic.borrow_mut().clear_pending(AE3_USB_IRQ);
    }

    /// Enumeration done (host speed lock): the AE3 guest learns its
    /// speed through dcd_init's PHY readback, not a model event, so
    /// this is intentionally a no-op besides clearing a stale pend.
    pub fn host_enumerated(&mut self, sys: &System) {
        sys.p.nvic.borrow_mut().clear_pending(AE3_USB_IRQ);
    }

    pub fn inject_setup(&mut self, sys: &System, data: &[u8]) {
        let mut payload = data.iter().take(8).copied().collect::<Vec<u8>>();
        while payload.len() < 8 {
            payload.push(0);
        }
        sys.queue_alif_usb_job(AlifUsbJob { kind: AlifUsbJobKind::InjectSetup, epidx: 0, payload });
    }

    pub fn inject_out(&mut self, sys: &System, ep: usize, data: &[u8]) {
        if ep >= N_EP {
            return;
        }
        sys.queue_alif_usb_job(AlifUsbJob {
            kind: AlifUsbJobKind::InjectOut,
            epidx: ep * 2,
            payload: data.to_vec(),
        });
    }

    /// IN transfer status for the harness: 0 none, 1 ready, 2 stall.
    pub fn in_status(&self, ep: usize) -> u32 {
        if ep >= N_EP {
            return 0;
        }
        if self.in_stall[ep] {
            2
        } else if !self.in_ready[ep].is_empty() {
            1
        } else {
            0
        }
    }

    pub fn out_status(&self, ep: usize) -> u32 {
        if ep < N_EP && self.in_stall[ep] { 2 } else { 0 }
    }

    /// Drain a completed IN blob (empty = ZLP or nothing pending).
    pub fn take_in(&mut self, ep: usize) -> Vec<u8> {
        if ep >= N_EP {
            return Vec::new();
        }
        self.in_ready[ep].pop_front().unwrap_or_default()
    }

    pub fn set_vbus(&mut self, _sys: &System, _present: bool) {}
    pub fn dma_progress(&self, _ep: usize) -> (u64, u64) { (0, 0) }
    pub fn uframe(&self) -> u32 { 0 }
    pub fn ulpi_rate_mbps(&self) -> u32 { 480 }
}

impl Peripheral for AlifUsb {
    fn read(&mut self, _sys: &System, offset: u32) -> u32 {
        if offset == 0x18 {
            // GINTSTS-like: the handler gate (bits 6/5/4) bkpts on
            // 0b011/0b110 patterns — silicon-idle reads 0 here.
            return 0;
        }
        if offset == 0x30c {
            return self.rx_pending & 0xFFFF;
        }
        if let Some(epidx) = mailbox_epidx(offset) {
            let mut v = self.mailbox[epidx] & !0x400;
            if self.go_pending[epidx] {
                v |= 0x400;
            }
            return v;
        }
        self.reg(offset)
    }

    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if offset == 0x18 {
            return; // status-only (reads 0); writes ignored
        }
        if offset == 0x10 {
            // GRSTCTL-like: bit11 (CSRST) self-clears — the guest
            // never polls it back, but a read must not show it stuck.
            if value & 0x800 != 0 {
                self.in_ready = Default::default();
                self.in_stall = [false; N_EP];
                self.arms = [Arm::default(); N_EPIDX];
                self.ep0_expect_out_status = false;
                self.ep0_out_stash = None;
                self.rx_pending = 0;
                self.rx_head = 0;
            }
            self.set_reg(offset, value & !0x800);
            return;
        }
        if offset == 0x30c {
            // Ring occupancy credit: the handler writes 4 per popped
            // word; dcd_init clears with a bfc-to-0 write (also
            // re-syncs the head mirror to the guest cursor=base).
            let v = value & 0xFFFF;
            if v == 0 {
                self.rx_pending = 0;
                self.rx_head = 0;
            } else {
                self.rx_pending = self.rx_pending.saturating_sub(v);
            }
            return;
        }
        if offset == AE3_PHY_OFF + 4 {
            // PHY connect/control: bit30 is the self-clearing PHY
            // reset the guest polls to 0 in dcd_init (it set bit30
            // then spins until it reads 0) — store masked so the
            // poll exits; bit31 (connect) reads back as written.
            self.set_reg(offset, value & !(1 << 30));
            return;
        }
        if let Some(epidx) = mailbox_epidx(offset) {
            self.mailbox[epidx] = value & !0x400;
            if value & 0x400 != 0 {
                let cmd = value & 0xF;
                if cmd == 6 {
                    // start_xfer / rearm: staged desc job; GO stays
                    // set until the memory owner drains it.
                    self.go_pending[epidx] = true;
                    sys.queue_alif_usb_job(AlifUsbJob {
                        kind: AlifUsbJobKind::Cmd6,
                        epidx,
                        payload: Vec::new(),
                    });
                } else {
                    // cmds 1/2/4/5/8/9 ...: instantaneous in this
                    // model (register writes already landed); the
                    // guest's GO poll reads 0 on the first read.
                    self.go_pending[epidx] = false;
                }
            }
            return;
        }
        self.set_reg(offset, value);
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_dummy_system;

    /// Host-buffer memory owner over the AE3 SRAM window.
    struct TestMem {
        base: u32,
        data: Vec<u8>,
    }
    impl TestMem {
        fn new() -> Self {
            Self { base: AE3_DESC_BASE, data: vec![0u8; 0x40000] }
        }
        fn w32(&mut self, addr: u32, v: u32) {
            let o = (addr - self.base) as usize;
            self.data[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        fn r32(&self, addr: u32) -> u32 {
            let o = (addr - self.base) as usize;
            u32::from_le_bytes([self.data[o], self.data[o + 1], self.data[o + 2], self.data[o + 3]])
        }
        fn bytes(&self, addr: u32, n: usize) -> Vec<u8> {
            let o = (addr - self.base) as usize;
            self.data[o..o + n].to_vec()
        }
        fn set_desc(&mut self, epidx: usize, guest_buf: u32, len: u32, flags: u32) {
            // guest alias forward map (desc+0 stores the alias)
            let alias = if guest_buf >= 0x8000_0000 {
                (guest_buf & 0x00ff_ffff) | 0x5080_0000
            } else if guest_buf < 0x2000_0000 {
                (guest_buf & 0x00ff_ffff) | 0x5000_0000
            } else {
                guest_buf
            };
            let d = AE3_DESC_BASE + epidx as u32 * 32;
            self.w32(d, alias);
            self.w32(d + 4, 0);
            self.w32(d + 8, len);
            self.w32(d + 12, 0xC03 | (flags << 4));
        }
    }
    impl AlifUsbMem for TestMem {
        fn read(&mut self, addr: u32, buf: &mut [u8]) -> bool {
            if addr < self.base {
                return false;
            }
            let o = (addr - self.base) as usize;
            if o + buf.len() > self.data.len() {
                return false;
            }
            buf.copy_from_slice(&self.data[o..o + buf.len()]);
            true
        }
        fn write(&mut self, addr: u32, data: &[u8]) -> bool {
            if addr < self.base {
                return false;
            }
            let o = (addr - self.base) as usize;
            if o + data.len() > self.data.len() {
                return false;
            }
            self.data[o..o + data.len()].copy_from_slice(data);
            true
        }
    }

    const HW: u32 = AE3_USB_BASE;
    const PHY: u32 = AE3_USB_BASE + AE3_PHY_OFF;

    fn setup() -> (std::rc::Rc<crate::system::System>, TestMem) {
        // A system whose slot tree has no AE3 claim (new_wasm): the
        // drain path under test is driven through a directly-held
        // AlifUsb + TestMem.apply_job, exactly the system.rs drain
        // shape but without a claiming map. The claiming map routing
        // is pinned in mod.rs (ae3_map_claims_usb_spi_pads).
        (test_dummy_system(), TestMem::new())
    }

    #[test]
    fn alif_usb_gintsts_gate_and_phy_selfclear() {
        let (sys, _mem) = setup();
        let mut u = AlifUsb::default();
        // GINTSTS reads 0 even after an all-ones write (handler gate).
        u.write(&sys, 0x18, 0xFFFF_FFFF);
        assert_eq!(u.read(&sys, 0x18), 0, "GINTSTS+0x18 must read 0 (bits 6/5/4 gate bkpts)");
        // PHY+4 bit30 self-clears (dcd_init polls it to 0); bit31 sticks.
        u.write(&sys, AE3_PHY_OFF + 4, 0xC000_0000);
        let v = u.read(&sys, AE3_PHY_OFF + 4);
        assert_eq!(v & (1 << 30), 0, "phy+4 bit30 self-clears");
        assert_ne!(v & (1 << 31), 0, "phy+4 bit31 connect reads back");
        // GRSTCTL bit11 self-clears on readback.
        u.write(&sys, 0x10, 0x800);
        assert_eq!(u.read(&sys, 0x10) & 0x800, 0, "GRSTCTL CSRST bit self-clears");
    }

    #[test]
    fn alif_usb_setup_ring_and_credit() {
        let (sys, mut mem) = setup();
        mem.set_desc(0, 0x0800_0100, 8, 2);
        let mut u = AlifUsb::default();
        u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0, 0, 64, 0]);
        let jobs = sys.take_alif_usb_jobs_all();
        assert_eq!(jobs.len(), 1, "setup stages one job");
        for j in jobs {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(mem.bytes(0x0800_0100, 8), vec![0x80, 0x06, 0x00, 0x01, 0, 0, 64, 0],
            "setup packet lands in the desc0 buffer");
        assert_eq!(mem.r32(AE3_DESC_BASE + 8), 0, "desc0 remaining drained by the 8-byte setup");
        assert_eq!(mem.r32(AE3_RING_BASE), 0x40, "ring[0]: pktsts=1 epf=0");
        assert_eq!(mem.r32(AE3_RING_BASE + 4), 0x20C2, "ring[1]: pktsts=3 epf=1 dpf=2 status-IN bit");
        assert_eq!(u.read(&sys, 0x30c), 8, "count reg reports 2 words (8 bytes)");
        // Guest pop credit: 4 per word.
        u.write(&sys, 0x30c, 4);
        assert_eq!(u.read(&sys, 0x30c), 4);
        u.write(&sys, 0x30c, 4);
        assert_eq!(u.read(&sys, 0x30c), 0, "handler loop exits on count 0");
        assert!(sys.p.nvic.borrow().irq_pending(AE3_USB_IRQ), "IRQ101 pended at drain");
    }

    #[test]
    fn alif_usb_cmd6_go_in_and_out() {
        let (sys, mut mem) = setup();
        let mut u = AlifUsb::default();
        // EP0 IN data arm (epidx1, flags5, len18 at guest 0x08000200).
        mem.set_desc(1, 0x0800_0200, 18, 5);
        for i in 0..18u8 {
            mem.data[0x200 + i as usize] = 0xA0 + i;
        }
        // Guest _dcd_cmd_wait sequence: cmd bits, size, GO.
        let mb = PHY + 0x10c + 16;
        u.write(&sys, mb - HW, 6);
        u.write(&sys, mb - HW, 6 | (1 << 16) * 0);
        u.write(&sys, mb - HW, 6 | 0x400);
        assert_eq!(u.read(&sys, mb - HW) & 0x400, 0x400, "GO reads 1 while the job is staged");
        let jobs = sys.take_alif_usb_jobs_all();
        assert_eq!(jobs.len(), 1);
        for j in jobs {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(u.read(&sys, mb - HW) & 0x400, 0, "GO clears when the job drains");
        assert_eq!(u.in_status(0), 1, "EP0 IN blob ready");
        let got = u.take_in(0);
        assert_eq!(got.len(), 18);
        assert_eq!(got[0], 0xA0);
        assert_eq!(got[17], 0xA0 + 17);
        assert_eq!(mem.r32(AE3_DESC_BASE + 32 + 8), 0, "desc1 remaining written back 0");
        assert_eq!(mem.r32(AE3_RING_BASE), 0x42, "ring: pktsts=1 epf=1 IN complete");

        // EP2 OUT arm (epidx4, len512) then a host OUT packet.
        mem.set_desc(4, 0x0800_0300, 512, 1);
        let mb4 = PHY + 0x10c + 4 * 16;
        u.write(&sys, mb4 - HW, 6 | 0x400);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(u.read(&sys, 0x30c), 4, "OUT arm posts no ring word");
        u.inject_out(&sys, 2, b"hello");
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(mem.bytes(0x0800_0300, 5), b"hello".to_vec(), "OUT payload DMAd into the armed buffer");
        assert_eq!(mem.r32(AE3_DESC_BASE + 4 * 32 + 8), 507, "desc4 remaining = 512-5");
        assert_eq!(mem.r32(AE3_RING_BASE + 4), 0x48, "ring: pktsts=1 epf=4 OUT complete");
        assert_eq!(u.read(&sys, 0x30c), 8);
    }

    #[test]
    fn alif_usb_ep0_out_status_pair_once() {
        let (sys, mut mem) = setup();
        mem.set_desc(0, 0x0800_0100, 8, 2);
        mem.set_desc(1, 0x0800_0200, 4, 5);
        let mut u = AlifUsb::default();
        // EP0 IN data completion arms the expectation.
        u.write(&sys, PHY + 0x10c + 16 - HW, 6 | 0x400);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        let _ = u.take_in(0);
        assert_eq!(u.read(&sys, 0x30c), 4);
        // Bare ACK OUTs before any expectation would be dropped
        // (flags2 arm) — here the expectation is set, so the pair posts.
        u.inject_out(&sys, 0, &[]);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(mem.r32(AE3_RING_BASE + 4), 0x20C0, "ring: pktsts=3 epf=0 dpf=2 (rearm OUT len64)");
        assert_eq!(mem.r32(AE3_RING_BASE + 8), 0x40, "ring: pktsts=1 epf=0 flags4 complete");
        assert_eq!(u.read(&sys, 0x30c), 12);
        // Second bare ACK: expectation consumed, spurious pair suppressed.
        u.inject_out(&sys, 0, &[]);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(u.read(&sys, 0x30c), 12, "no second pair without a new IN data completion");
    }

    #[test]
    fn alif_usb_reset_words_and_noncmd6_go() {
        let (sys, mut mem) = setup();
        let mut u = AlifUsb::default();
        // Non-cmd6 commands complete instantly (GO never sticks).
        let mb = PHY + 0x10c;
        u.write(&sys, mb - HW, 9 | 0x400);
        assert_eq!(u.read(&sys, mb - HW) & 0x400, 0, "cmd9 GO clears on the write");
        assert_eq!(sys.alif_usb_job_count(), 0, "no job staged for non-cmd6");
        u.host_reset(&sys);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(mem.r32(AE3_RING_BASE), 0x8000_0101, "ring: subtype1 bus reset");
        assert_eq!(mem.r32(AE3_RING_BASE + 4), 0x8000_0201, "ring: subtype2 setup arm");
        assert_eq!(u.read(&sys, 0x30c), 8);
        assert_eq!(u.in_status(0), 0);
    }

    #[test]
    fn alif_usb_drain_through_flatmemory() {
        // The production drain path: FlatMemory (extra-RAM window)
        // as the AlifUsbMem owner, guest desc written through the
        // same view, job applied through `apply_job`.
        let (sys, _tmem) = setup();
        let mut mem = crate::cpu::mem::FlatMemory::new(0x600000, 0x200000);
        mem.set_flash_base(0x8000_0000);
        mem.map_extra(AE3_DESC_BASE, 0x300000);
        let mut tm = TestMem::new();
        tm.set_desc(0, 0x0800_0100, 8, 2);
        let desc = tm.bytes(AE3_DESC_BASE, 32);
        assert!(mem.write(AE3_DESC_BASE, &desc), "desc seeded in extra RAM");
        let mut u = AlifUsb::default();
        u.inject_setup(&sys, &[0x80, 0x06, 0x00, 0x01, 0, 0, 64, 0]);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        let mut w = [0u8; 4];
        assert!(mem.read(0x0800_0100, &mut w));
        assert_eq!(w, [0x80, 0x06, 0x00, 0x01], "setup bytes in FlatMemory extra RAM");
        assert!(mem.read(AE3_RING_BASE, &mut w));
        assert_eq!(u32::from_le_bytes(w), 0x40, "ring word in FlatMemory extra RAM");
        assert_eq!(u.read(&sys, 0x30c), 8);
    }

    #[test]
    fn alif_usb_in_queue_order_and_ep0_stash() {
        let (sys, mut mem) = setup();
        let mut u = AlifUsb::default();
        // Two EP0 IN arms before any drain: both blobs queue in order.
        mem.set_desc(1, 0x0800_0200, 2, 5);
        mem.data[0x200] = b'A';
        mem.data[0x201] = b'B';
        u.write(&sys, PHY + 0x10c + 16 - HW, 6 | 0x400);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        mem.data[0x200] = b'C';
        mem.data[0x201] = b'D';
        // The guest rewrites the descriptor on every arm
        // (remaining was zeroed by the first completion).
        mem.set_desc(1, 0x0800_0200, 2, 5);
        u.write(&sys, PHY + 0x10c + 16 - HW, 6 | 0x400);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(u.in_status(0), 1);
        assert_eq!(u.take_in(0), b"AB".to_vec(), "first chunk preserved");
        assert_eq!(u.in_status(0), 1, "second chunk still queued");
        assert_eq!(u.take_in(0), b"CD".to_vec());
        assert_eq!(u.in_status(0), 0);
    }

    #[test]
    fn alif_usb_ep0_early_out_stash() {
        let (sys, mut mem) = setup();
        let mut u = AlifUsb::default();
        // Early EP0 OUT data (desc0 setup-armed flags2, no status
        // expectation): stashed silently, delivered when the guest
        // arms flags4 via cmd6.
        mem.set_desc(0, 0x0800_0100, 8, 2);
        let words_before = u.read(&sys, 0x30c);
        u.inject_out(&sys, 0, &[0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08]);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(u.read(&sys, 0x30c), words_before, "early OUT data posts no word yet");
        mem.set_desc(0, 0x0800_0400, 7, 4);
        u.write(&sys, PHY + 0x10c - HW, 6 | 0x400);
        for j in sys.take_alif_usb_jobs_all() {
            u.apply_job(j, &sys, &mut mem);
        }
        assert_eq!(mem.bytes(0x0800_0400, 7), vec![0x00, 0xC2, 0x01, 0x00, 0x00, 0x00, 0x08],
            "stashed line-coding bytes land in the flags4 buffer");
        assert_eq!(mem.r32(AE3_DESC_BASE + 8), 0, "desc0 remaining drained at delivery");
        assert_eq!(u.read(&sys, 0x30c), words_before + 4, "delivery posts the complete word");
    }

    #[test]
    fn alif_usb_alias_reverse_windows() {
        // <0x20000000 window: AE3 SRAM buffers (forward 0x500 alias).
        assert_eq!(ae3_reverse_alias(0x5000_0100), 0x0800_0100);
        // >=0x80000000 window: 0x508 alias.
        assert_eq!(ae3_reverse_alias(0x5080_1234), 0x8000_1234);
        // identity windows (0x20000000..0x22000000 etc).
        assert_eq!(ae3_reverse_alias(0x2000_4567), 0x2000_4567);
        assert_eq!(ae3_reverse_alias(0x0800_0100), 0x0800_0100);
    }
}
