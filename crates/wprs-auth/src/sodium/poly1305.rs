//! Port of `ParagonIE_Sodium_Core_Poly1305` and `ParagonIE_Sodium_Core_Poly1305_State`
//! (`wp-includes/sodium_compat/src/Core/Poly1305.php` and `src/Core/Poly1305/State.php`).

use super::{SodiumError, require_string, util};
use wprs_php::Value;

pub const BLOCK_SIZE: usize = 16;

/// Port of `ParagonIE_Sodium_Core_Poly1305_State`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Poly1305State {
    pub buffer: [u8; BLOCK_SIZE],
    pub final_flag: bool,
    pub h: [i64; 5],
    pub leftover: usize,
    pub r: [i64; 5],
    pub pad: [i64; 4],
}

impl Poly1305State {
    /// `new ParagonIE_Sodium_Core_Poly1305_State($key = '')`
    pub fn new(key: &[u8]) -> Result<Self, SodiumError> {
        if key.len() < 32 {
            return Err(SodiumError::invalid_argument(
                "Poly1305 requires a 32-byte key",
            ));
        }
        let r = [
            util::load_4_bytes(&key[0..4])? & 0x3ff_ffff,
            (util::load_4_bytes(&key[3..7])? >> 2) & 0x3ff_ff03,
            (util::load_4_bytes(&key[6..10])? >> 4) & 0x3ff_c0ff,
            (util::load_4_bytes(&key[9..13])? >> 6) & 0x3f0_3fff,
            (util::load_4_bytes(&key[12..16])? >> 8) & 0x00f_ffff,
        ];
        let pad = [
            util::load_4_bytes(&key[16..20])?,
            util::load_4_bytes(&key[20..24])?,
            util::load_4_bytes(&key[24..28])?,
            util::load_4_bytes(&key[28..32])?,
        ];
        Ok(Self {
            buffer: [0u8; BLOCK_SIZE],
            final_flag: false,
            h: [0; 5],
            leftover: 0,
            r,
            pad,
        })
    }

    /// `ParagonIE_Sodium_Core_Poly1305_State::__destruct()`
    pub fn destruct(&mut self) {
        self.r.fill(0);
        self.h.fill(0);
        self.pad.fill(0);
        self.leftover = 0;
        self.final_flag = true;
    }

    /// `ParagonIE_Sodium_Core_Poly1305_State::update($message = '')`
    pub fn update(&mut self, mut message: &[u8]) -> Result<&mut Self, SodiumError> {
        let mut bytes = message.len();
        if bytes == 0 {
            return Ok(self);
        }

        if self.leftover != 0 {
            let want = (BLOCK_SIZE - self.leftover).min(bytes);
            self.buffer[self.leftover..self.leftover + want].copy_from_slice(&message[..want]);
            message = &message[want..];
            bytes = message.len();
            self.leftover += want;
            if self.leftover < BLOCK_SIZE {
                return Ok(self);
            }
            let buf_copy = self.buffer;
            self.blocks(&buf_copy, BLOCK_SIZE)?;
            self.leftover = 0;
        }

        if bytes >= BLOCK_SIZE {
            let want = bytes & !(BLOCK_SIZE - 1);
            if want >= BLOCK_SIZE {
                self.blocks(&message[..want], want)?;
                message = &message[want..];
                bytes = message.len();
            }
        }

        if bytes > 0 {
            self.buffer[self.leftover..self.leftover + bytes].copy_from_slice(message);
            self.leftover += bytes;
        }
        Ok(self)
    }

    /// `ParagonIE_Sodium_Core_Poly1305_State::blocks($message, $bytes)`
    pub fn blocks(&mut self, message: &[u8], mut bytes: usize) -> Result<&mut Self, SodiumError> {
        let padded;
        let mut msg = if message.len() < BLOCK_SIZE {
            let mut v = Vec::with_capacity(BLOCK_SIZE);
            v.extend_from_slice(message);
            v.resize(BLOCK_SIZE, 0);
            padded = v;
            padded.as_slice()
        } else {
            message
        };

        let hibit: i64 = if self.final_flag { 0 } else { 1 << 24 };
        let [r0, r1, r2, r3, r4] = self.r;
        let s1 = r1.wrapping_mul(5);
        let s2 = r2.wrapping_mul(5);
        let s3 = r3.wrapping_mul(5);
        let s4 = r4.wrapping_mul(5);

        let [mut h0, mut h1, mut h2, mut h3, mut h4] = self.h;

        while bytes >= BLOCK_SIZE {
            if msg.len() < BLOCK_SIZE {
                // Match PHP `load_4(substr($message, ...))` RangeException when caller passes `$bytes > strlen($message)`.
                let _ = util::load_4_bytes(&util::substr_bytes(msg, 0, Some(4)))?;
                let _ = util::load_4_bytes(&util::substr_bytes(msg, 3, Some(4)))?;
                let _ = util::load_4_bytes(&util::substr_bytes(msg, 6, Some(4)))?;
                let _ = util::load_4_bytes(&util::substr_bytes(msg, 9, Some(4)))?;
                let _ = util::load_4_bytes(&util::substr_bytes(msg, 12, Some(4)))?;
            }
            h0 += util::load_4_bytes(&msg[0..4])? & 0x3ff_ffff;
            h1 += (util::load_4_bytes(&msg[3..7])? >> 2) & 0x3ff_ffff;
            h2 += (util::load_4_bytes(&msg[6..10])? >> 4) & 0x3ff_ffff;
            h3 += (util::load_4_bytes(&msg[9..13])? >> 6) & 0x3ff_ffff;
            h4 += (util::load_4_bytes(&msg[12..16])? >> 8) | hibit;

            let d0 = h0 * r0 + s4 * h1 + s3 * h2 + s2 * h3 + s1 * h4;
            let mut d1 = h0 * r1 + h1 * r0 + s4 * h2 + s3 * h3 + s2 * h4;
            let mut d2 = h0 * r2 + h1 * r1 + h2 * r0 + s4 * h3 + s3 * h4;
            let mut d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + s4 * h4;
            let mut d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0;

            let mut c = d0 >> 26;
            h0 = d0 & 0x3ff_ffff;
            d1 += c;

            c = d1 >> 26;
            h1 = d1 & 0x3ff_ffff;
            d2 += c;

            c = d2 >> 26;
            h2 = d2 & 0x3ff_ffff;
            d3 += c;

            c = d3 >> 26;
            h3 = d3 & 0x3ff_ffff;
            d4 += c;

            c = d4 >> 26;
            h4 = d4 & 0x3ff_ffff;
            h0 += c * 5;

            c = h0 >> 26;
            h0 &= 0x3ff_ffff;
            h1 += c;

            msg = &msg[BLOCK_SIZE..];
            bytes -= BLOCK_SIZE;
        }

        self.h = [
            h0 & 0xffff_ffff,
            h1 & 0xffff_ffff,
            h2 & 0xffff_ffff,
            h3 & 0xffff_ffff,
            h4 & 0xffff_ffff,
        ];
        Ok(self)
    }

    /// `ParagonIE_Sodium_Core_Poly1305_State::finish()`
    pub fn finish(&mut self) -> Result<[u8; 16], SodiumError> {
        self.finish_inner(false)
    }

    /// `ParagonIE_Sodium_Core32_Poly1305_State::finish()` (reproduces the pinned
    /// PHP `($g4->toInt() >> 31) + 1` mask on 64-bit PHP).
    pub fn finish_core32(&mut self) -> Result<[u8; 16], SodiumError> {
        self.finish_inner(true)
    }

    fn finish_inner(&mut self, core32: bool) -> Result<[u8; 16], SodiumError> {
        if self.leftover != 0 {
            let mut i = self.leftover;
            self.buffer[i] = 1;
            i += 1;
            while i < BLOCK_SIZE {
                self.buffer[i] = 0;
                i += 1;
            }
            self.final_flag = true;
            let buf_copy = self.buffer;
            self.blocks(&buf_copy, BLOCK_SIZE)?;
        }

        let [mut h0, mut h1, mut h2, mut h3, mut h4] = self.h;

        let mut c = h1 >> 26;
        h1 &= 0x3ff_ffff;
        h2 += c;
        c = h2 >> 26;
        h2 &= 0x3ff_ffff;
        h3 += c;
        c = h3 >> 26;
        h3 &= 0x3ff_ffff;
        h4 += c;
        c = h4 >> 26;
        h4 &= 0x3ff_ffff;
        h0 += c * 5;
        c = h0 >> 26;
        h0 &= 0x3ff_ffff;
        h1 += c;

        // compute h + -p
        let mut g0 = h0 + 5;
        c = g0 >> 26;
        g0 &= 0x3ff_ffff;

        let mut g1 = h1 + c;
        c = g1 >> 26;
        g1 &= 0x3ff_ffff;

        let mut g2 = h2 + c;
        c = g2 >> 26;
        g2 &= 0x3ff_ffff;

        let mut g3 = h3 + c;
        c = g3 >> 26;
        g3 &= 0x3ff_ffff;

        let mut g4 = (h4 + c - (1 << 26)) & 0xffff_ffff;

        // select h if h < p, or h + -p if h >= p
        let mut mask = if core32 {
            (g4 >> 31) + 1
        } else {
            (g4 >> 31) - 1
        };
        g0 &= mask;
        g1 &= mask;
        g2 &= mask;
        g3 &= mask;
        g4 &= mask;

        mask = !mask & 0xffff_ffff;
        h0 = (h0 & mask) | g0;
        h1 = (h1 & mask) | g1;
        h2 = (h2 & mask) | g2;
        h3 = (h3 & mask) | g3;
        h4 = (h4 & mask) | g4;

        // h = h % (2^128)
        h0 = (h0 | (h1 << 26)) & 0xffff_ffff;
        h1 = ((h1 >> 6) | (h2 << 20)) & 0xffff_ffff;
        h2 = ((h2 >> 12) | (h3 << 14)) & 0xffff_ffff;
        h3 = ((h3 >> 18) | (h4 << 8)) & 0xffff_ffff;

        // mac = (h + pad) % (2^128)
        let mut f = h0 + self.pad[0];
        h0 = f;
        f = h1 + self.pad[1] + (f >> 32);
        h1 = f;
        f = h2 + self.pad[2] + (f >> 32);
        h2 = f;
        f = h3 + self.pad[3] + (f >> 32);
        h3 = f;

        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&util::store32_le_bytes(h0 & 0xffff_ffff));
        out[4..8].copy_from_slice(&util::store32_le_bytes(h1 & 0xffff_ffff));
        out[8..12].copy_from_slice(&util::store32_le_bytes(h2 & 0xffff_ffff));
        out[12..16].copy_from_slice(&util::store32_le_bytes(h3 & 0xffff_ffff));
        Ok(out)
    }
}

/// Byte-level `ParagonIE_Sodium_Core_Poly1305::onetimeauth($m, $key)`.
pub fn onetimeauth_bytes(m: &[u8], key: &[u8]) -> Result<[u8; 16], SodiumError> {
    if key.len() != 32 {
        return Err(SodiumError::invalid_argument("Key must be 32 bytes long."));
    }
    let mut state = Poly1305State::new(&key[0..32])?;
    state.update(m)?;
    state.finish()
}

/// Byte-level `ParagonIE_Sodium_Core_Poly1305::onetimeauth_verify($mac, $m, $key)`.
pub fn onetimeauth_verify_bytes(mac: &[u8], m: &[u8], key: &[u8]) -> Result<bool, SodiumError> {
    if key.len() < 32 {
        return Err(SodiumError::invalid_argument("Key must be 32 bytes long."));
    }
    let mut state = Poly1305State::new(&key[0..32])?;
    state.update(m)?;
    let calc = state.finish()?;
    let mac_sub = util::substr_bytes(mac, 0, Some(16));
    Ok(util::hash_equals_bytes(&calc, &mac_sub))
}

// --- PHP-level wrappers ---

pub fn onetimeauth(m: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let k_b = require_string(key, "String expected")?;
    if k_b.len() != 32 {
        return Err(SodiumError::invalid_argument("Key must be 32 bytes long."));
    }
    let m_b = require_string(m, "String expected")?;
    Ok(onetimeauth_bytes(m_b, k_b)?.to_vec())
}

pub fn onetimeauth_verify(mac: &Value, m: &Value, key: &Value) -> Result<bool, SodiumError> {
    let k_b = require_string(key, "String expected")?;
    if k_b.len() < 32 {
        return Err(SodiumError::invalid_argument("Key must be 32 bytes long."));
    }
    let m_b = require_string(m, "String expected")?;
    let mut state = Poly1305State::new(&k_b[0..32])?;
    state.update(m_b)?;
    let calc = state.finish()?;
    let mac_b = require_string(mac, "String expected")?;
    let mac_sub = util::substr_bytes(mac_b, 0, Some(16));
    Ok(util::hash_equals_bytes(&calc, &mac_sub))
}
