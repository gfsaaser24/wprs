//! Port of `ParagonIE_Sodium_Core_Salsa20`, `ParagonIE_Sodium_Core_HSalsa20`,
//! and `ParagonIE_Sodium_Core_XSalsa20`
//! (`wp-includes/sodium_compat/src/Core/{Salsa20,HSalsa20,XSalsa20}.php`).

use super::{SodiumError, php_shl, php_shr, require_string, util};
use wprs_php::Value;

pub const ROUNDS: usize = 20;

/// 32-bit left rotation matching `ParagonIE_Sodium_Core_Salsa20::rotate($u, $c)`.
pub fn rotate_u32(u: i64, c: i64) -> Result<i64, SodiumError> {
    let u = u & 0xffff_ffff;
    let c = c % 32;
    let left = php_shl(u, c)?;
    let right = php_shr(u, 32 - c)?;
    Ok(0xffff_ffff & (left | right))
}

#[inline]
fn rotl32(u: u32, c: u32) -> u32 {
    u.rotate_left(c)
}

fn salsa20_rounds(x: &mut [u32; 16]) {
    for _ in (0..ROUNDS).step_by(2) {
        x[4] ^= rotl32(x[0].wrapping_add(x[12]), 7);
        x[8] ^= rotl32(x[4].wrapping_add(x[0]), 9);
        x[12] ^= rotl32(x[8].wrapping_add(x[4]), 13);
        x[0] ^= rotl32(x[12].wrapping_add(x[8]), 18);

        x[9] ^= rotl32(x[5].wrapping_add(x[1]), 7);
        x[13] ^= rotl32(x[9].wrapping_add(x[5]), 9);
        x[1] ^= rotl32(x[13].wrapping_add(x[9]), 13);
        x[5] ^= rotl32(x[1].wrapping_add(x[13]), 18);

        x[14] ^= rotl32(x[10].wrapping_add(x[6]), 7);
        x[2] ^= rotl32(x[14].wrapping_add(x[10]), 9);
        x[6] ^= rotl32(x[2].wrapping_add(x[14]), 13);
        x[10] ^= rotl32(x[6].wrapping_add(x[2]), 18);

        x[3] ^= rotl32(x[15].wrapping_add(x[11]), 7);
        x[7] ^= rotl32(x[3].wrapping_add(x[15]), 9);
        x[11] ^= rotl32(x[7].wrapping_add(x[3]), 13);
        x[15] ^= rotl32(x[11].wrapping_add(x[7]), 18);

        x[1] ^= rotl32(x[0].wrapping_add(x[3]), 7);
        x[2] ^= rotl32(x[1].wrapping_add(x[0]), 9);
        x[3] ^= rotl32(x[2].wrapping_add(x[1]), 13);
        x[0] ^= rotl32(x[3].wrapping_add(x[2]), 18);

        x[6] ^= rotl32(x[5].wrapping_add(x[4]), 7);
        x[7] ^= rotl32(x[6].wrapping_add(x[5]), 9);
        x[4] ^= rotl32(x[7].wrapping_add(x[6]), 13);
        x[5] ^= rotl32(x[4].wrapping_add(x[7]), 18);

        x[11] ^= rotl32(x[10].wrapping_add(x[9]), 7);
        x[8] ^= rotl32(x[11].wrapping_add(x[10]), 9);
        x[9] ^= rotl32(x[8].wrapping_add(x[11]), 13);
        x[10] ^= rotl32(x[9].wrapping_add(x[8]), 18);

        x[12] ^= rotl32(x[15].wrapping_add(x[14]), 7);
        x[13] ^= rotl32(x[12].wrapping_add(x[15]), 9);
        x[14] ^= rotl32(x[13].wrapping_add(x[12]), 13);
        x[15] ^= rotl32(x[14].wrapping_add(x[13]), 18);
    }
}

fn load_u32(slice: &[u8], off: i64) -> Result<u32, SodiumError> {
    Ok(util::load_4_bytes(&util::substr_bytes(slice, off, Some(4)))? as u32)
}

/// Byte-level `ParagonIE_Sodium_Core_Salsa20::core_salsa20($in, $k, $c = null)`.
pub fn core_salsa20_bytes(
    input: &[u8],
    key: &[u8],
    c: Option<&[u8]>,
) -> Result<[u8; 64], SodiumError> {
    if key.len() < 32 {
        return Err(SodiumError::range("Key must be 32 bytes long"));
    }
    let mut j = [0u32; 16];
    match c {
        None => {
            j[0] = 0x6170_7865;
            j[5] = 0x3320_646e;
            j[10] = 0x7962_2d32;
            j[15] = 0x6b20_6574;
        }
        Some(cb) => {
            j[0] = load_u32(cb, 0)?;
            j[5] = load_u32(cb, 4)?;
            j[10] = load_u32(cb, 8)?;
            j[15] = load_u32(cb, 12)?;
        }
    }
    j[1] = load_u32(key, 0)?;
    j[2] = load_u32(key, 4)?;
    j[3] = load_u32(key, 8)?;
    j[4] = load_u32(key, 12)?;
    j[6] = load_u32(input, 0)?;
    j[7] = load_u32(input, 4)?;
    j[8] = load_u32(input, 8)?;
    j[9] = load_u32(input, 12)?;
    j[11] = load_u32(key, 16)?;
    j[12] = load_u32(key, 20)?;
    j[13] = load_u32(key, 24)?;
    j[14] = load_u32(key, 28)?;

    let mut x = j;
    salsa20_rounds(&mut x);

    let mut out = [0u8; 64];
    for i in 0..16 {
        let word = x[i].wrapping_add(j[i]).to_le_bytes();
        out[i * 4..i * 4 + 4].copy_from_slice(&word);
    }
    Ok(out)
}

/// Byte-level `ParagonIE_Sodium_Core_Salsa20::salsa20($len, $nonce, $key)`.
pub fn salsa20_bytes(len: i64, nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if key.len() != 32 {
        return Err(SodiumError::range("Key must be 32 bytes long"));
    }
    let mut block_in = util::substr_bytes(nonce, 0, Some(8));
    block_in.extend_from_slice(&[0u8; 8]);
    let mut rem = len;
    let mut out = Vec::with_capacity(len.max(0) as usize);
    while rem >= 64 {
        let block = core_salsa20_bytes(&block_in, key, None)?;
        out.extend_from_slice(&block);
        let mut u: u32 = 1;
        for i in 8..16 {
            if i >= block_in.len() {
                return Err(SodiumError::sodium(
                    "chrToInt() expects a string that is exactly 1 character long",
                ));
            }
            u += u32::from(block_in[i]);
            block_in[i] = (u & 0xff) as u8;
            u >>= 8;
        }
        rem -= 64;
    }
    if rem > 0 {
        let block = core_salsa20_bytes(&block_in, key, None)?;
        out.extend_from_slice(&block[..rem as usize]);
    }
    Ok(out)
}

/// Byte-level `ParagonIE_Sodium_Core_Salsa20::salsa20_xor_ic($m, $n, $ic, $k)`.
pub fn salsa20_xor_ic_bytes(
    m: &[u8],
    nonce: &[u8],
    ic: i64,
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    if m.is_empty() {
        return Ok(Vec::new());
    }
    let kcopy = util::substr_bytes(key, 0, Some(32));
    let mut block_in = util::substr_bytes(nonce, 0, Some(8));
    block_in.extend_from_slice(&util::store64_le_bytes(ic));

    let mut out = Vec::with_capacity(m.len());
    let mut offset = 0usize;
    let mut mlen = m.len();
    while mlen >= 64 {
        let block = core_salsa20_bytes(&block_in, &kcopy, None)?;
        for i in 0..64 {
            out.push(m[offset + i] ^ block[i]);
        }
        let mut u: u32 = 1;
        for i in 8..16 {
            if i >= block_in.len() {
                return Err(SodiumError::sodium(
                    "chrToInt() expects a string that is exactly 1 character long",
                ));
            }
            u += u32::from(block_in[i]);
            block_in[i] = (u & 0xff) as u8;
            u >>= 8;
        }
        offset += 64;
        mlen -= 64;
    }
    if mlen > 0 {
        let block = core_salsa20_bytes(&block_in, &kcopy, None)?;
        for i in 0..mlen {
            out.push(m[offset + i] ^ block[i]);
        }
    }
    Ok(out)
}

/// Byte-level `ParagonIE_Sodium_Core_Salsa20::salsa20_xor($message, $nonce, $key)`.
pub fn salsa20_xor_bytes(message: &[u8], nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let stream = salsa20_bytes(message.len() as i64, nonce, key)?;
    Ok(util::xor_bytes(message, &stream))
}

/// Byte-level `ParagonIE_Sodium_Core_HSalsa20::hsalsa20($in, $k, $c = null)`.
pub fn hsalsa20_bytes(input: &[u8], key: &[u8], c: Option<&[u8]>) -> Result<[u8; 32], SodiumError> {
    let mut x = [0u32; 16];
    match c {
        None => {
            x[0] = 0x6170_7865;
            x[5] = 0x3320_646e;
            x[10] = 0x7962_2d32;
            x[15] = 0x6b20_6574;
        }
        Some(cb) => {
            x[0] = load_u32(cb, 0)?;
            x[5] = load_u32(cb, 4)?;
            x[10] = load_u32(cb, 8)?;
            x[15] = load_u32(cb, 12)?;
        }
    }
    x[1] = load_u32(key, 0)?;
    x[2] = load_u32(key, 4)?;
    x[3] = load_u32(key, 8)?;
    x[4] = load_u32(key, 12)?;
    x[11] = load_u32(key, 16)?;
    x[12] = load_u32(key, 20)?;
    x[13] = load_u32(key, 24)?;
    x[14] = load_u32(key, 28)?;
    x[6] = load_u32(input, 0)?;
    x[7] = load_u32(input, 4)?;
    x[8] = load_u32(input, 8)?;
    x[9] = load_u32(input, 12)?;

    salsa20_rounds(&mut x);

    let words = [x[0], x[5], x[10], x[15], x[6], x[7], x[8], x[9]];
    let mut out = [0u8; 32];
    for (i, w) in words.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    Ok(out)
}

/// Byte-level `ParagonIE_Sodium_Core_XSalsa20::xsalsa20($len, $nonce, $key)`.
pub fn xsalsa20_bytes(len: i64, nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let subnonce = util::substr_bytes(nonce, 16, Some(8));
    let subkey = hsalsa20_bytes(nonce, key, None)?;
    salsa20_bytes(len, &subnonce, &subkey)
}

/// Byte-level `ParagonIE_Sodium_Core_XSalsa20::xsalsa20_xor($message, $nonce, $key)`.
pub fn xsalsa20_xor_bytes(
    message: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let stream = xsalsa20_bytes(message.len() as i64, nonce, key)?;
    Ok(util::xor_bytes(message, &stream))
}

// --- PHP-level wrappers ---

pub fn rotate(u: &Value, c: &Value) -> Result<i64, SodiumError> {
    rotate_u32(u.to_int(), c.to_int())
}

pub fn core_salsa20(input: &Value, key: &Value, c: Option<&Value>) -> Result<Vec<u8>, SodiumError> {
    let k_b = require_string(key, "String expected")?;
    let c_b = match c {
        None | Some(Value::Null) => None,
        Some(v) => Some(require_string(v, "String expected")?),
    };
    if k_b.len() < 32 {
        return Err(SodiumError::range("Key must be 32 bytes long"));
    }
    let in_b = require_string(input, "String expected")?;
    Ok(core_salsa20_bytes(in_b, k_b, c_b)?.to_vec())
}

pub fn salsa20(len: &Value, nonce: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let k_b = require_string(key, "String expected")?;
    if k_b.len() != 32 {
        return Err(SodiumError::range("Key must be 32 bytes long"));
    }
    let n_b = require_string(nonce, "String expected")?;
    salsa20_bytes(len.to_int(), n_b, k_b)
}

pub fn salsa20_xor_ic(
    m: &Value,
    nonce: &Value,
    ic: &Value,
    key: &Value,
) -> Result<Vec<u8>, SodiumError> {
    let m_b = require_string(m, "String expected")?;
    if m_b.is_empty() {
        return Ok(Vec::new());
    }
    let k_b = require_string(key, "String expected")?;
    let n_b = require_string(nonce, "String expected")?;
    // Match `store64_le($ic)` validation
    let _ = util::store64_le(ic)?;
    salsa20_xor_ic_bytes(m_b, n_b, ic.to_int(), k_b)
}

pub fn salsa20_xor(message: &Value, nonce: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let m_b = require_string(message, "String expected")?;
    let k_b = require_string(key, "String expected")?;
    if k_b.len() != 32 {
        return Err(SodiumError::range("Key must be 32 bytes long"));
    }
    let n_b = require_string(nonce, "String expected")?;
    salsa20_xor_bytes(m_b, n_b, k_b)
}

pub fn hsalsa20(input: &Value, key: &Value, c: Option<&Value>) -> Result<Vec<u8>, SodiumError> {
    let c_b = match c {
        None | Some(Value::Null) => None,
        Some(v) => Some(require_string(v, "String expected")?),
    };
    let k_b = require_string(key, "String expected")?;
    let in_b = require_string(input, "String expected")?;
    Ok(hsalsa20_bytes(in_b, k_b, c_b)?.to_vec())
}

pub fn xsalsa20(len: &Value, nonce: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let n_b = require_string(nonce, "String expected")?;
    let k_b = require_string(key, "String expected")?;
    xsalsa20_bytes(len.to_int(), n_b, k_b)
}

pub fn xsalsa20_xor(message: &Value, nonce: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let m_b = require_string(message, "String expected")?;
    let n_b = require_string(nonce, "String expected")?;
    let k_b = require_string(key, "String expected")?;
    xsalsa20_xor_bytes(m_b, n_b, k_b)
}
