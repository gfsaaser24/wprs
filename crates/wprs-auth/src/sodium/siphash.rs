//! Port of `ParagonIE_Sodium_Core_SipHash`
//! (`wp-includes/sodium_compat/src/Core/SipHash.php`).

use super::{SodiumError, php_debug_type, require_string, util};
use wprs_php::{Key, Value};

/// Add two 32-bit `[high, low]` pairs representing 64-bit unsigned integers.
pub fn add_words(a: [i64; 2], b: [i64; 2]) -> [i64; 2] {
    let x1 = a[1].wrapping_add(b[1]);
    let c = x1 >> 32;
    let x0 = a[0].wrapping_add(b[0]).wrapping_add(c);
    [x0 & 0xffff_ffff, x1 & 0xffff_ffff]
}

/// Rotate a 64-bit integer split into `[high, low]` 32-bit words left by `c` bits.
pub fn rotl_64_words(mut int0: i64, mut int1: i64, mut c: i64) -> [i64; 2] {
    int0 &= 0xffff_ffff;
    int1 &= 0xffff_ffff;
    c &= 63;
    if c == 32 {
        return [int1, int0];
    }
    if c > 31 {
        std::mem::swap(&mut int0, &mut int1);
        c &= 31;
    }
    if c == 0 {
        return [int0, int1];
    }
    let shift = c as u32;
    [
        0xffff_ffff & ((int0 << shift) | (int1 >> (32 - shift))),
        0xffff_ffff & ((int1 << shift) | (int0 >> (32 - shift))),
    ]
}

/// One SipRound on the 8-word (4 x 64-bit) state `[v0_hi, v0_lo, ..., v3_hi, v3_lo]`.
pub fn sip_round_words(mut v: [i64; 8]) -> [i64; 8] {
    // v0 += v1
    [v[0], v[1]] = add_words([v[0], v[1]], [v[2], v[3]]);
    // v1 = ROTL(v1, 13)
    [v[2], v[3]] = rotl_64_words(v[2], v[3], 13);
    // v1 ^= v0
    v[2] ^= v[0];
    v[3] ^= v[1];
    // v0 = ROTL(v0, 32)
    [v[0], v[1]] = rotl_64_words(v[0], v[1], 32);

    // v2 += v3
    [v[4], v[5]] = add_words([v[4], v[5]], [v[6], v[7]]);
    // v3 = ROTL(v3, 16)
    [v[6], v[7]] = rotl_64_words(v[6], v[7], 16);
    // v3 ^= v2
    v[6] ^= v[4];
    v[7] ^= v[5];

    // v0 += v3
    [v[0], v[1]] = add_words([v[0], v[1]], [v[6], v[7]]);
    // v3 = ROTL(v3, 21)
    [v[6], v[7]] = rotl_64_words(v[6], v[7], 21);
    // v3 ^= v0
    v[6] ^= v[0];
    v[7] ^= v[1];

    // v2 += v1
    [v[4], v[5]] = add_words([v[4], v[5]], [v[2], v[3]]);
    // v1 = ROTL(v1, 17)
    [v[2], v[3]] = rotl_64_words(v[2], v[3], 17);
    // v1 ^= v2
    v[2] ^= v[4];
    v[3] ^= v[5];
    // v2 = ROTL(v2, 32)
    [v[4], v[5]] = rotl_64_words(v[4], v[5], 32);

    v
}

/// Byte-level SipHash-2-4.
pub fn siphash24_bytes(input: &[u8], key: &[u8]) -> Result<[u8; 8], SodiumError> {
    let inlen = input.len() as i64;
    let mut v: [i64; 8] = [
        0x736f_6d65,
        0x7073_6575,
        0x646f_7261,
        0x6e64_6f6d,
        0x6c79_6765,
        0x6e65_7261,
        0x7465_6462,
        0x7974_6573,
    ];

    let k0_hi = util::load_4_bytes(&util::substr_bytes(key, 4, Some(4)))?;
    let k0_lo = util::load_4_bytes(&util::substr_bytes(key, 0, Some(4)))?;
    let k1_hi = util::load_4_bytes(&util::substr_bytes(key, 12, Some(4)))?;
    let k1_lo = util::load_4_bytes(&util::substr_bytes(key, 8, Some(4)))?;

    let mut b = [inlen.wrapping_shl(24), 0i64];

    v[6] ^= k1_hi;
    v[7] ^= k1_lo;
    v[4] ^= k0_hi;
    v[5] ^= k0_lo;
    v[2] ^= k1_hi;
    v[3] ^= k1_lo;
    v[0] ^= k0_hi;
    v[1] ^= k0_lo;

    let mut pos = 0usize;
    let mut left = input.len();
    while left >= 8 {
        let m_hi = util::load_4_bytes(&input[pos + 4..pos + 8])?;
        let m_lo = util::load_4_bytes(&input[pos..pos + 4])?;
        v[6] ^= m_hi;
        v[7] ^= m_lo;
        v = sip_round_words(v);
        v = sip_round_words(v);
        v[0] ^= m_hi;
        v[1] ^= m_lo;
        pos += 8;
        left -= 8;
    }

    let rem = &input[pos..];
    if left >= 7 {
        b[0] |= i64::from(rem[6]) << 16;
    }
    if left >= 6 {
        b[0] |= i64::from(rem[5]) << 8;
    }
    if left >= 5 {
        b[0] |= i64::from(rem[4]);
    }
    if left >= 4 {
        b[1] |= i64::from(rem[3]) << 24;
    }
    if left >= 3 {
        b[1] |= i64::from(rem[2]) << 16;
    }
    if left >= 2 {
        b[1] |= i64::from(rem[1]) << 8;
    }
    if left >= 1 {
        b[1] |= i64::from(rem[0]);
    }

    v[6] ^= b[0];
    v[7] ^= b[1];
    v = sip_round_words(v);
    v = sip_round_words(v);
    v[0] ^= b[0];
    v[1] ^= b[1];

    v[5] ^= 0xff;
    v = sip_round_words(v);
    v = sip_round_words(v);
    v = sip_round_words(v);
    v = sip_round_words(v);

    let lo = util::store32_le_bytes(v[1] ^ v[3] ^ v[5] ^ v[7]);
    let hi = util::store32_le_bytes(v[0] ^ v[2] ^ v[4] ^ v[6]);
    Ok([lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2], hi[3]])
}

fn require_array_ints<const N: usize>(
    val: &Value,
    method: &str,
    arg_num: usize,
    arg_name: &str,
) -> Result<[i64; N], SodiumError> {
    let arr = match val {
        Value::Array(a) => a,
        other => {
            return Err(SodiumError::type_error(format!(
                "ParagonIE_Sodium_Core_SipHash::{method}(): Argument #{arg_num} (${arg_name}) must be of type array, {} given",
                php_debug_type(other)
            )));
        }
    };
    let mut out = [0i64; N];
    for (idx, slot) in out.iter_mut().enumerate() {
        *slot = arr.get(&Key::Int(idx as i64)).map_or(0, Value::to_int);
    }
    Ok(out)
}

/// `ParagonIE_Sodium_Core_SipHash::add(array $a, array $b)`
pub fn add(a: &Value, b: &Value) -> Result<Vec<i64>, SodiumError> {
    let a = require_array_ints::<2>(a, "add", 1, "a")?;
    let b = require_array_ints::<2>(b, "add", 2, "b")?;
    Ok(add_words(a, b).to_vec())
}

/// `ParagonIE_Sodium_Core_SipHash::rotl_64($int0, $int1, $c)`
pub fn rotl_64(int0: &Value, int1: &Value, c: &Value) -> Vec<i64> {
    rotl_64_words(int0.to_int(), int1.to_int(), c.to_int()).to_vec()
}

/// `ParagonIE_Sodium_Core_SipHash::sipRound(array $v)`
pub fn sip_round(v: &Value) -> Result<Vec<i64>, SodiumError> {
    let v = require_array_ints::<8>(v, "sipRound", 1, "v")?;
    Ok(sip_round_words(v).to_vec())
}

/// `ParagonIE_Sodium_Core_SipHash::sipHash24($in, $key)`
pub fn sip_hash24(input: &Value, key: &Value) -> Result<Vec<u8>, SodiumError> {
    let in_b = require_string(input, "String expected")?;
    let key_b = require_string(key, "String expected")?;
    Ok(siphash24_bytes(in_b, key_b)?.to_vec())
}
