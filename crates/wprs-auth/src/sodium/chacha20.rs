//! Port of `ParagonIE_Sodium_Core_ChaCha20`, `ChaCha20_Ctx`, `ChaCha20_IetfCtx`,
//! `HChaCha20`, and `XChaCha20`
//! (`wp-includes/sodium_compat/src/Core/{ChaCha20,HChaCha20,XChaCha20}.php` and
//! `src/Core/ChaCha20/{Ctx,IetfCtx}.php`).

use super::{SodiumError, php_debug_type, php_shl, php_shr, require_string, util};
use wprs_php::{Key, Value};

/// Port of `ParagonIE_Sodium_Core_ChaCha20_Ctx` and `ChaCha20_IetfCtx`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChaCha20Ctx {
    pub container: [Option<i64>; 16],
}

impl ChaCha20Ctx {
    /// `ParagonIE_Sodium_Core_ChaCha20_Ctx::initCounter($ctr)`
    pub fn init_counter_bytes(ctr: &[u8]) -> Result<[u8; 8], SodiumError> {
        let len = ctr.len();
        if len > 8 {
            return Err(SodiumError::sodium("counter cannot be more than 8 bytes"));
        }
        let mut out = [0u8; 8];
        out[..len].copy_from_slice(ctr);
        Ok(out)
    }

    /// `new ParagonIE_Sodium_Core_ChaCha20_Ctx($key = '', $iv = '', $counter = '')`
    pub fn new(key: &[u8], iv: &[u8], counter: &[u8]) -> Result<Self, SodiumError> {
        if key.len() != 32 {
            return Err(SodiumError::invalid_argument(
                "ChaCha20 expects a 256-bit key.",
            ));
        }
        if iv.len() != 8 {
            return Err(SodiumError::invalid_argument(
                "ChaCha20 expects a 64-bit nonce.",
            ));
        }
        let mut c = [None; 16];
        c[0] = Some(0x6170_7865);
        c[1] = Some(0x3320_646e);
        c[2] = Some(0x7962_2d32);
        c[3] = Some(0x6b20_6574);
        for i in 0..8 {
            c[4 + i] = Some(util::load_4_bytes(&key[i * 4..i * 4 + 4])?);
        }
        let ctr = Self::init_counter_bytes(counter)?;
        c[12] = Some(util::load_4_bytes(&ctr[0..4])?);
        c[13] = Some(util::load_4_bytes(&ctr[4..8])?);
        c[14] = Some(util::load_4_bytes(&iv[0..4])?);
        c[15] = Some(util::load_4_bytes(&iv[4..8])?);
        Ok(Self { container: c })
    }

    /// `new ParagonIE_Sodium_Core_ChaCha20_IetfCtx($key = '', $iv = '', $counter = '')`
    pub fn new_ietf(key: &[u8], iv: &[u8], counter: &[u8]) -> Result<Self, SodiumError> {
        if iv.len() != 12 {
            return Err(SodiumError::invalid_argument(
                "ChaCha20 expects a 96-bit nonce in IETF mode.",
            ));
        }
        let ctr = Self::init_counter_bytes(counter)?;
        let mut ctx = Self::new(key, &iv[0..8], &ctr)?;
        ctx.container[12] = Some(util::load_4_bytes(&ctr[0..4])?);
        ctx.container[13] = Some(util::load_4_bytes(&iv[0..4])?);
        ctx.container[14] = Some(util::load_4_bytes(&iv[4..8])?);
        ctx.container[15] = Some(util::load_4_bytes(&iv[8..12])?);
        Ok(ctx)
    }

    pub fn offset_set(&mut self, offset: &Value, value: &Value) -> Result<(), SodiumError> {
        let idx = match offset {
            Value::Int(i) => *i,
            _ => return Err(SodiumError::invalid_argument("Expected an integer")),
        };
        let val = match value {
            Value::Int(i) => *i,
            _ => return Err(SodiumError::invalid_argument("Expected an integer")),
        };
        if !(0..16).contains(&idx) {
            return Err(SodiumError::runtime("Index invalid or out of range"));
        }
        self.container[idx as usize] = Some(val);
        Ok(())
    }

    pub fn offset_exists(&self, offset: &Value) -> bool {
        let idx = match offset {
            Value::Int(i) => *i,
            _ => return false,
        };
        if !(0..16).contains(&idx) {
            return false;
        }
        self.container[idx as usize].is_some()
    }

    pub fn offset_unset(&mut self, offset: &Value) -> Result<(), SodiumError> {
        let idx = offset.to_int();
        if !(0..16).contains(&idx) {
            return Err(SodiumError::runtime("Index invalid or out of range"));
        }
        self.container[idx as usize] = None;
        Ok(())
    }

    pub fn offset_get(&self, offset: &Value) -> Value {
        let idx = match offset {
            Value::Int(i) => *i,
            _ => return Value::Null,
        };
        if !(0..16).contains(&idx) {
            return Value::Null;
        }
        self.container[idx as usize].map_or(Value::Null, Value::Int)
    }
}

/// `ParagonIE_Sodium_Core_ChaCha20::rotate($v, $n)`
pub fn rotate_u32(v: i64, n: i64) -> Result<i64, SodiumError> {
    let v = v & 0xffff_ffff;
    let n = n & 31;
    let left = php_shl(v, n)?;
    let right = php_shr(v, 32 - n)?;
    Ok(0xffff_ffff & (left | right))
}

#[inline]
fn rotl32(v: u32, n: u32) -> u32 {
    v.rotate_left(n)
}

/// `ParagonIE_Sodium_Core_ChaCha20::quarterRound($a, $b, $c, $d)`
pub fn quarter_round_words(a: i64, b: i64, c: i64, d: i64) -> [i64; 4] {
    let mut a = a as u32;
    let mut b = b as u32;
    let mut c = c as u32;
    let mut d = d as u32;

    a = a.wrapping_add(b);
    d = rotl32(d ^ a, 16);

    c = c.wrapping_add(d);
    b = rotl32(b ^ c, 12);

    a = a.wrapping_add(b);
    d = rotl32(d ^ a, 8);

    c = c.wrapping_add(d);
    b = rotl32(b ^ c, 7);

    [i64::from(a), i64::from(b), i64::from(c), i64::from(d)]
}

#[inline]
fn qr_u32(x: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    x[a] = x[a].wrapping_add(x[b]);
    x[d] = rotl32(x[d] ^ x[a], 16);

    x[c] = x[c].wrapping_add(x[d]);
    x[b] = rotl32(x[b] ^ x[c], 12);

    x[a] = x[a].wrapping_add(x[b]);
    x[d] = rotl32(x[d] ^ x[a], 8);

    x[c] = x[c].wrapping_add(x[d]);
    x[b] = rotl32(x[b] ^ x[c], 7);
}

/// Byte-level `ParagonIE_Sodium_Core_ChaCha20::encryptBytes($ctx, $message = '')`.
pub fn encrypt_bytes(ctx: &mut ChaCha20Ctx, message: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut j = [0i64; 16];
    for (slot, src) in j.iter_mut().zip(ctx.container.iter()) {
        *slot = src.unwrap_or(0);
    }

    let mut out = Vec::with_capacity(message.len());
    let mut offset = 0usize;
    let mut bytes = message.len();

    loop {
        let mut msg_block = [0u8; 64];
        if bytes < 64 {
            msg_block[..bytes].copy_from_slice(&message[offset..offset + bytes]);
        } else {
            msg_block.copy_from_slice(&message[offset..offset + 64]);
        }

        let mut x = [0u32; 16];
        for i in 0..16 {
            x[i] = j[i] as u32;
        }

        for _ in 0..10 {
            qr_u32(&mut x, 0, 4, 8, 12);
            qr_u32(&mut x, 1, 5, 9, 13);
            qr_u32(&mut x, 2, 6, 10, 14);
            qr_u32(&mut x, 3, 7, 11, 15);
            qr_u32(&mut x, 0, 5, 10, 15);
            qr_u32(&mut x, 1, 6, 11, 12);
            qr_u32(&mut x, 2, 7, 8, 13);
            qr_u32(&mut x, 3, 4, 9, 14);
        }

        // Exact match with PHP: `++$j12; if ($j12 & 0xf0000000) throw Overflow;`
        j[12] = j[12].wrapping_add(1);
        if (j[12] & 0xf000_0000) != 0 {
            return Err(SodiumError::sodium("Overflow"));
        }

        let mut block = [0u8; 64];
        for i in 0..16 {
            let m_word = u32::from_le_bytes([
                msg_block[i * 4],
                msg_block[i * 4 + 1],
                msg_block[i * 4 + 2],
                msg_block[i * 4 + 3],
            ]);
            let added = x[i].wrapping_add(if i == 12 {
                j[12].wrapping_sub(1) as u32
            } else {
                j[i] as u32
            });
            let c_word = (added ^ m_word).to_le_bytes();
            block[i * 4..i * 4 + 4].copy_from_slice(&c_word);
        }

        if bytes < 64 {
            out.extend_from_slice(&block[..bytes]);
            break;
        }
        out.extend_from_slice(&block);
        bytes -= 64;
        if bytes == 0 {
            break;
        }
        offset += 64;
    }

    ctx.container[12] = Some(j[12]);
    ctx.container[13] = Some(j[13]);
    Ok(out)
}

/// Byte-level `ParagonIE_Sodium_Core_ChaCha20::stream`.
pub fn stream_bytes(len: i64, nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut ctx = ChaCha20Ctx::new(key, nonce, b"")?;
    if len < 0 {
        return Err(SodiumError::value_error(
            "str_repeat(): Argument #2 ($times) must be greater than or equal to 0",
        ));
    }
    let zeros = vec![0u8; len as usize];
    encrypt_bytes(&mut ctx, &zeros)
}

/// Byte-level `ParagonIE_Sodium_Core_ChaCha20::ietfStream`.
pub fn ietf_stream_bytes(len: i64, nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut ctx = ChaCha20Ctx::new_ietf(key, nonce, b"")?;
    if len < 0 {
        return Err(SodiumError::value_error(
            "str_repeat(): Argument #2 ($times) must be greater than or equal to 0",
        ));
    }
    let zeros = vec![0u8; len as usize];
    encrypt_bytes(&mut ctx, &zeros)
}

/// Byte-level `ParagonIE_Sodium_Core_ChaCha20::streamXorIc`.
pub fn stream_xor_ic_bytes(
    message: &[u8],
    nonce: &[u8],
    key: &[u8],
    ic: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let mut ctx = ChaCha20Ctx::new(key, nonce, ic)?;
    encrypt_bytes(&mut ctx, message)
}

/// Byte-level `ParagonIE_Sodium_Core_ChaCha20::ietfStreamXorIc`.
pub fn ietf_stream_xor_ic_bytes(
    message: &[u8],
    nonce: &[u8],
    key: &[u8],
    ic: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let mut ctx = ChaCha20Ctx::new_ietf(key, nonce, ic)?;
    encrypt_bytes(&mut ctx, message)
}

/// Byte-level `ParagonIE_Sodium_Core_HChaCha20::hChaCha20Bytes(array $ctx)`.
pub fn hchacha20_core(ctx: [u32; 16]) -> [u8; 32] {
    let mut x = ctx;
    for _ in 0..10 {
        qr_u32(&mut x, 0, 4, 8, 12);
        qr_u32(&mut x, 1, 5, 9, 13);
        qr_u32(&mut x, 2, 6, 10, 14);
        qr_u32(&mut x, 3, 7, 11, 15);
        qr_u32(&mut x, 0, 5, 10, 15);
        qr_u32(&mut x, 1, 6, 11, 12);
        qr_u32(&mut x, 2, 7, 8, 13);
        qr_u32(&mut x, 3, 4, 9, 14);
    }
    let words = [x[0], x[1], x[2], x[3], x[12], x[13], x[14], x[15]];
    let mut out = [0u8; 32];
    for (i, w) in words.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

/// Byte-level `ParagonIE_Sodium_Core_HChaCha20::hChaCha20($in, $key, $c = null)`.
pub fn hchacha20_bytes(
    input: &[u8],
    key: &[u8],
    c: Option<&[u8]>,
) -> Result<[u8; 32], SodiumError> {
    if input.len() != 16 {
        return Err(SodiumError::sodium("Argument 1 must be 16 bytes"));
    }
    if key.len() != 32 {
        return Err(SodiumError::sodium("Argument 2 must be 32 bytes"));
    }
    let mut ctx = [0u32; 16];
    match c {
        None => {
            ctx[0] = 0x6170_7865;
            ctx[1] = 0x3320_646e;
            ctx[2] = 0x7962_2d32;
            ctx[3] = 0x6b20_6574;
        }
        Some(cb) => {
            for (i, slot) in ctx.iter_mut().enumerate().take(4) {
                *slot =
                    util::load_4_bytes(&util::substr_bytes(cb, (i * 4) as i64, Some(4)))? as u32;
            }
        }
    }
    for i in 0..8 {
        ctx[4 + i] = util::load_4_bytes(&key[i * 4..i * 4 + 4])? as u32;
    }
    for i in 0..4 {
        ctx[12 + i] = util::load_4_bytes(&input[i * 4..i * 4 + 4])? as u32;
    }
    Ok(hchacha20_core(ctx))
}

/// Byte-level `ParagonIE_Sodium_Core_XChaCha20::stream`.
pub fn xchacha20_stream_bytes(len: i64, nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if nonce.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let subkey = hchacha20_bytes(&nonce[0..16], key, None)?;
    stream_bytes(len, &nonce[16..24], &subkey)
}

/// Byte-level `ParagonIE_Sodium_Core_XChaCha20::ietfStream`.
pub fn xchacha20_ietf_stream_bytes(
    len: i64,
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    if nonce.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let subkey = hchacha20_bytes(&nonce[0..16], key, None)?;
    let mut ietf_nonce = [0u8; 12];
    ietf_nonce[4..12].copy_from_slice(&nonce[16..24]);
    ietf_stream_bytes(len, &ietf_nonce, &subkey)
}

/// Byte-level `ParagonIE_Sodium_Core_XChaCha20::streamXorIc`.
pub fn xchacha20_stream_xor_ic_bytes(
    message: &[u8],
    nonce: &[u8],
    key: &[u8],
    ic: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    if nonce.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let subkey = hchacha20_bytes(&nonce[0..16], key, None)?;
    stream_xor_ic_bytes(message, &nonce[16..24], &subkey, ic)
}

/// Byte-level `ParagonIE_Sodium_Core_XChaCha20::ietfStreamXorIc`.
pub fn xchacha20_ietf_stream_xor_ic_bytes(
    message: &[u8],
    nonce: &[u8],
    key: &[u8],
    ic: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    if nonce.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let subkey = hchacha20_bytes(&nonce[0..16], key, None)?;
    let mut ietf_nonce = [0u8; 12];
    ietf_nonce[4..12].copy_from_slice(&nonce[16..24]);
    ietf_stream_xor_ic_bytes(message, &ietf_nonce, &subkey, ic)
}

// --- PHP-level wrappers ---

pub fn rotate(v: &Value, n: &Value) -> Result<i64, SodiumError> {
    rotate_u32(v.to_int(), n.to_int())
}

pub fn quarter_round(a: &Value, b: &Value, c: &Value, d: &Value) -> Vec<i64> {
    quarter_round_words(a.to_int(), b.to_int(), c.to_int(), d.to_int()).to_vec()
}

pub fn stream(len: &Value, nonce: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let k_b = require_string(key, "String expected")?;
    let n_b = require_string(nonce, "String expected")?;
    stream_bytes(len.to_int(), n_b, k_b)
}

pub fn ietf_stream(len: &Value, nonce: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let n_b = require_string(nonce, "String expected")?;
    if n_b.len() != 12 {
        return Err(SodiumError::invalid_argument(
            "ChaCha20 expects a 96-bit nonce in IETF mode.",
        ));
    }
    let k_b = require_string(key, "String expected")?;
    ietf_stream_bytes(len.to_int(), n_b, k_b)
}

pub fn stream_xor_ic(
    message: &Value,
    nonce: &Value,
    key: &Value,
    ic: Option<&Value>,
) -> Result<Vec<u8>, SodiumError> {
    let k_b = require_string(key, "String expected")?;
    let n_b = require_string(nonce, "String expected")?;
    let ic_b = match ic {
        None => &[][..],
        Some(v) => require_string(v, "String expected")?,
    };
    let mut ctx = ChaCha20Ctx::new(k_b, n_b, ic_b)?;
    let m_b = require_string(message, "String expected")?;
    encrypt_bytes(&mut ctx, m_b)
}

pub fn ietf_stream_xor_ic(
    message: &Value,
    nonce: &Value,
    key: &Value,
    ic: Option<&Value>,
) -> Result<Vec<u8>, SodiumError> {
    let n_b = require_string(nonce, "String expected")?;
    if n_b.len() != 12 {
        return Err(SodiumError::invalid_argument(
            "ChaCha20 expects a 96-bit nonce in IETF mode.",
        ));
    }
    let ic_b = match ic {
        None => &[][..],
        Some(v) => require_string(v, "String expected")?,
    };
    let k_b = require_string(key, "String expected")?;
    let mut ctx = ChaCha20Ctx::new_ietf(k_b, n_b, ic_b)?;
    let m_b = require_string(message, "String expected")?;
    encrypt_bytes(&mut ctx, m_b)
}

pub fn hchacha20(input: &Value, key: &Value, c: Option<&Value>) -> Result<Vec<u8>, SodiumError> {
    let in_b = require_string(input, "String expected")?;
    if in_b.len() != 16 {
        return Err(SodiumError::sodium("Argument 1 must be 16 bytes"));
    }
    let k_b = require_string(key, "String expected")?;
    if k_b.len() != 32 {
        return Err(SodiumError::sodium("Argument 2 must be 32 bytes"));
    }
    let c_b = match c {
        None | Some(Value::Null) => None,
        Some(v) => Some(require_string(v, "String expected")?),
    };
    Ok(hchacha20_bytes(in_b, k_b, c_b)?.to_vec())
}

pub fn hchacha20_bytes_php(ctx: &Value) -> Result<Vec<u8>, SodiumError> {
    let arr = match ctx {
        Value::Array(a) => a,
        other => {
            return Err(SodiumError::type_error(format!(
                "ParagonIE_Sodium_Core_HChaCha20::hChaCha20Bytes(): Argument #1 ($ctx) must be of type array, {} given",
                php_debug_type(other)
            )));
        }
    };
    let mut words = [0u32; 16];
    for (idx, slot) in words.iter_mut().enumerate() {
        *slot = arr.get(&Key::Int(idx as i64)).map_or(0, Value::to_int) as u32;
    }
    Ok(hchacha20_core(words).to_vec())
}

pub fn xchacha20_stream(len: &Value, nonce: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let n_b = require_string(nonce, "String expected")?;
    if n_b.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let k_b = require_string(key, "String expected")?;
    xchacha20_stream_bytes(len.to_int(), n_b, k_b)
}

pub fn xchacha20_ietf_stream(
    len: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Vec<u8>, SodiumError> {
    let n_b = require_string(nonce, "String expected")?;
    if n_b.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let k_b = require_string(key, "String expected")?;
    xchacha20_ietf_stream_bytes(len.to_int(), n_b, k_b)
}

pub fn xchacha20_stream_xor_ic(
    message: &Value,
    nonce: &Value,
    key: &Value,
    ic: Option<&Value>,
) -> Result<Vec<u8>, SodiumError> {
    let n_b = require_string(nonce, "String expected")?;
    if n_b.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let k_b = require_string(key, "String expected")?;
    let ic_b = match ic {
        None => &[][..],
        Some(v) => require_string(v, "String expected")?,
    };
    let subkey = hchacha20_bytes(&n_b[0..16], k_b, None)?;
    let mut ctx = ChaCha20Ctx::new(&subkey, &n_b[16..24], ic_b)?;
    let m_b = require_string(message, "String expected")?;
    encrypt_bytes(&mut ctx, m_b)
}

pub fn xchacha20_ietf_stream_xor_ic(
    message: &Value,
    nonce: &Value,
    key: &Value,
    ic: Option<&Value>,
) -> Result<Vec<u8>, SodiumError> {
    let n_b = require_string(nonce, "String expected")?;
    if n_b.len() != 24 {
        return Err(SodiumError::sodium("Nonce must be 24 bytes long"));
    }
    let k_b = require_string(key, "String expected")?;
    let ic_b = match ic {
        None => &[][..],
        Some(v) => require_string(v, "String expected")?,
    };
    let subkey = hchacha20_bytes(&n_b[0..16], k_b, None)?;
    let mut ietf_nonce = [0u8; 12];
    ietf_nonce[4..12].copy_from_slice(&n_b[16..24]);
    let mut ctx = ChaCha20Ctx::new_ietf(&subkey, &ietf_nonce, ic_b)?;
    let m_b = require_string(message, "String expected")?;
    encrypt_bytes(&mut ctx, m_b)
}
