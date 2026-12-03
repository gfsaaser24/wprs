//! Port of `ParagonIE_Sodium_Core_BLAKE2b`
//! (`wp-includes/sodium_compat/src/Core/BLAKE2b.php`).

use super::{SodiumError, util};
use wprs_php::Value;

pub const BLOCKBYTES: usize = 128;
pub const OUTBYTES: usize = 64;
pub const KEYBYTES: usize = 64;

pub const IV: [[u32; 2]; 8] = [
    [0x6a09_e667, 0xf3bc_c908],
    [0xbb67_ae85, 0x84ca_a73b],
    [0x3c6e_f372, 0xfe94_f82b],
    [0xa54f_f53a, 0x5f1d_36f1],
    [0x510e_527f, 0xade6_82d1],
    [0x9b05_688c, 0x2b3e_6c1f],
    [0x1f83_d9ab, 0xfb41_bd6b],
    [0x5be0_cd19, 0x137e_2179],
];

pub const SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];

/// `[high, low]` 32-bit word pair matching `BLAKE2b::new64($high, $low)`.
pub type Word64 = [u32; 2];

#[inline]
pub fn new64(high: i64, low: i64) -> Word64 {
    [(high & 0xffff_ffff) as u32, (low & 0xffff_ffff) as u32]
}

#[inline]
pub fn to64(num: &Value) -> Word64 {
    let (hi, lo) = util::numeric_to_64bit_integer(num);
    new64(hi, lo)
}

#[inline]
pub fn add64(x: Word64, y: Word64) -> Word64 {
    let l = x[1].wrapping_add(y[1]);
    let carry = u32::from(l < x[1]);
    [x[0].wrapping_add(y[0]).wrapping_add(carry), l]
}

#[inline]
pub fn add364(x: Word64, y: Word64, z: Word64) -> Word64 {
    add64(x, add64(y, z))
}

#[inline]
pub fn xor64(x: Word64, y: Word64) -> Word64 {
    [x[0] ^ y[0], x[1] ^ y[1]]
}

/// `ParagonIE_Sodium_Core_BLAKE2b::rotr64($x, $c)`
pub fn rotr64(mut x: Word64, mut c: i64) -> Word64 {
    if c >= 64 {
        c %= 64;
    }
    if c >= 32 {
        x.swap(0, 1);
        c -= 32;
    }
    if c == 0 {
        return x;
    }
    let mut l0: i64 = 0;
    let c = 64 - c;
    let x0 = i64::from(x[0]);
    let x1 = i64::from(x[1]);
    let h0 = if c < 32 {
        l0 = x1.wrapping_shl(c as u32);
        x0.wrapping_shl(c as u32) | (((x1 & ((1i64 << c) - 1)) << (32 - c)) >> (32 - c))
    } else {
        x1.wrapping_shl((c - 32) as u32)
    };
    let mut h1: i64 = 0;
    let c1 = 64 - c;
    let l1 = if c1 < 32 {
        h1 = x0 >> c1;
        (x1 >> c1) | ((x0 & ((1i64 << c1) - 1)) << (32 - c1))
    } else {
        x0 >> (c1 - 32)
    };
    new64(h0 | h1, l0 | l1)
}

/// `ParagonIE_Sodium_Core_BLAKE2b::flatten64($x)`
pub fn flatten64(x: Word64) -> i64 {
    let hi = i64::from(x[0]);
    let lo = i64::from(x[1]);
    // Exact PHP `(int) ($x[0] * 4294967296 + $x[1])` on 64-bit:
    // If hi <= 0x7fff_ffff, stays in signed i64; otherwise overflows to f64 then `(int)` casts.
    if hi <= 0x7fff_ffff {
        (hi << 32) + lo
    } else {
        Value::Float((hi as f64) * 4_294_967_296.0 + (lo as f64)).to_int()
    }
}

/// `ParagonIE_Sodium_Core_BLAKE2b::load64($x, $i)`
pub fn load64(buf: &[u8], i: usize) -> Word64 {
    let get = |idx: usize| u32::from(*buf.get(idx).unwrap_or(&0));
    let l = get(i) | (get(i + 1) << 8) | (get(i + 2) << 16) | (get(i + 3) << 24);
    let h = get(i + 4) | (get(i + 5) << 8) | (get(i + 6) << 16) | (get(i + 7) << 24);
    [h, l]
}

/// `ParagonIE_Sodium_Core_BLAKE2b::store64($x, $i, $u)`
pub fn store64(buf: &mut [u8], mut i: usize, mut u: Word64) {
    if buf.is_empty() {
        return;
    }
    let max_len = buf.len() - 1;
    for j in 0..8usize {
        let u_idx = ((7 - j) & 4) >> 2;
        if i <= max_len {
            buf[i] = (u[u_idx] & 0xff) as u8;
        }
        i += 1;
        if i > max_len {
            return;
        }
        u[u_idx] >>= 8;
    }
}

/// `ParagonIE_Sodium_Core_BLAKE2b::G($r, $i, $a, $b, $c, $d, $v, $m)`
#[allow(clippy::too_many_arguments)]
pub fn g_mix(
    r: usize,
    i: usize,
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    v: &mut [Word64; 16],
    m: &[Word64; 16],
) {
    v[a] = add364(v[a], v[b], m[SIGMA[r][i << 1]]);
    v[d] = rotr64(xor64(v[d], v[a]), 32);
    v[c] = add64(v[c], v[d]);
    v[b] = rotr64(xor64(v[b], v[c]), 24);
    v[a] = add364(v[a], v[b], m[SIGMA[r][(i << 1) + 1]]);
    v[d] = rotr64(xor64(v[d], v[a]), 16);
    v[c] = add64(v[c], v[d]);
    v[b] = rotr64(xor64(v[b], v[c]), 63);
}

/// Internal BLAKE2b context matching `ParagonIE_Sodium_Core_BLAKE2b::context()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blake2bContext {
    pub h: [Word64; 8],
    pub t: [Word64; 2],
    pub f: [Word64; 2],
    pub buf: [u8; 256],
    pub buflen: usize,
    pub last_node: u8,
}

impl Default for Blake2bContext {
    fn default() -> Self {
        Self::new()
    }
}

impl Blake2bContext {
    /// `ParagonIE_Sodium_Core_BLAKE2b::context()`
    pub fn new() -> Self {
        Self {
            h: IV,
            t: [[0, 0], [0, 0]],
            f: [[0, 0], [0, 0]],
            buf: [0u8; 256],
            buflen: 0,
            last_node: 0,
        }
    }

    /// `ParagonIE_Sodium_Core_BLAKE2b::init($key = null, $outlen = 64, $salt = null, $personal = null)`
    pub fn init(
        key: Option<&[u8]>,
        outlen: usize,
        salt: Option<&[u8]>,
        personal: Option<&[u8]>,
    ) -> Result<Self, SodiumError> {
        Self::init_inner(key, outlen, 0, salt, personal)
    }

    /// `init` for a PHP integer `$outlen`: negative values only change the low parameter word
    /// (`load64` ORs the full integer into it), exactly as the PHP does.
    pub fn init_signed(
        key: Option<&[u8]>,
        outlen: i64,
        salt: Option<&[u8]>,
        personal: Option<&[u8]>,
    ) -> Result<Self, SodiumError> {
        if outlen > 64 {
            return Self::init_inner(key, outlen as usize, 0, salt, personal);
        }
        let extra = (outlen as u32) & !0xff;
        Self::init_inner(key, (outlen & 0xff) as usize, extra, salt, personal)
    }

    fn init_inner(
        key: Option<&[u8]>,
        outlen: usize,
        extra_low: u32,
        salt: Option<&[u8]>,
        personal: Option<&[u8]>,
    ) -> Result<Self, SodiumError> {
        let klen = match key {
            Some(k) => {
                if k.len() > 64 {
                    return Err(SodiumError::sodium("Invalid key size"));
                }
                k.len()
            }
            None => 0,
        };
        if outlen > 64 && extra_low == 0 {
            return Err(SodiumError::sodium("Invalid output size"));
        }

        let mut ctx = Self::new();
        let mut p = [0u8; 64];
        p[0] = outlen as u8;
        p[1] = klen as u8;
        p[2] = 1;
        p[3] = 1;

        if let Some(s) = salt {
            for (i, slot) in p[32..48].iter_mut().enumerate() {
                *slot = *s.get(i).unwrap_or(&0);
            }
        }
        if let Some(pers) = personal {
            for (i, slot) in p[48..64].iter_mut().enumerate() {
                *slot = *pers.get(i).unwrap_or(&0);
            }
        }

        ctx.h[0] = xor64(ctx.h[0], load64(&p, 0));
        if extra_low != 0 {
            // bits of a negative `$outlen` above the first byte are OR-ed into the low word
            let l0 = u32::from(p[0])
                | (u32::from(p[1]) << 8)
                | (u32::from(p[2]) << 16)
                | (u32::from(p[3]) << 24);
            ctx.h[0][1] ^= extra_low & !l0;
        }
        if salt.is_some() || personal.is_some() {
            for (i, slot) in ctx.h.iter_mut().enumerate().skip(1) {
                *slot = xor64(*slot, load64(&p, i << 3));
            }
        }

        if let Some(k) = key
            && !k.is_empty()
        {
            let mut block = [0u8; 128];
            block[..k.len()].copy_from_slice(k);
            ctx.update(&block)?;
            ctx.buflen = 128;
        }
        Ok(ctx)
    }

    /// `ParagonIE_Sodium_Core_BLAKE2b::increment_counter($ctx, $inc)`
    pub fn increment_counter(&mut self, inc: i64) -> Result<(), SodiumError> {
        if inc < 0 {
            return Err(SodiumError::sodium(
                "Increasing by a negative number makes no sense.",
            ));
        }
        let t = to64(&Value::Int(inc));
        self.t[0] = add64(self.t[0], t);
        if flatten64(self.t[0]) < inc {
            self.t[1] = add64(self.t[1], [0, 1]);
        }
        Ok(())
    }

    /// `ParagonIE_Sodium_Core_BLAKE2b::compress($ctx, $buf)`
    pub fn compress(&mut self, buf: &[u8]) {
        let mut m = [[0u32; 2]; 16];
        for (i, slot) in m.iter_mut().enumerate() {
            *slot = load64(buf, i << 3);
        }

        let mut v = [[0u32; 2]; 16];
        v[..8].copy_from_slice(&self.h);
        v[8] = IV[0];
        v[9] = IV[1];
        v[10] = IV[2];
        v[11] = IV[3];
        v[12] = xor64(self.t[0], IV[4]);
        v[13] = xor64(self.t[1], IV[5]);
        v[14] = xor64(self.f[0], IV[6]);
        v[15] = xor64(self.f[1], IV[7]);

        for r in 0..12 {
            g_mix(r, 0, 0, 4, 8, 12, &mut v, &m);
            g_mix(r, 1, 1, 5, 9, 13, &mut v, &m);
            g_mix(r, 2, 2, 6, 10, 14, &mut v, &m);
            g_mix(r, 3, 3, 7, 11, 15, &mut v, &m);
            g_mix(r, 4, 0, 5, 10, 15, &mut v, &m);
            g_mix(r, 5, 1, 6, 11, 12, &mut v, &m);
            g_mix(r, 6, 2, 7, 8, 13, &mut v, &m);
            g_mix(r, 7, 3, 4, 9, 14, &mut v, &m);
        }

        for i in 0..8 {
            self.h[i] = xor64(self.h[i], xor64(v[i], v[i + 8]));
        }
    }

    /// `ParagonIE_Sodium_Core_BLAKE2b::update($ctx, $p, $plen)`
    pub fn update(&mut self, data: &[u8]) -> Result<(), SodiumError> {
        let mut offset = 0usize;
        let mut plen = data.len();
        while plen > 0 {
            let left = self.buflen;
            let fill = 256 - left;
            if plen > fill {
                self.buf[left..left + fill].copy_from_slice(&data[offset..offset + fill]);
                self.buflen += fill;
                self.increment_counter(128)?;
                let buf_copy = self.buf;
                self.compress(&buf_copy);
                self.buf.copy_within(128..256, 0);
                self.buflen -= 128;
                offset += fill;
                plen -= fill;
            } else {
                self.buf[left..left + plen].copy_from_slice(&data[offset..offset + plen]);
                self.buflen += plen;
                break;
            }
        }
        Ok(())
    }

    /// `ParagonIE_Sodium_Core_BLAKE2b::finish($ctx, $out)`
    pub fn finish(&mut self, outlen: usize) -> Result<Vec<u8>, SodiumError> {
        if self.buflen > 128 {
            self.increment_counter(128)?;
            let buf_copy = self.buf;
            self.compress(&buf_copy);
            self.buflen -= 128;
            if self.buflen > 128 {
                return Err(SodiumError::sodium(
                    "Failed to assert that buflen <= 128 bytes",
                ));
            }
            self.buf.copy_within(128..128 + self.buflen, 0);
        }

        self.increment_counter(self.buflen as i64)?;
        self.f[0] = [0xffff_ffff, 0xffff_ffff];
        self.buf[self.buflen..256].fill(0);
        let buf_copy = self.buf;
        self.compress(&buf_copy);

        let mut out = vec![0u8; outlen];
        if outlen > 0 {
            let mut i = ((outlen - 1) / 8) as isize;
            while i >= 0 {
                let idx = i as usize;
                store64(&mut out, idx << 3, self.h[idx]);
                i -= 1;
            }
        }
        Ok(out)
    }

    /// `ParagonIE_Sodium_Core_BLAKE2b::contextToString($ctx)`
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(384);
        for word in &self.h {
            out.extend_from_slice(&word[1].to_le_bytes());
            out.extend_from_slice(&word[0].to_le_bytes());
        }
        for pair in [&self.t, &self.f] {
            out.extend_from_slice(&pair[0][1].to_le_bytes());
            out.extend_from_slice(&pair[0][0].to_le_bytes());
            out.extend_from_slice(&pair[1][1].to_le_bytes());
            out.extend_from_slice(&pair[1][0].to_le_bytes());
        }
        out.extend_from_slice(&self.buf);
        out.extend_from_slice(&(self.buflen as u64).to_le_bytes());
        out.push(self.last_node);
        out.extend_from_slice(&[0u8; 23]);
        out
    }

    /// `ParagonIE_Sodium_Core_BLAKE2b::stringToContext($string)`
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SodiumError> {
        let mut ctx = Self::new();
        for (i, slot) in ctx.h.iter_mut().enumerate() {
            let hi = util::load_4_bytes(&util::substr_bytes(bytes, ((i << 3) + 4) as i64, Some(4)))?
                as u32;
            let lo =
                util::load_4_bytes(&util::substr_bytes(bytes, (i << 3) as i64, Some(4)))? as u32;
            *slot = [hi, lo];
        }
        for (idx, field) in [&mut ctx.t, &mut ctx.f].into_iter().enumerate() {
            let base = (idx << 4) as i64;
            let hi1 = util::load_4_bytes(&util::substr_bytes(bytes, 76 + base, Some(4)))? as u32;
            let lo1 = util::load_4_bytes(&util::substr_bytes(bytes, 72 + base, Some(4)))? as u32;
            let hi0 = util::load_4_bytes(&util::substr_bytes(bytes, 68 + base, Some(4)))? as u32;
            let lo0 = util::load_4_bytes(&util::substr_bytes(bytes, 64 + base, Some(4)))? as u32;
            field[1] = [hi1, lo1];
            field[0] = [hi0, lo0];
        }
        let buf_slice = util::substr_bytes(bytes, 96, Some(256));
        ctx.buf.fill(0);
        ctx.buf[..buf_slice.len()].copy_from_slice(&buf_slice);
        let mut buflen: i64 = 0;
        for i in 0..8usize {
            let b = bytes.get(352 + i).ok_or_else(|| {
                SodiumError::sodium("chrToInt() expects a string that is exactly 1 character long")
            })?;
            buflen |= i64::from(*b) << (i << 3);
        }
        ctx.buflen = buflen as usize;
        Ok(ctx)
    }
}

/// Convenience one-shot BLAKE2b hash.
pub fn hash(data: &[u8], key: Option<&[u8]>, outlen: usize) -> Result<Vec<u8>, SodiumError> {
    let mut ctx = Blake2bContext::init(key, outlen, None, None)?;
    ctx.update(data)?;
    ctx.finish(outlen)
}
