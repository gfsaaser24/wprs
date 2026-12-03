//! Port of `ParagonIE_Sodium_Core_Ristretto255`
//! (`wp-includes/sodium_compat/src/Core/Ristretto255.php`).

use super::curve25519::{
    Fe, GeP3, fe_1, fe_add, fe_cmov, fe_frombytes, fe_isnegative, fe_mul, fe_neg, fe_pow22523,
    fe_sq, fe_sub, fe_tobytes,
};
use super::curve25519_ge::{
    ge_add, ge_p1p1_to_p3, ge_p3_to_cached, ge_scalarmult, ge_scalarmult_base, ge_sub, sc_reduce,
    sc25519_invert, sc25519_mul,
};
use super::curve25519_h as h;
use super::ed25519::{
    compat_is_zero, scalar_add, scalar_complement, scalar_negate, scalar_random, scalar_sub,
};
use super::{SodiumError, util};
use sha2::{Digest, Sha256, Sha512};
use wprs_php::Value;

pub const HASHBYTES: usize = 64;
pub const HASH_SC_L: i64 = 48;
pub const CORE_H2C_SHA256: i64 = 1;
pub const CORE_H2C_SHA512: i64 = 2;

/// `$a[$i]` followed by `Util::chrToInt(...)`; an absent offset reads as `""`.
fn chr_at(s: &[u8], i: usize) -> Result<i64, SodiumError> {
    s.get(i).map(|&b| i64::from(b)).ok_or_else(|| {
        SodiumError::sodium("chrToInt() expects a string that is exactly 1 character long")
    })
}

/// `fe_cneg($f, $b)`
pub fn fe_cneg(f: &Fe, b: i64) -> Fe {
    let negf = fe_neg(f);
    fe_cmov(f, &negf, b)
}

/// `fe_abs($f)`
pub fn fe_abs(f: &Fe) -> Fe {
    fe_cneg(f, fe_isnegative(f))
}

/// `fe_iszero($f)`: 1 when the encoding is all zero.
pub fn fe_iszero(f: &Fe) -> i64 {
    let d = fe_tobytes(f).iter().fold(0i64, |d, &b| d | i64::from(b));
    ((d - 1) >> 31) & 1
}

/// `ristretto255_sqrt_ratio_m1($u, $v)` -> `(x, nonsquare)`
pub fn ristretto255_sqrt_ratio_m1(u: &Fe, v: &Fe) -> (Fe, i64) {
    let sqrtm1 = h::SQRTM1;
    let v3 = fe_mul(&fe_sq(v), v);
    let mut x = fe_mul(&fe_mul(&fe_sq(&v3), u), v);
    x = fe_mul(&fe_mul(&fe_pow22523(&x), &v3), u);
    let vxx = fe_mul(&fe_sq(&x), v);
    let m_root_check = fe_sub(&vxx, u);
    let p_root_check = fe_add(&vxx, u);
    let mut f_root_check = fe_mul(u, &sqrtm1);
    f_root_check = fe_add(&vxx, &f_root_check);
    let has_m_root = fe_iszero(&m_root_check);
    let has_p_root = fe_iszero(&p_root_check);
    let has_f_root = fe_iszero(&f_root_check);
    let x_sqrtm1 = fe_mul(&x, &sqrtm1);
    let x = fe_abs(&fe_cmov(&x, &x_sqrtm1, has_p_root | has_f_root));
    (x, has_m_root | has_p_root)
}

/// `ristretto255_point_is_canonical($s)`
pub fn ristretto255_point_is_canonical(s: &[u8]) -> Result<i64, SodiumError> {
    let mut c = (chr_at(s, 31)? & 0x7f) ^ 0x7f;
    for i in (1..=30usize).rev() {
        c |= chr_at(s, i)? ^ 0xff;
    }
    c = (c - 1) >> 8;
    let d = (0xed - 1 - chr_at(s, 0)?) >> 8;
    let e = chr_at(s, 31)? >> 7;
    Ok(1 - (((c & d) | e | chr_at(s, 0)?) & 1))
}

/// `ristretto255_frombytes($s, $skipCanonicalCheck)` -> `(h, res)`
pub fn ristretto255_frombytes(
    s: &[u8],
    skip_canonical_check: bool,
) -> Result<(GeP3, i64), SodiumError> {
    if !skip_canonical_check && ristretto255_point_is_canonical(s)? == 0 {
        return Err(SodiumError::sodium("S is not canonical"));
    }
    let s_ = fe_frombytes(s)?;
    let ss = fe_sq(&s_);
    let u1 = fe_sub(&fe_1(), &ss);
    let u1u1 = fe_sq(&u1);
    let u2 = fe_add(&fe_1(), &ss);
    let u2u2 = fe_sq(&u2);
    let mut v = fe_mul(&h::D, &u1u1);
    v = fe_neg(&v);
    v = fe_sub(&v, &u2u2);
    let v_u2u2 = fe_mul(&v, &u2u2);
    let one = fe_1();
    let (inv_sqrt, notsquare) = ristretto255_sqrt_ratio_m1(&one, &v_u2u2);
    let mut hh = GeP3::default();
    hh.x = fe_mul(&inv_sqrt, &u2);
    hh.y = fe_mul(&fe_mul(&inv_sqrt, &hh.x), &v);
    hh.x = fe_mul(&hh.x, &s_);
    hh.x = fe_abs(&fe_add(&hh.x, &hh.x));
    hh.y = fe_mul(&u1, &hh.y);
    hh.z = fe_1();
    hh.t = fe_mul(&hh.x, &hh.y);
    let res = -((1 - notsquare) | fe_isnegative(&hh.t) | fe_iszero(&hh.y));
    Ok((hh, res))
}

/// `ristretto255_p3_tobytes($h)`
pub fn ristretto255_p3_tobytes(p: &GeP3) -> Vec<u8> {
    let sqrtm1 = h::SQRTM1;
    let invsqrtamd = h::INVSQRTAMD;
    let mut u1 = fe_add(&p.z, &p.y);
    let zmy = fe_sub(&p.z, &p.y);
    u1 = fe_mul(&u1, &zmy);
    let u2 = fe_mul(&p.x, &p.y);
    let u1_u2u2 = fe_mul(&fe_sq(&u2), &u1);
    let one = fe_1();
    let (inv_sqrt, _) = ristretto255_sqrt_ratio_m1(&one, &u1_u2u2);
    let den1 = fe_mul(&inv_sqrt, &u1);
    let den2 = fe_mul(&inv_sqrt, &u2);
    let z_inv = fe_mul(&p.t, &fe_mul(&den1, &den2));
    let ix = fe_mul(&p.x, &sqrtm1);
    let iy = fe_mul(&p.y, &sqrtm1);
    let eden = fe_mul(&den1, &invsqrtamd);
    let t_z_inv = fe_mul(&p.t, &z_inv);
    let rotate = fe_isnegative(&t_z_inv);
    let mut x_ = p.x;
    let mut y_ = p.y;
    let mut den_inv = den2;
    x_ = fe_cmov(&x_, &iy, rotate);
    y_ = fe_cmov(&y_, &ix, rotate);
    den_inv = fe_cmov(&den_inv, &eden, rotate);
    let x_z_inv = fe_mul(&x_, &z_inv);
    y_ = fe_cneg(&y_, fe_isnegative(&x_z_inv));
    fe_tobytes(&fe_abs(&fe_mul(&den_inv, &fe_sub(&p.z, &y_)))).to_vec()
}

/// `ristretto255_elligator($t)`
pub fn ristretto255_elligator(t: &Fe) -> GeP3 {
    let sqrtm1 = h::SQRTM1;
    let onemsqd = h::ONEMSQD;
    let d = h::D;
    let sqdmone = h::SQDMONE;
    let sqrtadm1 = h::SQRTADM1;
    let one = fe_1();
    let r = fe_mul(&sqrtm1, &fe_sq(t));
    let u = fe_mul(&fe_add(&r, &one), &onemsqd);
    let mut c = fe_neg(&fe_1());
    let rpd = fe_add(&r, &d);
    let v = fe_mul(&fe_sub(&c, &fe_mul(&r, &d)), &rpd);
    let (mut s, nonsquare) = ristretto255_sqrt_ratio_m1(&u, &v);
    let wasnt_square = 1 - nonsquare;
    let s_prime = fe_neg(&fe_abs(&fe_mul(&s, t)));
    s = fe_cmov(&s, &s_prime, wasnt_square);
    c = fe_cmov(&c, &r, wasnt_square);
    let n = fe_sub(&fe_mul(&fe_mul(&fe_sub(&r, &one), &c), &sqdmone), &v);
    let w0 = fe_mul(&fe_add(&s, &s), &v);
    let w1 = fe_mul(&n, &sqrtadm1);
    let ss = fe_sq(&s);
    let w2 = fe_sub(&one, &ss);
    let w3 = fe_add(&one, &ss);
    GeP3 {
        x: fe_mul(&w0, &w3),
        y: fe_mul(&w2, &w1),
        z: fe_mul(&w1, &w3),
        t: fe_mul(&w0, &w2),
    }
}

/// `ristretto255_from_hash($h)`
pub fn ristretto255_from_hash(hash: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if hash.len() != 64 {
        return Err(SodiumError::sodium("Hash must be 64 bytes"));
    }
    let r0 = fe_frombytes(&util::substr_bytes(hash, 0, Some(32)))?;
    let r1 = fe_frombytes(&util::substr_bytes(hash, 32, Some(32)))?;
    let p0 = ristretto255_elligator(&r0);
    let p1 = ristretto255_elligator(&r1);
    let p_p1p1 = ge_add(&p0, &ge_p3_to_cached(&p1));
    Ok(ristretto255_p3_tobytes(&ge_p1p1_to_p3(&p_p1p1)))
}

/// `is_valid_point($p)`
pub fn is_valid_point(p: &[u8]) -> Result<i64, SodiumError> {
    let (_, res) = ristretto255_frombytes(p, false)?;
    Ok(i64::from(res == 0))
}

fn two_points(p: &[u8], q: &[u8]) -> Result<(GeP3, GeP3), SodiumError> {
    let (ph, p_res) = ristretto255_frombytes(p, false)?;
    let (qh, q_res) = ristretto255_frombytes(q, false)?;
    if p_res != 0 || q_res != 0 {
        return Err(SodiumError::sodium("Could not add points"));
    }
    Ok((ph, qh))
}

/// `ristretto255_add($p, $q)`
pub fn ristretto255_add(p: &[u8], q: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let (pp, qp) = two_points(p, q)?;
    let r = ge_add(&pp, &ge_p3_to_cached(&qp));
    Ok(ristretto255_p3_tobytes(&ge_p1p1_to_p3(&r)))
}

/// `ristretto255_sub($p, $q)`
pub fn ristretto255_sub(p: &[u8], q: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let (pp, qp) = two_points(p, q)?;
    let r = ge_sub(&pp, &ge_p3_to_cached(&qp));
    Ok(ristretto255_p3_tobytes(&ge_p1p1_to_p3(&r)))
}

fn sha256(parts: &[&[u8]]) -> Vec<u8> {
    let mut hasher = Sha256::new();
    for p in parts {
        hasher.update(p);
    }
    hasher.finalize().to_vec()
}

fn sha512(parts: &[&[u8]]) -> Vec<u8> {
    let mut hasher = Sha512::new();
    for p in parts {
        hasher.update(p);
    }
    hasher.finalize().to_vec()
}

/// Shared body of `h2c_string_to_hash_sha256` (`block = 64`) and `..._sha512` (`block = 128`),
/// including the PHP quirk of reading `$ux[$i]` rather than `$ux[$j]`.
fn h2c_string_to_hash_with(
    h_len: i64,
    ctx: Option<&[u8]>,
    msg: &[u8],
    block: usize,
    hash: fn(&[&[u8]]) -> Vec<u8>,
) -> Result<Vec<u8>, SodiumError> {
    if h_len < 0 {
        return Err(SodiumError {
            class: "ValueError",
            message: "array_fill(): Argument #2 ($count) must be greater than or equal to 0"
                .to_string(),
        });
    }
    let mut out = vec![0i64; h_len as usize];
    let mut ctx_bytes = ctx.unwrap_or(&[]).to_vec();
    let mut ctx_len = ctx_bytes.len();
    if h_len > 0xff {
        return Err(SodiumError::sodium("Hash must be less than 256 bytes"));
    }
    if ctx_len > 0xff {
        ctx_bytes = sha256(&[b"H2C-OVERSIZE-DST-", &ctx_bytes]);
        ctx_len = 32;
    }
    let mut t2 = 0i64;
    let t = [0u8, h_len as u8, 0u8];
    let mut ux = vec![0u8; block];
    let ctx_len_byte = [(ctx_len & 0xff) as u8];
    let u0 = hash(&[&ux, msg, &t, &ctx_bytes, &ctx_len_byte]);
    let mut i = 0usize;
    while (i as i64) < h_len {
        ux = util::xor_bytes(&ux, &u0);
        t2 += 1;
        ux = hash(&[&ux, &[(t2 & 0xff) as u8], &ctx_bytes, &ctx_len_byte]);
        let amount = (h_len as usize - i).min(block);
        for j in 0..amount {
            out[i + j] = chr_at(&ux, i)?;
        }
        i += block;
    }
    Ok(out.iter().map(|&v| (v & 0xff) as u8).collect())
}

/// `h2c_string_to_hash_sha256($hLen, $ctx, $msg)` (protected)
pub fn h2c_string_to_hash_sha256(
    h_len: i64,
    ctx: Option<&[u8]>,
    msg: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    h2c_string_to_hash_with(h_len, ctx, msg, 64, sha256)
}

/// `h2c_string_to_hash_sha512($hLen, $ctx, $msg)` (protected)
pub fn h2c_string_to_hash_sha512(
    h_len: i64,
    ctx: Option<&[u8]>,
    msg: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    h2c_string_to_hash_with(h_len, ctx, msg, 128, sha512)
}

/// `h2c_string_to_hash($hLen, $ctx, $msg, $hash_alg)`: `switch` with loose comparison.
pub fn h2c_string_to_hash(
    h_len: i64,
    ctx: Option<&[u8]>,
    msg: &[u8],
    hash_alg: &Value,
) -> Result<Vec<u8>, SodiumError> {
    if hash_alg.loose_eq(&Value::Int(CORE_H2C_SHA256)) {
        h2c_string_to_hash_sha256(h_len, ctx, msg)
    } else if hash_alg.loose_eq(&Value::Int(CORE_H2C_SHA512)) {
        h2c_string_to_hash_sha512(h_len, ctx, msg)
    } else {
        Err(SodiumError::sodium("Invalid H2C hash algorithm"))
    }
}

/// `_string_to_element($ctx, $msg, $hash_alg)` (protected)
pub fn string_to_element(
    ctx: Option<&[u8]>,
    msg: &[u8],
    hash_alg: &Value,
) -> Result<Vec<u8>, SodiumError> {
    ristretto255_from_hash(&h2c_string_to_hash(HASHBYTES as i64, ctx, msg, hash_alg)?)
}

/// `ristretto255_random()`
pub fn ristretto255_random() -> Result<Vec<u8>, SodiumError> {
    let mut buf = [0u8; HASHBYTES];
    getrandom::fill(&mut buf).map_err(|e| SodiumError::runtime(e.to_string()))?;
    ristretto255_from_hash(&buf)
}

/// `ristretto255_scalar_random()`
pub fn ristretto255_scalar_random() -> Result<Vec<u8>, SodiumError> {
    scalar_random()
}

/// `ristretto255_scalar_complement($s)`
pub fn ristretto255_scalar_complement(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    scalar_complement(s)
}

/// `ristretto255_scalar_invert($s)`
pub fn ristretto255_scalar_invert(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sc25519_invert(s)
}

/// `ristretto255_scalar_negate($s)`
pub fn ristretto255_scalar_negate(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    scalar_negate(s)
}

/// `ristretto255_scalar_add($x, $y)`
pub fn ristretto255_scalar_add(x: &[u8], y: &[u8]) -> Result<Vec<u8>, SodiumError> {
    scalar_add(x, y)
}

/// `ristretto255_scalar_sub($x, $y)`
pub fn ristretto255_scalar_sub(x: &[u8], y: &[u8]) -> Result<Vec<u8>, SodiumError> {
    scalar_sub(x, y)
}

/// `ristretto255_scalar_mul($x, $y)`
pub fn ristretto255_scalar_mul(x: &[u8], y: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sc25519_mul(x, y)
}

/// `ristretto255_scalar_reduce($s)`
pub fn ristretto255_scalar_reduce(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sc_reduce(s)
}

/// `ristretto255_scalar_from_string($ctx, $msg, $hash_alg)`
pub fn ristretto255_scalar_from_string(
    ctx: Option<&[u8]>,
    msg: &[u8],
    hash_alg: &Value,
) -> Result<Vec<u8>, SodiumError> {
    let h_be = h2c_string_to_hash(HASH_SC_L, ctx, msg, hash_alg)?;
    let mut buf = vec![0u8; 64];
    for i in 0..HASH_SC_L as usize {
        buf[i] = h_be[HASH_SC_L as usize - 1 - i];
    }
    ristretto255_scalar_reduce(&buf)
}

/// `$t = stringToIntArray($n); $t[31] &= 0x7f; intArrayToString($t)`: a missing key 31 is
/// created last (as 0), so a short scalar gains one byte instead of being zero-padded.
fn mask_top_bit(n: &[u8]) -> Vec<u8> {
    let mut t = n.to_vec();
    if t.len() >= 32 {
        t[31] &= 0x7f;
    } else {
        t.push(0);
    }
    t
}

/// `scalarmult_ristretto255($n, $p)`
pub fn scalarmult_ristretto255(n: &[u8], p: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if n.len() != 32 {
        return Err(SodiumError::sodium(format!(
            "Scalar must be 32 bytes, {} given.",
            p.len()
        )));
    }
    if p.len() != 32 {
        return Err(SodiumError::sodium(format!(
            "Point must be 32 bytes, {} given.",
            p.len()
        )));
    }
    let (pp, res) = ristretto255_frombytes(p, false)?;
    if res != 0 {
        return Err(SodiumError::sodium("Could not multiply points"));
    }
    let q = ge_scalarmult(&mask_top_bit(n), &pp)?;
    let q = ristretto255_p3_tobytes(&q);
    if compat_is_zero(&q)? {
        return Err(SodiumError::sodium("An unknown error has occurred"));
    }
    Ok(q)
}

/// `scalarmult_ristretto255_base($n)`
pub fn scalarmult_ristretto255_base(n: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let q = ge_scalarmult_base(&mask_top_bit(n))?;
    let q = ristretto255_p3_tobytes(&q);
    if compat_is_zero(&q)? {
        return Err(SodiumError::sodium("An unknown error has occurred"));
    }
    Ok(q)
}
