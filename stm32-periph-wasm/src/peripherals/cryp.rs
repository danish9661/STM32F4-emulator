use crate::system::System;
use super::Peripheral;
use aes::cipher::{BlockEncrypt, BlockDecrypt, KeyInit, generic_array::GenericArray};
use aes::Aes128;
use aes::Aes192;
use aes::Aes256;
use des::Des;
use des::TdesEde3;

const AES_BLOCK: usize = 16;
const MAX_KEY_WORDS: usize = 8;
const MAX_IV_WORDS: usize = 4;

pub struct Cryp {
    cr: u32, sr: u32, dmacr: u32, imscr: u32,
    key: [u32; MAX_KEY_WORDS],
    iv: [u32; MAX_IV_WORDS],
    // WB55 AES layout (set_wb_layout, flipped by the mod.rs SVD
    // hook for AES1/AES2 slots): guest offsets/bitfields translate
    // to this canonical F4 seat state at read/write entry (the
    // Usart::set_wb_layout pattern). Off = F4 CRYP map, unchanged.
    wb_layout: bool,
    wb_instance: u8, // 1 = AES1, 2 = AES2, 0 = CRYP/unknown (ID-register seats)
    susp: [u32; 8],  // WB SUSP0R..7 @0x40..0x5C (plain storage)
    wb_npblb: u32,   // WB CR NPBLB[23:20] readback
    wb_mode: u32,    // WB CR MODE[4:3] readback
    wb_keysize: bool, // WB CR KEYSIZE bit18 (0=128, 1=256)
    wb_ccf: bool,    // WB SR CCF: latched at block completion, cleared by CR.CCFC
    wb_ccfie: bool,  // WB CR CCFIE
    wb_errie: bool,  // WB CR ERRIE (stored; errors latch wb_rderr/wb_wrerr)
    wb_rderr: bool,  // WB SR RDERR: DOUTR read with no output data
    wb_wrerr: bool,  // WB SR WRERR: DINR write while disabled
    // WB key/IV seat storage in GUEST order. The SVD bit-slices are
    // LSB-first (KEYR0 = key[31:0], KEYR3 = key[127:96] "MSB"), the
    // canonical F4 seats MSB-first (see wb_materialize).
    wb_key: [u32; 8],
    wb_iv: [u32; 4],
    in_buf: Vec<u8>,
    out_buf: Vec<u8>,
    din: u32, dout: u32,
    ctr: [u8; 16],          // CTR mode counter
    // GCM/CCM state
    ghash_h: [u8; 16],      // H = AES(K, 0^128)
    ghash_y: [u8; 16],      // current GHASH state
    ghash_aad_done: bool,
    ghash_data_done: bool,
    gcm_j0: [u8; 16],       // J0 for GCM
    gcm_ctr: [u8; 16],      // current GCM counter
    gcm_aad_len: u64,       // AAD bit-length for GCM tag
    gcm_data_len: u64,      // ciphertext/plaintext bit-length for GCM tag
    ccm_b0: [u8; 16],       // B0 for CCM
    ccm_mac: [u8; 16],      // running CBC-MAC
    ccm_aad_len: usize,
    ccm_data_len: usize,
    gcm_phase_done: bool,
}

impl Default for Cryp {
    fn default() -> Self {
        Self {
            cr: 0, sr: 0x03, dmacr: 0, imscr: 0,
            key: [0; MAX_KEY_WORDS], iv: [0; MAX_IV_WORDS],
            wb_layout: false, wb_instance: 0, susp: [0; 8],
            wb_npblb: 0, wb_mode: 0, wb_keysize: false,
            wb_ccf: false, wb_ccfie: false, wb_errie: false,
            wb_rderr: false, wb_wrerr: false,
            wb_key: [0; 8], wb_iv: [0; 4],
            in_buf: Vec::new(), out_buf: Vec::new(),
            din: 0, dout: 0,
            ctr: [0; 16],
            ghash_h: [0; 16], ghash_y: [0; 16],
            ghash_aad_done: false, ghash_data_done: false,
            gcm_j0: [0; 16], gcm_ctr: [0; 16],
            gcm_aad_len: 0, gcm_data_len: 0,
            ccm_b0: [0; 16], ccm_mac: [0; 16],
            ccm_aad_len: 0, ccm_data_len: 0,
            gcm_phase_done: false,
        }
    }
}

impl Cryp {
    pub fn new(name: &str) -> Option<Box<dyn Peripheral>> {
        // F4/F7 "CRYP" (canonical seats below) plus the WB55 AES1/AES2
        // names. The WB register map (stm32wb55xx.svd) is a SHIFTED
        // layout served by set_wb_layout (flipped from_svd by the
        // mod.rs hook, Usart pattern); guest-offset translation to
        // the canonical seats:
        //   CR/SR/DINR/DOUTR  0x00/0x04/0x08/0x0C  (same offsets,
        //                     different CR/SR bitfields — translated
        //                     in read_wb/write_wb)
        //   KEYR0..3          WB 0x10..0x1C        LSB-first seats
        //   IVR0..3           WB 0x20..0x2C        (KEYR0=key[31:0] per
        //   KEYR4..7          WB 0x30..0x3C         SVD) -> canonical
        //                     MSB-first words via wb_materialize
        //   SUSP0R..7         WB 0x40..0x5C        susp storage
        //   HWCFR/VERR/IPIDR/SIDR   AES1 @0x3F0..0x3FC, AES2 @0x60..0x6C
        // The F4-only DMACR/IMSCR/RISR/MISR @0x10..0x1C have no WB
        // slots (those offsets are KEYR0..3 on WB; DMA/IRQ enables
        // live in WB CR bits 11/12/9/10 instead).
        // "AES" (L476 @0x50060000, instance 3): the L476 SVD register
        // audit shows CR/SR/DINR/DOUTR @0x00..0x0C with the WB CR
        // bitfields (EN0 DATATYPE[2:1] MODE[4:3] CHMOD[6:5] CCFC7
        // ERRC8 CCFIE9 ERRIE10 DMAINEN11 DMAOUTEN12) and KEYR0..3/
        // IVR0..3 @0x10..0x2C — the WB55 AES map verbatim (LSB-first
        // key seats), so the mod.rs hook flips wb_layout for AES
        // slots exactly like AES1/AES2. The L476 SVD lists no KEYR4..7
        // (128-bit key seats only; KEYSIZE stays 0 through this map).
        let inst = match name {
            "CRYP" => Some(0),
            "AES1" => Some(1),
            "AES2" => Some(2),
            "AES" => Some(3),
            _ => None,
        }?;
        let mut c = Self::default();
        c.wb_instance = inst;
        Some(Box::new(c))
    }

    /// Enable the WB55 AES register layout (called by
    /// `Peripherals::from_svd` for AES1/AES2 slots — see mod.rs hook).
    pub fn set_wb_layout(&mut self, v: bool) {
        self.wb_layout = v;
    }

    /// Whether this instance speaks the WB AES map (detection pin).
    pub fn wb_layout(&self) -> bool {
        self.wb_layout
    }

    fn wb_irq(&self) -> i32 {
        // 3 = L4 AES (CMSIS stm32l476xx.h AES_IRQn 46; the Keil L476
        // SVD lists no interrupt element for AES).
        match self.wb_instance { 1 => 51, 2 => 52, 3 => 46, _ => 79 }
    }

    fn algomode(&self) -> u8 {
        let lo = ((self.cr >> 3) & 0x07) as u8;
        let hi = ((self.cr >> 19) & 0x01) as u8;
        (hi << 3) | lo
    }

    fn keysize(&self) -> usize {
        if self.algomode() >= 8 {
            return 0; // DES/TDES handled separately
        }
        match (self.cr >> 8) & 0x03 {
            0 => 16, 1 => 24, _ => 32,
        }
    }

    fn is_encrypt(&self) -> bool { (self.cr & 4) == 0 }
    fn datatype(&self) -> u8 { ((self.cr >> 6) & 0x03) as u8 }
    fn gcm_ccmph(&self) -> u8 { ((self.cr >> 16) & 0x03) as u8 }
    fn is_des_mode(&self) -> bool { self.algomode() >= 8 }

    fn key_bytes(&self) -> Vec<u8> {
        if self.is_des_mode() {
            let nw = if self.algomode() == 8 { 2 } else { 6 }; // DES=2, TDES=6
            let mut k = Vec::with_capacity(nw * 4);
            for i in 0..nw {
                k.extend_from_slice(&self.key[i].to_be_bytes());
            }
            return k;
        }
        let nw = self.keysize() / 4;
        let mut k = Vec::with_capacity(self.keysize());
        for i in 0..nw {
            k.extend_from_slice(&self.key[i].to_be_bytes());
        }
        k
    }

    fn iv_bytes(&self) -> [u8; 16] {
        let mut iv = [0u8; 16];
        for i in 0..MAX_IV_WORDS {
            let b = self.iv[i].to_be_bytes();
            iv[i * 4..(i + 1) * 4].copy_from_slice(&b);
        }
        iv
    }

    // DATATYPE byte swapping
    fn apply_datatype(buf: &mut [u8; 16], dt: u8) {
        match dt {
            1 => { // 16-bit: swap bytes within each 16-bit halfword
                for chunk in buf.chunks_mut(2) {
                    chunk.swap(0, 1);
                }
            }
            2 => { // 8-bit: reverse all bytes
                buf.reverse();
            }
            _ => {}
        }
    }

    fn apply_datatype_rev(buf: &mut [u8; 16], dt: u8) {
        Self::apply_datatype(buf, dt);
    }

    // GF(2^128) multiplication for GHASH
    fn gf128_mul(x: &[u8; 16], y: &[u8; 16]) -> [u8; 16] {
        let mut z = [0u8; 16];
        let mut v = *y;
        let r = [0xE1u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

        for i in 0..128 {
            let byte_idx = i / 8;
            let bit_idx = 7 - (i % 8);
            if (x[byte_idx] >> bit_idx) & 1 != 0 {
                xor_into(&mut z, &v);
            }
            let lsb = v[15] & 1;
            shift_right(&mut v);
            if lsb != 0 {
                xor_into(&mut v, &r);
            }
        }
        z
    }

    // GHASH core
    fn ghash(h: &[u8; 16], data: &[u8], init_y: &[u8; 16]) -> [u8; 16] {
        let mut y = *init_y;
        for chunk in data.chunks(16) {
            let mut block = [0u8; 16];
            block[..chunk.len()].copy_from_slice(chunk);
            xor_into(&mut y, &block);
            y = Self::gf128_mul(&y, h);
        }
        y
    }

    // Increment counter (32-bit big-endian increment)
    fn inc32(ctr: &mut [u8; 16]) {
        for i in (12..16).rev() {
            ctr[i] = ctr[i].wrapping_add(1);
            if ctr[i] != 0 { break; }
        }
    }

    fn compute_init_gcm(&mut self) {
        let key = self.key_bytes();
        let iv = self.iv_bytes();
        // H = AES(K, 0^128)
        if let Ok(cipher) = Aes128::new_from_slice(&key[..16]) {
            let mut ga = GenericArray::from(self.ghash_h);
            cipher.encrypt_block(&mut ga);
            self.ghash_h.copy_from_slice(ga.as_slice());
        }
        // J0 = IV || 0^31 || 1 for 96-bit IV
        self.gcm_j0 = [0u8; 16];
        self.gcm_j0[..12].copy_from_slice(&iv[..12]);
        self.gcm_j0[15] = 1;
        self.gcm_ctr = self.gcm_j0;
        // Reset GHASH state
        self.ghash_y = [0u8; 16];
        self.ghash_aad_done = false;
        self.ghash_data_done = false;
        self.gcm_aad_len = 0;
        self.gcm_data_len = 0;
        self.gcm_phase_done = false;
    }

    fn compute_init_ccm(&mut self) {
        // For CCM, B0 = flags(0) || nonce(15-L) || L(m)
        // simplified: just use IV as nonce
        self.ccm_b0 = [0u8; 16];
        let iv = self.iv_bytes();
        // B0 = 0x01 || nonce (13 bytes) || length encoding
        self.ccm_b0[0] = 0x01; // flags: L=1 (2-byte length field)
        self.ccm_b0[1..14].copy_from_slice(&iv[1..14]);
        self.ccm_data_len = 0;
        self.ccm_aad_len = 0;
        self.ccm_mac = [0u8; 16];
    }

    // Process a single block for any mode
    fn process_block(&mut self, block: &[u8; 16]) -> [u8; 16] {
        let algomode = self.algomode();
        let encrypt = self.is_encrypt();

        if self.is_des_mode() {
            return self.process_des_block(block, algomode, encrypt);
        }
        self.process_aes_block(block, algomode, encrypt)
    }

    fn process_des_block8(&self, block8: &[u8; 8], mode: u8, encrypt: bool) -> [u8; 8] {
        let key = self.key_bytes();
        let iv = self.iv_bytes();
        let mut result8 = *block8;

        match mode {
            8 => {
                if key.len() >= 8 {
                    let cipher = Des::new_from_slice(&key[..8]).unwrap();
                    let mut ga = GenericArray::from(result8);
                    if encrypt { cipher.encrypt_block(&mut ga); } else { cipher.decrypt_block(&mut ga); }
                    result8.copy_from_slice(ga.as_slice());
                }
            }
            9 => {
                if key.len() >= 8 {
                    let cipher = Des::new_from_slice(&key[..8]).unwrap();
                    if encrypt { for i in 0..8 { result8[i] ^= iv[i]; } }
                    let mut ga = GenericArray::from(result8);
                    if encrypt { cipher.encrypt_block(&mut ga); } else { cipher.decrypt_block(&mut ga); }
                    result8.copy_from_slice(ga.as_slice());
                    if !encrypt { for i in 0..8 { result8[i] ^= iv[i]; } }
                }
            }
            10 => {
                if key.len() >= 24 {
                    let cipher = TdesEde3::new_from_slice(&key[..24]).unwrap();
                    let mut ga = GenericArray::from(result8);
                    if encrypt { cipher.encrypt_block(&mut ga); } else { cipher.decrypt_block(&mut ga); }
                    result8.copy_from_slice(ga.as_slice());
                }
            }
            11 => {
                if key.len() >= 24 {
                    let cipher = TdesEde3::new_from_slice(&key[..24]).unwrap();
                    if encrypt { for i in 0..8 { result8[i] ^= iv[i]; } }
                    let mut ga = GenericArray::from(result8);
                    if encrypt { cipher.encrypt_block(&mut ga); } else { cipher.decrypt_block(&mut ga); }
                    result8.copy_from_slice(ga.as_slice());
                    if !encrypt { for i in 0..8 { result8[i] ^= iv[i]; } }
                }
            }
            _ => {}
        }
        result8
    }

    fn process_des_block(&self, block: &[u8; 16], mode: u8, encrypt: bool) -> [u8; 16] {
        let dt = self.datatype();
        let mut result = *block;
        Self::apply_datatype(&mut result, dt);
        let b0: [u8; 8] = result[..8].try_into().unwrap();
        let b1: [u8; 8] = result[8..].try_into().unwrap();
        let r0 = self.process_des_block8(&b0, mode, encrypt);
        let r1 = self.process_des_block8(&b1, mode, encrypt);
        result[..8].copy_from_slice(&r0);
        result[8..].copy_from_slice(&r1);
        Self::apply_datatype_rev(&mut result, dt);
        result
    }

    fn process_aes_block(&mut self, block: &[u8; 16], mode: u8, encrypt: bool) -> [u8; 16] {
        let key = self.key_bytes();
        let iv = self.iv_bytes();
        let mut result = *block;
        let dt = self.datatype();

        Self::apply_datatype(&mut result, dt);

        let key_sz = self.keysize();

        match mode & 0x07 {
            0 => { // ECB
                Self::aes_ecb(&mut result, &key, key_sz, encrypt);
            }
            1 => { // CBC
                let ctx = iv;
                Self::aes_cbc(&mut result, &ctx, &key, key_sz, encrypt);
            }
            2 => { // CTR
                let mut enc_ctr = self.ctr;
                Self::aes_ecb(&mut enc_ctr, &key, key_sz, true);
                for i in 0..16 { result[i] ^= enc_ctr[i]; }
                // Increment counter after use (big-endian)
                for i in (12..16).rev() {
                    self.ctr[i] = self.ctr[i].wrapping_add(1);
                    if self.ctr[i] != 0 { break; }
                }
            }
            3 => { // GCM data phase: CTR encrypt
                Self::inc32(&mut self.gcm_ctr);
                let mut enc_ctr = self.gcm_ctr;
                Self::aes_ecb(&mut enc_ctr, &key, key_sz, true);
                for i in 0..16 { result[i] ^= enc_ctr[i]; }
            }
            4 => { // CCM
                let mut ctr = [0u8; 16];
                ctr[0] = 1;
                ctr[1..14].copy_from_slice(&iv[1..14]);
                Self::aes_ecb(&mut ctr, &key, key_sz, true);
                for i in 0..16 { result[i] ^= ctr[i]; }
            }
            _ => {}
        }

        Self::apply_datatype_rev(&mut result, dt);
        result
    }

    fn aes_ecb(block: &mut [u8; 16], key: &[u8], keysize: usize, encrypt: bool) {
        match keysize {
            16 => {
                if let Ok(cipher) = Aes128::new_from_slice(&key[..16]) {
                    let mut ga = GenericArray::from(*block);
                    if encrypt { cipher.encrypt_block(&mut ga); }
                    else { cipher.decrypt_block(&mut ga); }
                    block.copy_from_slice(ga.as_slice());
                }
            }
            24 => {
                if let Ok(cipher) = Aes192::new_from_slice(&key[..24]) {
                    let mut ga = GenericArray::from(*block);
                    if encrypt { cipher.encrypt_block(&mut ga); }
                    else { cipher.decrypt_block(&mut ga); }
                    block.copy_from_slice(ga.as_slice());
                }
            }
            _ => {
                if let Ok(cipher) = Aes256::new_from_slice(&key[..32]) {
                    let mut ga = GenericArray::from(*block);
                    if encrypt { cipher.encrypt_block(&mut ga); }
                    else { cipher.decrypt_block(&mut ga); }
                    block.copy_from_slice(ga.as_slice());
                }
            }
        }
    }

    fn aes_cbc(block: &mut [u8; 16], ctx: &[u8; 16], key: &[u8], keysize: usize, encrypt: bool) {
        let prev = *block;
        if encrypt {
            for i in 0..16 { block[i] ^= ctx[i]; }
        }
        Self::aes_ecb(block, key, keysize, encrypt);
        if !encrypt {
            for i in 0..16 { block[i] ^= ctx[i]; }
        }
    }

    fn process_fifo(&mut self, sys: &System) {
        if self.in_buf.len() < 16 {
            return;
        }

        // Determine block size (8 for DES, 16 for AES)
        let bsize = if self.is_des_mode() { 8 } else { 16 };

        let mut completed = false;
        while self.in_buf.len() >= bsize {
            let mut block = [0u8; 16];
            block[..bsize].copy_from_slice(&self.in_buf[..bsize]);

            let result = if self.is_des_mode() {
                self.process_des_block(&block, self.algomode(), self.is_encrypt())
            } else {
                let mode = self.algomode() & 0x07;
                // Handle GCM/CCM special phases
                match mode {
                    3 => self.process_gcm_block(&block),
                    4 => self.process_ccm_block(&block),
                    _ => self.process_aes_block(&block, mode, self.is_encrypt()),
                }
            };

            self.out_buf.extend_from_slice(&result[..bsize]);
            self.in_buf.drain(..bsize);
            completed = true;
            self.wb_ccf = true; // WB SR.CCF latches at completion
        }

        // Update SR status
        self.sr |= 0x14; // BUSY + OFNE
        if self.in_buf.is_empty() { self.sr |= 1; } // IFEM
        if self.in_buf.len() < 64 { self.sr |= 2; } // IFNF
        if !self.out_buf.is_empty() { self.sr |= 4; } // OFNE
        if self.out_buf.len() >= 64 { self.sr |= 8; } // OFFU

        // Signal interrupts. WB mode: CCFIE (CR bit 9) pends the
        // instance IRQ (AES1=51/AES2=52 per SVD) at completion; the
        // F4 IMSCR/IRQ79 path is untouched when wb_layout is off.
        if self.wb_layout {
            if completed && self.wb_ccfie {
                let irq = self.wb_irq();
                sys.p.nvic.borrow_mut().set_intr_pending(irq);
            }
            return;
        }
        let was_full = self.in_buf.len() >= 64;
        let now_not_full = self.in_buf.len() < 64;
        if !self.out_buf.is_empty() && (self.imscr & 1) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(79);
        }
        // IFNF: Input FIFO Not Full interrupt (IMSCR bit 1)
        if was_full && now_not_full && (self.imscr & 2) != 0 {
            sys.p.nvic.borrow_mut().set_intr_pending(79);
        }
    }

    fn process_gcm_block(&mut self, block: &[u8; 16]) -> [u8; 16] {
        let phase = self.gcm_ccmph();
        let key = self.key_bytes();
        let ks = self.keysize();
        let mut result = *block;

        match phase {
            0 => {
                // Init phase (preparation) - no data processing
                result = *block;
                self.gcm_phase_done = true;
            }
            1 => {
                // Header (AAD) phase - feed to GHASH, no encryption
                xor_into(&mut self.ghash_y, &result);
                self.ghash_y = Self::gf128_mul(&self.ghash_y, &self.ghash_h);
                self.gcm_aad_len += 128; // each block = 128 bits
                self.ghash_aad_done = true;
            }
            2 => {
                // Data phase - CTR encrypt + feed ciphertext to GHASH
                Self::inc32(&mut self.gcm_ctr);
                let mut enc_ctr = self.gcm_ctr;
                Self::aes_ecb(&mut enc_ctr, &key, ks, true);
                if self.is_encrypt() {
                    for i in 0..16 { result[i] ^= enc_ctr[i]; }
                    xor_into(&mut self.ghash_y, &result);
                } else {
                    xor_into(&mut self.ghash_y, &block);
                    for i in 0..16 { result[i] ^= enc_ctr[i]; }
                }
                self.ghash_y = Self::gf128_mul(&self.ghash_y, &self.ghash_h);
                self.gcm_data_len += 128;
                self.ghash_data_done = true;
            }
            3 => {
                // Final phase - compute tag
                // T = GHASH(H, A, C) XOR AES(K, J0)
                let mut len_block = [0u8; 16];
                len_block[..8].copy_from_slice(&self.gcm_aad_len.to_be_bytes());
                len_block[8..].copy_from_slice(&self.gcm_data_len.to_be_bytes());
                xor_into(&mut self.ghash_y, &len_block);
                self.ghash_y = Self::gf128_mul(&self.ghash_y, &self.ghash_h);
                let mut enc_j0 = self.gcm_j0;
                Self::aes_ecb(&mut enc_j0, &key, ks, true);
                for i in 0..16 { result[i] = self.ghash_y[i] ^ enc_j0[i]; }
                self.gcm_phase_done = true;
            }
            _ => {}
        }
        result
    }

    fn process_ccm_block(&mut self, block: &[u8; 16]) -> [u8; 16] {
        let phase = self.gcm_ccmph();
        let key = self.key_bytes();
        let ks = self.keysize();
        let mut result = *block;

        match phase {
            0 => {
                // Init: set up B0 (flags + nonce + length)
                // Already done in compute_init_ccm
                self.ccm_b0 = self.iv_bytes();
                self.ccm_b0[0] = 0x01;
                self.ccm_mac = self.ccm_b0;
                Self::aes_ecb(&mut self.ccm_mac, &key, ks, true);
                self.gcm_phase_done = true;
            }
            1 => {
                // Header (AAD) - CBC-MAC with first block being B0
                xor_into(&mut self.ccm_mac, &block);
                Self::aes_ecb(&mut self.ccm_mac, &key, ks, true);
            }
            2 => {
                // Data: CTR encrypt + update CBC-MAC
                // CBC-MAC is computed on plaintext for both enc/dec
                xor_into(&mut self.ccm_mac, &result);
                Self::aes_ecb(&mut self.ccm_mac, &key, ks, true);
                // CTR encrypt/decrypt
                let mut ctr = [0u8; 16];
                ctr[0] = 1;
                let iv = self.iv_bytes();
                ctr[1..14].copy_from_slice(&iv[1..14]);
                // increment counter within the block
                for j in (14..16).rev() {
                    ctr[j] = ctr[j].wrapping_add(1);
                    if ctr[j] != 0 { break; }
                }
                Self::aes_ecb(&mut ctr, &key, ks, true);
                for i in 0..16 { result[i] ^= ctr[i]; }
            }
            3 => {
                // Final: output CBC-MAC as tag (truncated to 4-16 bytes)
                result = self.ccm_mac;
            }
            _ => {}
        }
        result
    }

}

fn xor_into(a: &mut [u8; 16], b: &[u8; 16]) {
    for i in 0..16 { a[i] ^= b[i]; }
}

fn shift_right(buf: &mut [u8; 16]) {
    let mut carry = 0u8;
    for i in (0..16).rev() {
        let next_carry = buf[i] & 1;
        buf[i] = (buf[i] >> 1) | (carry << 7);
        carry = next_carry;
    }
}

impl Cryp {
    /// Canonical F4 CRYP read (the pre-WB map, byte-identical).
    fn read_f4(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => self.cr & 0xF_8FFF,
            0x04 => {
                if self.cr & 0x8000 != 0 {
                    self.process_fifo(sys);
                }
                let mut sr = 0u32;
                if self.in_buf.is_empty() { sr |= 1; }
                if self.in_buf.len() < 64 { sr |= 2; }
                if !self.out_buf.is_empty() { sr |= 4; }
                if self.out_buf.len() >= 64 { sr |= 8; }
                if self.cr & 0x8000 != 0 { sr |= 0x10; }
                sr
            }
            0x08 => self.din,
            0x0C => {
                if self.cr & 0x8000 != 0 {
                    self.process_fifo(sys);
                }
                let bsize = if self.is_des_mode() { 8 } else { 16 };
                if self.out_buf.len() >= 4 {
                    let mut bytes = [0u8; 4];
                    bytes.copy_from_slice(&self.out_buf.drain(..4).collect::<Vec<_>>());
                    self.dout = u32::from_be_bytes(bytes);
                } else if self.out_buf.is_empty() && (self.cr & 0x8000) != 0 {
                    self.dout = 0;
                } else {
                    // drain remaining
                    let mut bytes = [0u8; 4];
                    let n = self.out_buf.len().min(4);
                    for i in 0..n { bytes[i] = self.out_buf[i]; }
                    self.out_buf.drain(..n);
                    self.dout = u32::from_be_bytes(bytes);
                }
                self.dout
            }
            0x10 => self.dmacr & 0x07,
            0x14 => self.imscr & 0x03,
            0x18 => {
                let mut risr = 0x01;
                if !self.out_buf.is_empty() { risr |= 0x02; }
                risr
            }
            0x1C => { // MISR = masked interrupt status
                let ris = if !self.out_buf.is_empty() { 0x02 } else { 0x00 };
                ris & (self.imscr & 0x03)
            }
            0x20..=0x3C => self.key[((offset - 0x20) / 4) as usize],
            0x40..=0x4C => self.iv[((offset - 0x40) / 4) as usize],
            _ => 0,
        }
    }

    /// Canonical F4 CRYP write (the pre-WB map, byte-identical).
    fn write_f4(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                let was_en = (self.cr & 0x8000) != 0;
                self.cr = value & 0xF_8FFF;
                let now_en = (self.cr & 0x8000) != 0;
                if !was_en && now_en {
                    // Enabled: init counter and GCM/CCM if needed
                    let mode = self.algomode() & 0x07;
                    self.ctr = self.iv_bytes();
                    if mode == 2 { /* CTR counter already loaded */ }
                    if mode == 3 { self.compute_init_gcm(); }
                    if mode == 4 { self.compute_init_ccm(); }
                    self.sr = 0x03;
                } else if !now_en {
                    self.sr = 0x03;
                    self.out_buf.clear();
                    self.in_buf.clear();
                }
                if value & 0x4000 != 0 {
                    self.in_buf.clear();
                    self.out_buf.clear();
                    self.ghash_y = [0u8; 16];
                    self.ghash_aad_done = false;
                    self.ghash_data_done = false;
                    self.gcm_aad_len = 0;
                    self.gcm_data_len = 0;
                    self.gcm_phase_done = false;
                    self.sr = 0x03;
                }
            }
            0x08 => {
                self.din = value;
                if self.cr & 0x8000 != 0 {
                    let b = value.to_be_bytes();
                    self.in_buf.extend_from_slice(&b);
                    self.process_fifo(sys);
                }
            }
            0x10 => self.dmacr = value & 0x07,
            0x14 => self.imscr = value & 0x03,
            0x20..=0x3C => self.key[((offset - 0x20) / 4) as usize] = value,
            0x40..=0x4C => self.iv[((offset - 0x40) / 4) as usize] = value,
            _ => {}
        }
    }

    // ── WB55 AES map (guest offsets -> canonical F4 seats) ──────────
    // CR bit translation (WB SVD fields -> canonical F4 CR):
    //   EN[0]->CRYPEN[15], DATATYPE[2:1]->[7:6], MODE[4:3] selects
    //   AES(00)/TDES(01)/DES(10) family (11 reserved -> AES),
    //   CHMOD[6:5]+CHMOD2[16]->ALGOMODE[5:3] (+family bit19),
    //   GCMPH[14:13]->[17:16], KEYSIZE[18]->KEYSIZE[9:8] (0=128,1=256;
    //   WB has no 192-bit key), NPBLB[23:20] WB-only storage,
    //   DMAINEN[11]/DMAOUTEN[12]->canonical DMACR bits 0/1,
    //   CCFIE[9]/ERRIE[10]->WB IRQ enables, CCFC[7]/ERRC[8] action
    //   bits (clear CCF / error latches). SR: CCF[0], RDERR[1],
    //   WRERR[2], BUSY[3] composed from canonical state.

    /// Materialize canonical (MSB-first) key/iv from WB seat storage
    /// (LSB-first per SVD bit-slices: KEYR0=key[31:0] ... KEYR3=
    /// key[127:96], KEYR7=key[255:224]). 256-bit reverses all 8
    /// words; 128-bit reverses the low 4 (KEYR4..7 unused). IVR
    /// always reverses its 4. Called on WB key/IV writes and on WB
    /// CR writes (KEYSIZE may be programmed after the key).
    fn wb_materialize(&mut self) {
        if self.wb_keysize {
            for i in 0..8 { self.key[i] = self.wb_key[7 - i]; }
        } else {
            for i in 0..4 { self.key[i] = self.wb_key[3 - i]; }
        }
        for i in 0..4 { self.iv[i] = self.wb_iv[3 - i]; }
    }

    fn read_wb(&mut self, sys: &System, offset: u32) -> u32 {
        match offset {
            0x00 => {
                let am = self.algomode() as u32;
                let mut cr = 0u32;
                if self.cr & 0x8000 != 0 { cr |= 1; } // EN
                cr |= ((self.cr >> 6) & 0x3) << 1; // DATATYPE
                cr |= (self.wb_mode & 0x3) << 3; // MODE
                cr |= (am & 0x3) << 5; // CHMOD[1:0]
                cr |= ((am >> 2) & 1) << 16; // CHMOD2
                if self.wb_ccfie { cr |= 1 << 9; }
                if self.wb_errie { cr |= 1 << 10; }
                if self.dmacr & 1 != 0 { cr |= 1 << 11; } // DMAINEN
                if self.dmacr & 2 != 0 { cr |= 1 << 12; } // DMAOUTEN
                cr |= ((self.cr >> 16) & 0x3) << 13; // GCMPH
                if self.wb_keysize { cr |= 1 << 18; }
                cr |= (self.wb_npblb & 0xF) << 20;
                cr
            }
            0x04 => {
                if self.cr & 0x8000 != 0 {
                    self.process_fifo(sys);
                }
                let mut sr = 0u32;
                if self.wb_ccf { sr |= 1; }
                if self.wb_rderr { sr |= 2; }
                if self.wb_wrerr { sr |= 4; }
                if self.cr & 0x8000 != 0 && !self.in_buf.is_empty() { sr |= 8; }
                sr
            }
            0x08 => self.read_f4(sys, 0x08), // DINR
            0x0C => {
                if self.out_buf.is_empty() && self.cr & 0x8000 != 0 {
                    self.wb_rderr = true;
                }
                self.read_f4(sys, 0x0C) // DOUTR
            }
            0x10..=0x1C => self.wb_key[((offset - 0x10) / 4) as usize],
            0x20..=0x2C => self.wb_iv[((offset - 0x20) / 4) as usize],
            0x30..=0x3C => self.wb_key[4 + ((offset - 0x30) / 4) as usize],
            0x40..=0x5C => self.susp[((offset - 0x40) / 4) as usize],
            // ID block (SVD reset values; AES1 @0x3F0, AES2 @0x60 —
            // each instance serves only its own seat; a flipped CRYP
            // (instance 0) defaults to the AES1 table).
            0x3F0 if self.wb_instance == 0 || self.wb_instance == 1 => 0x2,
            0x60 if self.wb_instance == 2 => 0x2,
            0x3F4 if self.wb_instance == 0 || self.wb_instance == 1 => 0x10,
            0x64 if self.wb_instance == 2 => 0x10,
            0x3F8 if self.wb_instance == 0 || self.wb_instance == 1 => 0x0017_0023,
            0x68 if self.wb_instance == 2 => 0x0017_0023,
            0x3FC if self.wb_instance == 0 || self.wb_instance == 1 => 0xA3C5_DD01, // AES1 SIDR
            0x6C if self.wb_instance == 2 => 0x0017_0023,  // AES2 SIDR (SVD reset)
            _ => 0,
        }
    }

    fn write_wb(&mut self, sys: &System, offset: u32, value: u32) {
        match offset {
            0x00 => {
                self.wb_mode = (value >> 3) & 0x3;
                self.wb_npblb = (value >> 20) & 0xF;
                self.wb_keysize = value & (1 << 18) != 0;
                self.wb_ccfie = value & (1 << 9) != 0;
                self.wb_errie = value & (1 << 10) != 0;
                self.dmacr = ((value >> 11) & 1) | (((value >> 12) & 1) << 1);
                let chmod = (((value >> 16) & 1) << 2) | ((value >> 5) & 0x3);
                let am_lo = match self.wb_mode {
                    1 => 0x2 | (chmod & 0x3), // TDES: ECB=1010, CBC=1011
                    2 => chmod & 0x3,         // DES:  ECB=1000, CBC=1001
                    _ => chmod,               // AES (MODE 0; 3 reserved -> AES)
                };
                let mut canon = 0u32;
                if value & 1 != 0 { canon |= 0x8000; } // EN -> CRYPEN
                canon |= ((value >> 1) & 0x3) << 6; // DATATYPE
                canon |= (am_lo & 0x7) << 3; // ALGOMODE[2:0]
                if self.wb_mode == 1 || self.wb_mode == 2 {
                    canon |= 1 << 19; // ALGOMODE3 (DES/TDES family)
                }
                canon |= ((value >> 13) & 0x3) << 16; // GCMPH
                if self.wb_keysize { canon |= 2 << 8; } // 256-bit
                self.wb_materialize();
                self.write_f4(sys, 0x00, canon);
                if value & (1 << 7) != 0 { self.wb_ccf = false; } // CCFC
                if value & (1 << 8) != 0 { // ERRC
                    self.wb_rderr = false;
                    self.wb_wrerr = false;
                }
            }
            0x08 => {
                if self.cr & 0x8000 == 0 {
                    self.wb_wrerr = true;
                }
                self.write_f4(sys, 0x08, value); // DINR
            }
            0x10..=0x1C => {
                self.wb_key[((offset - 0x10) / 4) as usize] = value;
                self.wb_materialize();
            }
            0x20..=0x2C => {
                self.wb_iv[((offset - 0x20) / 4) as usize] = value;
                self.wb_materialize();
            }
            0x30..=0x3C => {
                self.wb_key[4 + ((offset - 0x30) / 4) as usize] = value;
                self.wb_materialize();
            }
            0x40..=0x5C => self.susp[((offset - 0x40) / 4) as usize] = value,
            _ => {} // SR/DOUTR/ID regs are read-only; holes ignored
        }
    }
}

impl Peripheral for Cryp {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        if self.wb_layout {
            self.read_wb(sys, offset)
        } else {
            self.read_f4(sys, offset)
        }
    }
    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        if self.wb_layout {
            self.write_wb(sys, offset, value);
        } else {
            self.write_f4(sys, offset, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cryp_inst(name: &str, wb: bool) -> Box<dyn Peripheral> {
        let mut b = Cryp::new(name).unwrap();
        if wb {
            b.as_any_mut().downcast_mut::<Cryp>().unwrap().set_wb_layout(true);
        }
        b
    }

    // WB55 AES name alias: both instances claim, and the from_svd map
    // seats a Cryp slot at the WB AES1 base.
    #[test]
    fn aes_names_claim_wb_slots() {
        assert!(Cryp::new("CRYP").is_some());
        assert!(Cryp::new("AES1").is_some());
        assert!(Cryp::new("AES2").is_some());
        assert!(Cryp::new("AES").is_some(), "L476 AES claims (WB map, instance 3)");
        assert!(Cryp::new("HASH").is_none());
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32wb55xx.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        for base in [0x5006_0000u32, 0x5800_1800] {
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no AES slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            assert!(b.as_any_mut().downcast_mut::<Cryp>().is_some(),
                "slot {base:#x} is a Cryp (AES alias)");
        }
    }

    #[test]
    fn wb_key_iv_susp_seats_land_canonical() {
        let sys = crate::system::test_dummy_system();
        let mut b = cryp_inst("AES1", true);
        assert!(b.as_any_mut().downcast_mut::<Cryp>().unwrap().wb_layout(), "flag on");
        // KEYR0..3 @0x10..0x1C -> canonical key[0..3]; KEYR4..7 @0x30..0x3C.
        let key = [0x2b7e1516u32, 0x28aed2a6, 0xabf71588, 0x09cf4f3c,
                   0xdead0004, 0xdead0005, 0xdead0006, 0xdead0007];
        let offs = [0x10u32, 0x14, 0x18, 0x1C, 0x30, 0x34, 0x38, 0x3C];
        for (i, &o) in offs.iter().enumerate() {
            b.write(&sys, o, key[i]);
        }
        {
            let c = b.as_any_mut().downcast_mut::<Cryp>().unwrap();
            assert_eq!(c.wb_key, key, "WB seats stored in guest (LSB-first) order");
            assert_eq!(&c.key[..4], &[key[3], key[2], key[1], key[0]],
                "canonical key words materialize MSB-first");
            assert_eq!(&c.key[4..], &[0, 0, 0, 0], "128-bit: KEYR4..7 words unused");
        }
        for (i, &o) in offs.iter().enumerate() {
            assert_eq!(b.read(&sys, o), key[i], "WB key readback {o:#x}");
        }
        // IVR0..3 @0x20..0x2C -> canonical iv[0..3].
        let iv = [0x11111111u32, 0x22222222, 0x33333333, 0x44444444];
        for (i, v) in iv.iter().enumerate() {
            b.write(&sys, 0x20 + 4 * i as u32, *v);
        }
        {
            let c = b.as_any_mut().downcast_mut::<Cryp>().unwrap();
            assert_eq!(c.wb_iv, iv, "WB IV seats stored LSB-first");
            assert_eq!(c.iv, [iv[3], iv[2], iv[1], iv[0]],
                "canonical IV materializes MSB-first");
        }
        for (i, v) in iv.iter().enumerate() {
            assert_eq!(b.read(&sys, 0x20 + 4 * i as u32), *v, "WB IV readback");
        }
        // SUSP0R..7 @0x40..0x5C round-trip plain storage.
        for i in 0..8u32 {
            b.write(&sys, 0x40 + 4 * i, 0x5000_0000 + i);
        }
        for i in 0..8u32 {
            assert_eq!(b.read(&sys, 0x40 + 4 * i), 0x5000_0000 + i, "SUSP{i} round-trip");
        }
        // ID seats per instance (AES1 @0x3F0; AES2 seat is a hole here).
        assert_eq!(b.read(&sys, 0x3F0), 0x2, "AES1 HWCFR");
        assert_eq!(b.read(&sys, 0x3F4), 0x10, "AES1 VERR");
        assert_eq!(b.read(&sys, 0x3F8), 0x0017_0023, "AES1 IPIDR");
        assert_eq!(b.read(&sys, 0x3FC), 0xA3C5_DD01, "AES1 SIDR");
        assert_eq!(b.read(&sys, 0x60), 0, "AES2 HWCFR seat is a hole on AES1");
        // F4-only registers have no WB slots: 0x10 is KEYR0 (above),
        // and canonical DMACR semantics never latch from WB writes.
        assert_eq!(b.as_any_mut().downcast_mut::<Cryp>().unwrap().dmacr & 0x7, 0,
            "no DMACR latch in WB mode");
        let mut b2 = cryp_inst("AES2", true);
        assert_eq!(b2.as_any_mut().downcast_mut::<Cryp>().unwrap().wb_instance, 2);
        assert_eq!(b2.read(&sys, 0x60), 0x2, "AES2 HWCFR");
        assert_eq!(b2.read(&sys, 0x6C), 0x0017_0023, "AES2 SIDR (SVD reset)");
        assert_eq!(b2.read(&sys, 0x3F0), 0, "AES1 HWCFR seat is a hole on AES2");
    }

    #[test]
    fn wb_aes128_ecb_vector_and_ccf() {
        // SP800-38A ECB-AES128 key/plaintext, driven entirely
        // through WB offsets/bitfields. Expected ciphertext
        // verified against openssl (`enc -aes-128-ecb -nopad`):
        // 6ce7e133 be1a23da ff495b40 88ecd4d0. Differentially
        // pinned against the same vector through canonical F4
        // offsets/bitfields below.
        let sys = crate::system::test_dummy_system();
        let key = [0x2b7e1516u32, 0x28aed2a6, 0xabf71588, 0x09cf4f3c];
        let pt = [0x6bc1bee2u32, 0x2e409f96, 0xe93d7e11, 0x739172a4];
        let ct = [0x6ce7e133u32, 0xbe1a23da, 0xff495b40, 0x88ecd4d0];

        let mut wb = cryp_inst("AES1", true);
        // WB seats are LSB-first: KEYR0=key[31:0] (last word) ..
        // KEYR3=key[127:96] (first word), as WB firmware writes them.
        for (i, &k) in key.iter().rev().enumerate() {
            wb.write(&sys, 0x10 + 4 * i as u32, k);
        }
        wb.write(&sys, 0x00, 1); // EN=1, MODE=0 AES, CHMOD=0 ECB, KEYSIZE=0
        assert_eq!(wb.read(&sys, 0x00), 1, "WB CR readback: EN only");
        for &w in &pt {
            wb.write(&sys, 0x08, w); // DINR
        }
        let sr = wb.read(&sys, 0x04);
        assert_eq!(sr & 1, 1, "WB SR.CCF set at completion");
        assert_eq!(sr & 0xE, 0, "WB SR RDERR/WRERR/BUSY clear");
        let mut got = [0u32; 4];
        for g in got.iter_mut() {
            *g = wb.read(&sys, 0x0C); // DOUTR
        }
        assert_eq!(got, ct, "WB ECB encrypt matches openssl-verified vector");
        // CCFC (CR bit7) clears CCF; EN stays set.
        wb.write(&sys, 0x00, 1 | (1 << 7));
        assert_eq!(wb.read(&sys, 0x04) & 1, 0, "CCFC clears CCF");

        // Same vector through canonical F4 seats/bitfields.
        let mut f4 = cryp_inst("CRYP", false);
        for (i, &k) in key.iter().enumerate() {
            f4.write(&sys, 0x20 + 4 * i as u32, k);
        }
        f4.write(&sys, 0x00, 0x8000); // CRYPEN, ALGOMODE=0 ECB
        for &w in &pt {
            f4.write(&sys, 0x08, w);
        }
        let mut got4 = [0u32; 4];
        for g in got4.iter_mut() {
            *g = f4.read(&sys, 0x0C);
        }
        assert_eq!(got4, got, "WB and F4 paths agree bit-exactly");
    }

    #[test]
    fn f4_layout_unchanged_when_flag_off() {
        let sys = crate::system::test_dummy_system();
        let mut b = cryp_inst("CRYP", false);
        assert!(!b.as_any_mut().downcast_mut::<Cryp>().unwrap().wb_layout(),
            "flag defaults off");
        b.write(&sys, 0x20, 0x2b7e1516); // canonical KEY0 seat
        assert_eq!(b.as_any_mut().downcast_mut::<Cryp>().unwrap().key[0], 0x2b7e1516,
            "F4 key seat canonical");
        b.write(&sys, 0x10, 0x5); // DMACR (DIEN|DOEN) — NOT a key word
        assert_eq!(b.as_any_mut().downcast_mut::<Cryp>().unwrap().dmacr & 0x7, 0x5,
            "F4 DMACR seat is DMA enables");
        assert_eq!(b.as_any_mut().downcast_mut::<Cryp>().unwrap().key[0], 0x2b7e1516,
            "DMACR write does not touch key");
        b.write(&sys, 0x40, 0xA5A5A5A5); // canonical IV0 seat
        assert_eq!(b.as_any_mut().downcast_mut::<Cryp>().unwrap().iv[0], 0xA5A5A5A5,
            "F4 IV seat canonical");
        assert_eq!(b.read(&sys, 0x40), 0xA5A5A5A5, "F4 IV readback");
        assert_eq!(b.read(&sys, 0x14), 0, "F4 IMSCR reset");
        // SR/CR bitfields stay F4-shaped when off.
        b.write(&sys, 0x00, 0x8000);
        assert_eq!(b.read(&sys, 0x00) & 0x8000, 0x8000, "F4 CRYPEN readback");
    }

    #[test]
    fn wb_layout_detection_from_svd() {
        // Requires the mod.rs AES flip hook (patch delivered to
        // main): WB AES1/AES2 slots flip on, F407 CRYP stays off.
        fn flag_at(svd: &str, base: u32) -> bool {
            let p = crate::peripherals::Peripherals::from_svd(
                svd,
                crate::system::dummy_gpio(),
                &crate::ext_devices::ExtDevices::default(),
            );
            let slot = p.peripherals.iter().find(|s| s.start == base)
                .unwrap_or_else(|| panic!("no slot at {base:#x}"));
            let mut b = slot.peripheral.borrow_mut();
            let c = b.as_any_mut().downcast_mut::<Cryp>()
                .unwrap_or_else(|| panic!("slot {base:#x} is not a Cryp"));
            c.wb_layout()
        }
        let wb = include_str!("../../../site/vendor/stm32wb55xx.svd");
        assert!(flag_at(wb, 0x5006_0000), "AES1 slot flips WB layout");
        assert!(flag_at(wb, 0x5800_1800), "AES2 slot flips WB layout");
        let f4 = include_str!("../../../site/vendor/stm32f407.svd");
        assert!(!flag_at(f4, 0x5006_0000), "F407 CRYP slot stays F4 layout");
    }

    // L476 AES: the SVD audit (CR/SR/DINR/DOUTR + KEYR0..3 LSB-first
    // @0x10, WB CR bitfields) makes it the WB map. ECB vector through
    // the "AES" name + flipped layout matches the WB/F4 vector; the
    // L476 SVD slot flips wb_layout and claims a Cryp.
    #[test]
    fn l476_aes_ecb_vector_and_svd_slot() {
        let sys = crate::system::test_dummy_system();
        let key = [0x2b7e1516u32, 0x28aed2a6, 0xabf71588, 0x09cf4f3c];
        let pt = [0x6bc1bee2u32, 0x2e409f96, 0xe93d7e11, 0x739172a4];
        let ct = [0x6ce7e133u32, 0xbe1a23da, 0xff495b40, 0x88ecd4d0];
        let mut aes = cryp_inst("AES", true);
        assert_eq!(aes.as_any_mut().downcast_mut::<Cryp>().unwrap().wb_instance, 3);
        for (i, &k) in key.iter().rev().enumerate() {
            aes.write(&sys, 0x10 + 4 * i as u32, k); // KEYR0..3 LSB-first
        }
        aes.write(&sys, 0x00, 1); // EN, MODE=0 AES, CHMOD=0 ECB
        assert_eq!(aes.read(&sys, 0x00), 1, "CR readback EN only");
        for &w in &pt {
            aes.write(&sys, 0x08, w); // DINR
        }
        assert_eq!(aes.read(&sys, 0x04) & 1, 1, "SR CCF at completion");
        let mut got = [0u32; 4];
        for g in got.iter_mut() {
            *g = aes.read(&sys, 0x0C); // DOUTR
        }
        assert_eq!(got, ct, "L476 AES ECB matches the verified vector");
        // KEYR roundtrip through the L4 seats.
        assert_eq!(aes.read(&sys, 0x10), key[3], "KEYR0 = key[31:0] (LSB-first)");
        assert_eq!(aes.read(&sys, 0x1C), key[0], "KEYR3 = key[127:96]");
        // SVD slot claims + flips on the L476 map.
        let p = crate::peripherals::Peripherals::from_svd(
            include_str!("../../../site/vendor/stm32l476.svd"),
            crate::system::dummy_gpio(),
            &crate::ext_devices::ExtDevices::default(),
        );
        let slot = p.peripherals.iter().find(|s| s.start == 0x5006_0000)
            .expect("AES slot at 0x50060000");
        let mut b = slot.peripheral.borrow_mut();
        let c = b.as_any_mut().downcast_mut::<Cryp>().expect("AES slot is a Cryp");
        assert!(c.wb_layout(), "L476 AES slot flips WB layout");
        assert_eq!(c.wb_instance, 3);
    }
}
