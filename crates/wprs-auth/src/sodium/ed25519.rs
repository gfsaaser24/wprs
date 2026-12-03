//! Port of `ParagonIE_Sodium_Core_Ed25519`
//! (`wp-includes/sodium_compat/src/Core/Ed25519.php`), plus the
//! `ParagonIE_Sodium_Compat::{add, sub, increment, is_zero}` byte-string helpers it calls.

use super::curve25519::{GeP3, fe_1, fe_add, fe_invert, fe_isnonzero, fe_mul, fe_sub, fe_tobytes};
use super::curve25519_ge::{
    ge_double_scalarmult_vartime, ge_frombytes_negate_vartime, ge_mul_l, ge_p3_tobytes,
    ge_scalarmult_base, ge_tobytes, sc_muladd, sc_reduce,
};
use super::curve25519_h::L;
use super::{SodiumError, util};
use sha2::{Digest, Sha512};

pub const KEYPAIR_BYTES: usize = 96;
pub const SEED_BYTES: usize = 32;
pub const SCALAR_BYTES: usize = 32;

/// `$a[$i]` followed by `Util::chrToInt(...)`; an absent offset reads as `""`.
fn chr_at(s: &[u8], i: usize) -> Result<i64, SodiumError> {
    s.get(i).map(|&b| i64::from(b)).ok_or_else(|| {
        SodiumError::sodium("chrToInt() expects a string that is exactly 1 character long")
    })
}

fn sub(bytes: &[u8], start: i64, len: i64) -> Vec<u8> {
    util::substr_bytes(bytes, start, Some(len))
}

fn sha512(parts: &[&[u8]]) -> Vec<u8> {
    let mut h = Sha512::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().to_vec()
}

/// `ParagonIE_Sodium_Compat::add(&$val, $addv)`: little-endian addition mod 256^len.
pub fn compat_add(val: &[u8], addv: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if val.len() != addv.len() {
        return Err(SodiumError::sodium("values must have the same length"));
    }
    let mut c = 0i64;
    Ok(val
        .iter()
        .zip(addv)
        .map(|(&a, &b)| {
            c += i64::from(a) + i64::from(b);
            let out = (c & 0xff) as u8;
            c >>= 8;
            out
        })
        .collect())
}

/// `ParagonIE_Sodium_Compat::sub(&$val, $addv)`: little-endian subtraction mod 256^len.
pub fn compat_sub(val: &[u8], addv: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if val.len() != addv.len() {
        return Err(SodiumError::sodium("values must have the same length"));
    }
    let mut c = 0i64;
    Ok(val
        .iter()
        .zip(addv)
        .map(|(&a, &b)| {
            c = i64::from(a) - i64::from(b) - c;
            let out = (c & 0xff) as u8;
            c = (c >> 8) & 1;
            out
        })
        .collect())
}

/// `ParagonIE_Sodium_Compat::increment(&$var)`: little-endian `+ 1`.
pub fn compat_increment(var: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if var.is_empty() {
        return Err(SodiumError::sodium("Argument 1 cannot be empty"));
    }
    let mut c = 1i64;
    Ok(var
        .iter()
        .map(|&b| {
            c += i64::from(b);
            let out = (c & 0xff) as u8;
            c >>= 8;
            out
        })
        .collect())
}

/// `ParagonIE_Sodium_Compat::is_zero($str)`: looks at the first 32 bytes only.
pub fn compat_is_zero(s: &[u8]) -> Result<bool, SodiumError> {
    let mut d = 0i64;
    for i in 0..32 {
        d |= chr_at(s, i)?;
    }
    Ok((((d - 1) >> 31) & 1) == 1)
}

/// `keypair()`: a random seed expanded to `seed || pk || pk`... as `sk . pk` (96 bytes).
pub fn keypair() -> Result<Vec<u8>, SodiumError> {
    let mut seed = [0u8; SEED_BYTES];
    getrandom::fill(&mut seed).map_err(|e| SodiumError::runtime(e.to_string()))?;
    let (_, sk) = seed_keypair(&seed)?;
    let pk = publickey_from_secretkey(&seed)?;
    let mut out = sk;
    out.extend_from_slice(&pk);
    Ok(out)
}

/// `seed_keypair(&$pk, &$sk, $seed)` -> `(pk, sk)`
pub fn seed_keypair(seed: &[u8]) -> Result<(Vec<u8>, Vec<u8>), SodiumError> {
    if seed.len() != SEED_BYTES {
        return Err(SodiumError::sodium(
            "crypto_sign keypair seed must be 32 bytes long",
        ));
    }
    let pk = publickey_from_secretkey(seed)?;
    let mut sk = seed.to_vec();
    sk.extend_from_slice(&pk);
    Ok((pk, sk))
}

/// `secretkey($keypair)`
pub fn secretkey(keypair: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if keypair.len() != KEYPAIR_BYTES {
        return Err(SodiumError::sodium(
            "crypto_sign keypair must be 96 bytes long",
        ));
    }
    Ok(sub(keypair, 0, 64))
}

/// `publickey($keypair)`
pub fn publickey(keypair: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if keypair.len() != KEYPAIR_BYTES {
        return Err(SodiumError::sodium(
            "crypto_sign keypair must be 96 bytes long",
        ));
    }
    Ok(sub(keypair, 64, 32))
}

/// Clamp the first half of `sha512(seed)` as `publickey_from_secretkey` / `sign_detached` do.
fn clamp_hash(hash: &mut [u8]) {
    hash[0] &= 248;
    hash[31] = (hash[31] & 63) | 64;
}

/// `publickey_from_secretkey($sk)`
pub fn publickey_from_secretkey(sk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut h = sha512(&[&sub(sk, 0, 32)]);
    clamp_hash(&mut h);
    sk_to_pk(&h)
}

/// `is_on_main_subgroup($A)`
pub fn is_on_main_subgroup(a: &GeP3) -> bool {
    let p1 = ge_mul_l(a);
    let t = fe_sub(&p1.y, &p1.z);
    fe_isnonzero(&p1.x) && fe_isnonzero(&t)
}

/// `pk_to_curve25519($pk)`
pub fn pk_to_curve25519(pk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if small_order(pk)? {
        return Err(SodiumError::sodium("Public key is on a small order"));
    }
    let a = ge_frombytes_negate_vartime(&sub(pk, 0, 32))?;
    if !is_on_main_subgroup(&a) {
        return Err(SodiumError::sodium(
            "Public key is not on a member of the main subgroup",
        ));
    }
    let one_minux_y = fe_invert(&fe_sub(&fe_1(), &a.y));
    let x = fe_mul(&fe_add(&fe_1(), &a.y), &one_minux_y);
    Ok(fe_tobytes(&x).to_vec())
}

/// `sk_to_pk($sk)`
pub fn sk_to_pk(sk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    Ok(ge_p3_tobytes(&ge_scalarmult_base(&sub(sk, 0, 32))?).to_vec())
}

/// `sign($message, $sk)`: `signature || message`
pub fn sign(message: &[u8], sk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut sig = sign_detached(message, sk)?;
    sig.extend_from_slice(message);
    Ok(sig)
}

/// `sign_open($message, $pk)`
pub fn sign_open(message: &[u8], pk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let signature = sub(message, 0, 64);
    let message = util::substr_bytes(message, 64, None);
    if verify_detached(&signature, &message, pk)? {
        return Ok(message);
    }
    Err(SodiumError::sodium("Invalid signature"))
}

/// `sign_detached($message, $sk)`
pub fn sign_detached(message: &[u8], sk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if sk.len() != 64 {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SIGN_SECRETKEYBYTES long",
        ));
    }
    let mut az = sha512(&[&sub(sk, 0, 32)]);
    clamp_hash(&mut az);
    let nonce_hash = sha512(&[&sub(&az, 32, 32), message]);
    let pk = sub(sk, 32, 32);
    let mut nonce = sc_reduce(&nonce_hash)?;
    nonce.extend_from_slice(&util::substr_bytes(&nonce_hash, 32, None));
    let sig = ge_p3_tobytes(&ge_scalarmult_base(&nonce)?);
    let hram_hash = sha512(&[&sub(&sig, 0, 32), &sub(&pk, 0, 32), message]);
    let hram = sc_reduce(&hram_hash)?;
    let sig_after = sc_muladd(&hram, &az, &nonce)?;
    let mut out = sub(&sig, 0, 32);
    out.extend_from_slice(&sub(&sig_after, 0, 32));
    Ok(out)
}

/// `verify_detached($sig, $message, $pk)`
///
/// Like PHP, this flips `ParagonIE_Sodium_Compat::$fastMult` on for the heavy part and only
/// restores it on the success path: an exception thrown in between leaves it on.
pub fn verify_detached(sig: &[u8], message: &[u8], pk: &[u8]) -> Result<bool, SodiumError> {
    if sig.len() != 64 {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_SIGN_BYTES long",
        ));
    }
    if pk.len() != 32 {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SIGN_PUBLICKEYBYTES long",
        ));
    }
    if (chr_at(sig, 63)? & 240) != 0 && check_s_lt_l(&sub(sig, 32, 32))? {
        return Err(SodiumError::sodium("S >= L - Invalid signature"));
    }
    if small_order(sig)? {
        return Err(SodiumError::sodium("Signature is on too small of an order"));
    }
    if (chr_at(sig, 63)? & 224) != 0 {
        return Err(SodiumError::sodium("Invalid signature"));
    }
    let mut d = 0i64;
    for i in 0..32 {
        d |= chr_at(pk, i)?;
    }
    if d == 0 {
        return Err(SodiumError::sodium("All zero public key"));
    }
    let orig = util::set_fast_mult(true);
    let a = ge_frombytes_negate_vartime(pk)?;
    if !is_on_main_subgroup(&a) {
        return Err(SodiumError::sodium(
            "Public key is not on a member of the main subgroup",
        ));
    }
    let h_digest = sha512(&[&sub(sig, 0, 32), &sub(pk, 0, 32), message]);
    let mut h = sc_reduce(&h_digest)?;
    h.extend_from_slice(&util::substr_bytes(&h_digest, 32, None));
    let r = ge_double_scalarmult_vartime(&h, &a, &util::substr_bytes(sig, 32, None))?;
    let rcheck = ge_tobytes(&r);
    util::set_fast_mult(orig);
    Ok(util::hash_equals_bytes(
        &rcheck,
        &util::substr_bytes(sig, 0, Some(32)),
    ))
}

/// `check_S_lt_L($S)`: true when `S < L` (constant time).
pub fn check_s_lt_l(s: &[u8]) -> Result<bool, SodiumError> {
    if s.len() < 32 {
        return Err(SodiumError::sodium("Signature must be 32 bytes"));
    }
    let mut c = 0i64;
    let mut n = 1i64;
    let mut i = 32usize;
    loop {
        i -= 1;
        let x = chr_at(s, i)?;
        let l = i64::from(L[i]);
        c |= ((x - l) >> 8) & n;
        n &= ((x ^ l) - 1) >> 8;
        if i == 0 {
            break;
        }
    }
    Ok(c == 0)
}

/// The `small_order` blocklist (twelve encodings of low-order points).
const SMALL_ORDER_BLOCKLIST: [[u8; 32]; 12] = [
    [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x05,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0x7a,
    ],
    [
        0x13, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x85,
    ],
    [
        0xb4, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0xfa,
    ],
    [
        0xec, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x7f,
    ],
    [
        0xed, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x7f,
    ],
    [
        0xee, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x7f,
    ],
    [
        0xd9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff,
    ],
    [
        0xda, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff,
    ],
    [
        0xdb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff,
    ],
];

/// `small_order($R)`: whether the first 32 bytes match a known small-order point.
pub fn small_order(r: &[u8]) -> Result<bool, SodiumError> {
    for entry in &SMALL_ORDER_BLOCKLIST {
        let mut c = 0i64;
        for (j, &b) in entry.iter().enumerate() {
            c |= chr_at(r, j)? ^ i64::from(b);
        }
        if c == 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

fn padded32(s: &[u8]) -> Vec<u8> {
    let mut v = s.to_vec();
    v.extend_from_slice(&[0u8; 32]);
    v
}

/// `scalar_complement($s)`
pub fn scalar_complement(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let t = compat_increment(&padded32(&L))?;
    let t = compat_sub(&t, &padded32(s))?;
    sc_reduce(&t)
}

/// `scalar_random()`
pub fn scalar_random() -> Result<Vec<u8>, SodiumError> {
    loop {
        let mut r = [0u8; SCALAR_BYTES];
        getrandom::fill(&mut r).map_err(|e| SodiumError::runtime(e.to_string()))?;
        r[SCALAR_BYTES - 1] &= 0x1f;
        if check_s_lt_l(&r)? && !compat_is_zero(&r)? {
            return Ok(r.to_vec());
        }
    }
}

/// `scalar_negate($s)`
pub fn scalar_negate(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let t = compat_sub(&padded32(&L), &padded32(s))?;
    sc_reduce(&t)
}

/// `scalar_add($a, $b)`
pub fn scalar_add(a: &[u8], b: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let t = compat_add(&padded32(a), &padded32(b))?;
    sc_reduce(&t)
}

/// `scalar_sub($x, $y)`
pub fn scalar_sub(x: &[u8], y: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let yn = scalar_negate(y)?;
    scalar_add(x, &yn)
}
