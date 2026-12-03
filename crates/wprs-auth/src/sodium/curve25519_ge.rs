//! Port of the group-element and scalar half of `ParagonIE_Sodium_Core_Curve25519`
//! (`wp-includes/sodium_compat/src/Core/Curve25519.php`): the `ge_*` point arithmetic,
//! `slide`, `sc_muladd`, `sc_reduce`, `ge_mul_l`, `sc25519_*` and `clamp`.
//!
//! `sc_muladd`, `sc_reduce` and `sc25519_mul` are mechanical translations of the PHP
//! straight-line integer code over `Wrapping<i64>`.

#![allow(clippy::field_reassign_with_default)]

use super::curve25519::{
    Fe, GeCached, GeP1p1, GeP2, GeP3, GePrecomp, fe_0, fe_1, fe_add, fe_cmov, fe_copy,
    fe_frombytes, fe_invert, fe_isnegative, fe_isnonzero, fe_mul, fe_neg, fe_pow22523, fe_sq,
    fe_sq2, fe_sub, fe_tobytes,
};
use super::curve25519_h as h;
use super::{SodiumError, util};
use std::num::Wrapping;
use wprs_php::Value;

type W = Wrapping<i64>;

#[allow(non_snake_case)]
fn W(v: i64) -> W {
    Wrapping(v)
}

fn mul(a: W, b: W, size: i64) -> W {
    Wrapping(util::mul_ints(a.0, b.0, size))
}

/// `Util::intArrayToString`: `pack('C*', ...)` keeps the low byte of each integer.
fn ints_to_bytes(ints: &[W]) -> Vec<u8> {
    ints.iter().map(|v| (v.0 & 0xff) as u8).collect()
}

/// `$a[$i]` followed by `Util::chrToInt(...)`: an out-of-range offset reads as `""`,
/// which `chrToInt` rejects.
fn chr_at(s: &[u8], i: usize) -> Result<i64, SodiumError> {
    s.get(i).map(|&b| i64::from(b)).ok_or_else(|| {
        SodiumError::sodium("chrToInt() expects a string that is exactly 1 character long")
    })
}

fn precomp_from(arr: &[[i64; 10]; 3]) -> GePrecomp {
    GePrecomp {
        yplusx: Fe::new(&arr[0]),
        yminusx: Fe::new(&arr[1]),
        xy2d: Fe::new(&arr[2]),
    }
}

/// `ge_add($p, $q)`
pub fn ge_add(p: &GeP3, q: &GeCached) -> GeP1p1 {
    let mut r = GeP1p1::default();
    r.x = fe_add(&p.y, &p.x);
    r.y = fe_sub(&p.y, &p.x);
    r.z = fe_mul(&r.x, &q.y_plus_x);
    r.y = fe_mul(&r.y, &q.y_minus_x);
    r.t = fe_mul(&q.t2d, &p.t);
    r.x = fe_mul(&p.z, &q.z);
    let t0 = fe_add(&r.x, &r.x);
    r.x = fe_sub(&r.z, &r.y);
    r.y = fe_add(&r.z, &r.y);
    r.z = fe_add(&t0, &r.t);
    r.t = fe_sub(&t0, &r.t);
    r
}

/// `ge_sub($p, $q)`
pub fn ge_sub(p: &GeP3, q: &GeCached) -> GeP1p1 {
    let mut r = GeP1p1::default();
    r.x = fe_add(&p.y, &p.x);
    r.y = fe_sub(&p.y, &p.x);
    r.z = fe_mul(&r.x, &q.y_minus_x);
    r.y = fe_mul(&r.y, &q.y_plus_x);
    r.t = fe_mul(&q.t2d, &p.t);
    r.x = fe_mul(&p.z, &q.z);
    let t0 = fe_add(&r.x, &r.x);
    r.x = fe_sub(&r.z, &r.y);
    r.y = fe_add(&r.z, &r.y);
    r.z = fe_sub(&t0, &r.t);
    r.t = fe_add(&t0, &r.t);
    r
}

/// `slide($a)`: signed sliding-window recoding of a 256-bit scalar.
pub fn slide(a: &[u8]) -> Result<Vec<i64>, SodiumError> {
    let padded;
    let a = if a.len() < 256 && a.len() < 16 {
        let mut v = a.to_vec();
        v.resize(256, b'0');
        padded = v;
        &padded[..]
    } else {
        a
    };
    let mut r = vec![0i64; 256];
    for (i, slot) in r.iter_mut().enumerate() {
        *slot = 1 & (chr_at(a, i >> 3)? >> (i & 7));
    }
    for i in 0..256usize {
        if r[i] != 0 {
            let mut b = 1usize;
            while b <= 6 && i + b < 256 {
                if r[i + b] != 0 {
                    if r[i] + (r[i + b] << b) <= 15 {
                        r[i] += r[i + b] << b;
                        r[i + b] = 0;
                    } else if r[i] - (r[i + b] << b) >= -15 {
                        r[i] -= r[i + b] << b;
                        for slot in r.iter_mut().skip(i + b) {
                            if *slot == 0 {
                                *slot = 1;
                                break;
                            }
                            *slot = 0;
                        }
                    } else {
                        break;
                    }
                }
                b += 1;
            }
        }
    }
    Ok(r)
}

/// `ge_frombytes_negate_vartime($s)`
pub fn ge_frombytes_negate_vartime(s: &[u8]) -> Result<GeP3, SodiumError> {
    let mut hh = GeP3 {
        x: fe_0(),
        y: fe_frombytes(s)?,
        z: fe_1(),
        t: Fe::default(),
    };
    let mut u = fe_sq(&hh.y);
    let mut v = fe_mul(&u, &h::D);
    u = fe_sub(&u, &hh.z);
    v = fe_add(&v, &hh.z);
    let mut v3 = fe_sq(&v);
    v3 = fe_mul(&v3, &v);
    hh.x = fe_sq(&v3);
    hh.x = fe_mul(&hh.x, &v);
    hh.x = fe_mul(&hh.x, &u);
    hh.x = fe_pow22523(&hh.x);
    hh.x = fe_mul(&hh.x, &v3);
    hh.x = fe_mul(&hh.x, &u);
    let mut vxx = fe_sq(&hh.x);
    vxx = fe_mul(&vxx, &v);
    let mut check = fe_sub(&vxx, &u);
    if fe_isnonzero(&check) {
        check = fe_add(&vxx, &u);
        if fe_isnonzero(&check) {
            return Err(SodiumError::range("Internal check failed."));
        }
        hh.x = fe_mul(&hh.x, &h::SQRTM1);
    }
    let i = chr_at(s, 31)?;
    if fe_isnegative(&hh.x) == (i >> 7) {
        hh.x = fe_neg(&hh.x);
    }
    hh.t = fe_mul(&hh.x, &hh.y);
    Ok(hh)
}

/// `ge_madd($R, $p, $q)`
pub fn ge_madd(_r: &GeP1p1, p: &GeP3, q: &GePrecomp) -> GeP1p1 {
    let mut r = GeP1p1::default();
    r.x = fe_add(&p.y, &p.x);
    r.y = fe_sub(&p.y, &p.x);
    r.z = fe_mul(&r.x, &q.yplusx);
    r.y = fe_mul(&r.y, &q.yminusx);
    r.t = fe_mul(&q.xy2d, &p.t);
    let t0 = fe_add(&p.z, &p.z);
    r.x = fe_sub(&r.z, &r.y);
    r.y = fe_add(&r.z, &r.y);
    r.z = fe_add(&t0, &r.t);
    r.t = fe_sub(&t0, &r.t);
    r
}

/// `ge_msub($R, $p, $q)`
pub fn ge_msub(_r: &GeP1p1, p: &GeP3, q: &GePrecomp) -> GeP1p1 {
    let mut r = GeP1p1::default();
    r.x = fe_add(&p.y, &p.x);
    r.y = fe_sub(&p.y, &p.x);
    r.z = fe_mul(&r.x, &q.yminusx);
    r.y = fe_mul(&r.y, &q.yplusx);
    r.t = fe_mul(&q.xy2d, &p.t);
    let t0 = fe_add(&p.z, &p.z);
    r.x = fe_sub(&r.z, &r.y);
    r.y = fe_add(&r.z, &r.y);
    r.z = fe_sub(&t0, &r.t);
    r.t = fe_add(&t0, &r.t);
    r
}

/// `ge_p1p1_to_p2($p)`
pub fn ge_p1p1_to_p2(p: &GeP1p1) -> GeP2 {
    GeP2 {
        x: fe_mul(&p.x, &p.t),
        y: fe_mul(&p.y, &p.z),
        z: fe_mul(&p.z, &p.t),
    }
}

/// `ge_p1p1_to_p3($p)`
pub fn ge_p1p1_to_p3(p: &GeP1p1) -> GeP3 {
    GeP3 {
        x: fe_mul(&p.x, &p.t),
        y: fe_mul(&p.y, &p.z),
        z: fe_mul(&p.z, &p.t),
        t: fe_mul(&p.x, &p.y),
    }
}

/// `ge_p2_0()`
pub fn ge_p2_0() -> GeP2 {
    GeP2 {
        x: fe_0(),
        y: fe_1(),
        z: fe_1(),
    }
}

/// `ge_p2_dbl($p)`
pub fn ge_p2_dbl(p: &GeP2) -> GeP1p1 {
    let mut r = GeP1p1::default();
    r.x = fe_sq(&p.x);
    r.z = fe_sq(&p.y);
    r.t = fe_sq2(&p.z);
    r.y = fe_add(&p.x, &p.y);
    let t0 = fe_sq(&r.y);
    r.y = fe_add(&r.z, &r.x);
    r.z = fe_sub(&r.z, &r.x);
    r.x = fe_sub(&t0, &r.y);
    r.t = fe_sub(&r.t, &r.z);
    r
}

/// `ge_p3_0()`
pub fn ge_p3_0() -> GeP3 {
    GeP3 {
        x: fe_0(),
        y: fe_1(),
        z: fe_1(),
        t: fe_0(),
    }
}

/// `ge_p3_to_cached($p)`
pub fn ge_p3_to_cached(p: &GeP3) -> GeCached {
    GeCached {
        y_plus_x: fe_add(&p.y, &p.x),
        y_minus_x: fe_sub(&p.y, &p.x),
        z: fe_copy(&p.z),
        t2d: fe_mul(&p.t, &h::D2),
    }
}

/// `ge_p3_to_p2($p)`
pub fn ge_p3_to_p2(p: &GeP3) -> GeP2 {
    GeP2 {
        x: fe_copy(&p.x),
        y: fe_copy(&p.y),
        z: fe_copy(&p.z),
    }
}

fn encode_point(x: &Fe, y: &Fe, z: &Fe) -> [u8; 32] {
    let recip = fe_invert(z);
    let x = fe_mul(x, &recip);
    let y = fe_mul(y, &recip);
    let mut s = fe_tobytes(&y);
    s[31] = ((i64::from(s[31]) ^ (fe_isnegative(&x) << 7)) & 0xff) as u8;
    s
}

/// `ge_p3_tobytes($h)`
pub fn ge_p3_tobytes(p: &GeP3) -> [u8; 32] {
    encode_point(&p.x, &p.y, &p.z)
}

/// `ge_tobytes($h)`
pub fn ge_tobytes(p: &GeP2) -> [u8; 32] {
    encode_point(&p.x, &p.y, &p.z)
}

/// `ge_p3_dbl($p)`
pub fn ge_p3_dbl(p: &GeP3) -> GeP1p1 {
    ge_p2_dbl(&ge_p3_to_p2(p))
}

/// `ge_precomp_0()`
pub fn ge_precomp_0() -> GePrecomp {
    GePrecomp {
        yplusx: fe_1(),
        yminusx: fe_1(),
        xy2d: fe_0(),
    }
}

/// `equal($b, $c)`: 1 when the integers are equal, else 0 (constant time).
pub fn equal(b: i64, c: i64) -> i64 {
    (((b ^ c).wrapping_sub(1)) >> 31) & 1
}

/// `negative($char)` for an integer argument.
pub fn negative_int(c: i64) -> i64 {
    (c >> 63) & 1
}

/// `negative($char)` for a string argument: the sign of its first byte (always 0).
pub fn negative_str(c: &[u8]) -> Result<i64, SodiumError> {
    let x = chr_at_first(c)?;
    Ok(x >> 63)
}

fn chr_at_first(s: &[u8]) -> Result<i64, SodiumError> {
    let first = util::substr_bytes(s, 0, Some(1));
    if first.len() != 1 {
        return Err(SodiumError::sodium(
            "chrToInt() expects a string that is exactly 1 character long",
        ));
    }
    Ok(i64::from(first[0]))
}

/// `negative($char)` with a PHP value (`int` or `string`).
pub fn negative(c: &Value) -> Result<i64, SodiumError> {
    match c {
        Value::Int(i) => Ok(negative_int(*i)),
        Value::String(s) => negative_str(s),
        // `Util::substr` rejects every other type with this message.
        _ => Err(SodiumError::type_error("String expected")),
    }
}

/// `cmov($t, $u, $b)` on precomputed points.
pub fn cmov(t: &GePrecomp, u: &GePrecomp, b: &Value) -> Result<GePrecomp, SodiumError> {
    let Value::Int(b) = b else {
        return Err(SodiumError::invalid_argument("Expected an integer."));
    };
    Ok(GePrecomp {
        yplusx: fe_cmov(&t.yplusx, &u.yplusx, *b),
        yminusx: fe_cmov(&t.yminusx, &u.yminusx, *b),
        xy2d: fe_cmov(&t.xy2d, &u.xy2d, *b),
    })
}

/// `ge_cmov_cached($t, $u, $b)`
pub fn ge_cmov_cached(t: &GeCached, u: &GeCached, b: i64) -> GeCached {
    let b = b & 1;
    GeCached {
        y_plus_x: fe_cmov(&t.y_plus_x, &u.y_plus_x, b),
        y_minus_x: fe_cmov(&t.y_minus_x, &u.y_minus_x, b),
        z: fe_cmov(&t.z, &u.z, b),
        t2d: fe_cmov(&t.t2d, &u.t2d, b),
    }
}

/// `ge_cmov8_cached(array $cached, $b)`
pub fn ge_cmov8_cached(cached: &[GeCached; 8], b: i64) -> GeCached {
    let bnegative = negative_int(b);
    let babs = b.wrapping_sub(((-bnegative) & b) << 1);
    let mut t = GeCached {
        y_plus_x: fe_1(),
        y_minus_x: fe_1(),
        z: fe_1(),
        t2d: fe_0(),
    };
    for (x, c) in cached.iter().enumerate() {
        t = ge_cmov_cached(&t, c, equal(babs, x as i64 + 1));
    }
    let minust = GeCached {
        y_plus_x: fe_copy(&t.y_minus_x),
        y_minus_x: fe_copy(&t.y_plus_x),
        z: fe_copy(&t.z),
        t2d: fe_neg(&t.t2d),
    };
    ge_cmov_cached(&t, &minust, bnegative)
}

/// `ge_select($pos, $b)`
pub fn ge_select(pos: &Value, b: i64) -> Result<GePrecomp, SodiumError> {
    let Value::Int(pos) = pos else {
        return Err(SodiumError::invalid_argument("Position must be an integer"));
    };
    if !(0..=31).contains(pos) {
        return Err(SodiumError::range("Position is out of range [0, 31]"));
    }
    let bnegative = negative_int(b);
    let babs = b.wrapping_sub(((-bnegative) & b) << 1);
    let mut t = ge_precomp_0();
    for i in 0..8usize {
        let base = precomp_from(&h::BASE[*pos as usize][i]);
        t = cmov(&t, &base, &Value::Int(equal(babs, i as i64 + 1)))?;
    }
    let minus_t = GePrecomp {
        yplusx: fe_copy(&t.yminusx),
        yminusx: fe_copy(&t.yplusx),
        xy2d: fe_neg(&t.xy2d),
    };
    cmov(&t, &minus_t, &Value::Int(bnegative))
}

/// `ge_double_scalarmult_vartime($a, $A, $b)`: `a*A + b*B`.
pub fn ge_double_scalarmult_vartime(a: &[u8], pa: &GeP3, b: &[u8]) -> Result<GeP2, SodiumError> {
    let bi: Vec<GePrecomp> = h::BASE2.iter().map(precomp_from).collect();
    let aslide = slide(a)?;
    let bslide = slide(b)?;
    let mut ai: Vec<GeCached> = vec![ge_p3_to_cached(&GeP3::default()); 8];
    ai[0] = ge_p3_to_cached(pa);
    let t = ge_p3_dbl(pa);
    let a2 = ge_p1p1_to_p3(&t);
    for i in 0..7 {
        let t = ge_add(&a2, &ai[i]);
        let u = ge_p1p1_to_p3(&t);
        ai[i + 1] = ge_p3_to_cached(&u);
    }
    let mut r = ge_p2_0();
    let mut i: i64 = 255;
    while i >= 0 {
        if aslide[i as usize] != 0 || bslide[i as usize] != 0 {
            break;
        }
        i -= 1;
    }
    while i >= 0 {
        let iu = i as usize;
        let mut t = ge_p2_dbl(&r);
        if aslide[iu] > 0 {
            let u = ge_p1p1_to_p3(&t);
            t = ge_add(&u, &ai[(aslide[iu] / 2) as usize]);
        } else if aslide[iu] < 0 {
            let u = ge_p1p1_to_p3(&t);
            t = ge_sub(&u, &ai[((-aslide[iu]) / 2) as usize]);
        }
        if bslide[iu] > 0 {
            let u = ge_p1p1_to_p3(&t);
            t = ge_madd(&t, &u, &bi[(bslide[iu] / 2) as usize]);
        } else if bslide[iu] < 0 {
            let u = ge_p1p1_to_p3(&t);
            t = ge_msub(&t, &u, &bi[((-bslide[iu]) / 2) as usize]);
        }
        r = ge_p1p1_to_p2(&t);
        i -= 1;
    }
    Ok(r)
}

/// Radix-16 signed digits of a 32-byte scalar (`$e` in `ge_scalarmult*`).
fn radix16(a: &[u8]) -> Result<[i64; 64], SodiumError> {
    let mut e = [0i64; 64];
    for i in 0..32usize {
        let byte = chr_at(a, i)?;
        e[i << 1] = byte & 15;
        e[(i << 1) + 1] = (byte >> 4) & 15;
    }
    let mut carry = 0i64;
    for slot in e.iter_mut().take(63) {
        *slot += carry;
        carry = (*slot + 8) >> 4;
        *slot -= carry << 4;
    }
    e[63] += carry;
    Ok(e)
}

/// `ge_scalarmult($a, $p)`
pub fn ge_scalarmult(a: &[u8], p: &GeP3) -> Result<GeP3, SodiumError> {
    let mut pi: Vec<GeCached> = Vec::with_capacity(8);
    pi.push(ge_p3_to_cached(p));
    let p2 = ge_p1p1_to_p3(&ge_p3_dbl(p));
    pi.push(ge_p3_to_cached(&p2));
    let p3 = ge_p1p1_to_p3(&ge_add(p, &pi[1]));
    pi.push(ge_p3_to_cached(&p3));
    let p4 = ge_p1p1_to_p3(&ge_p3_dbl(&p2));
    pi.push(ge_p3_to_cached(&p4));
    let p5 = ge_p1p1_to_p3(&ge_add(p, &pi[3]));
    pi.push(ge_p3_to_cached(&p5));
    let p6 = ge_p1p1_to_p3(&ge_p3_dbl(&p3));
    pi.push(ge_p3_to_cached(&p6));
    let p7 = ge_p1p1_to_p3(&ge_add(p, &pi[5]));
    pi.push(ge_p3_to_cached(&p7));
    let p8 = ge_p1p1_to_p3(&ge_p3_dbl(&p4));
    pi.push(ge_p3_to_cached(&p8));
    let pi: [GeCached; 8] = pi.try_into().expect("eight multiples");

    let e = radix16(a)?;
    let mut hh = ge_p3_0();
    for i in (1..=63usize).rev() {
        let t = ge_cmov8_cached(&pi, e[i]);
        let mut r = ge_add(&hh, &t);
        let mut s = ge_p1p1_to_p2(&r);
        r = ge_p2_dbl(&s);
        s = ge_p1p1_to_p2(&r);
        r = ge_p2_dbl(&s);
        s = ge_p1p1_to_p2(&r);
        r = ge_p2_dbl(&s);
        s = ge_p1p1_to_p2(&r);
        r = ge_p2_dbl(&s);
        hh = ge_p1p1_to_p3(&r);
    }
    let t = ge_cmov8_cached(&pi, e[0]);
    let r = ge_add(&hh, &t);
    Ok(ge_p1p1_to_p3(&r))
}

/// `ge_scalarmult_base($a)`
pub fn ge_scalarmult_base(a: &[u8]) -> Result<GeP3, SodiumError> {
    let e = radix16(a)?;
    let mut r = GeP1p1::default();
    let mut hh = ge_p3_0();
    for i in (1..64usize).step_by(2) {
        let t = ge_select(&Value::Int((i / 2) as i64), e[i])?;
        r = ge_madd(&r, &hh, &t);
        hh = ge_p1p1_to_p3(&r);
    }
    r = ge_p3_dbl(&hh);
    let mut s = ge_p1p1_to_p2(&r);
    r = ge_p2_dbl(&s);
    s = ge_p1p1_to_p2(&r);
    r = ge_p2_dbl(&s);
    s = ge_p1p1_to_p2(&r);
    r = ge_p2_dbl(&s);
    hh = ge_p1p1_to_p3(&r);
    for i in (0..64usize).step_by(2) {
        let t = ge_select(&Value::Int((i >> 1) as i64), e[i])?;
        r = ge_madd(&r, &hh, &t);
        hh = ge_p1p1_to_p3(&r);
    }
    Ok(hh)
}

/// `sc_muladd($a, $b, $c)`: `a * b + c mod l`.
pub fn sc_muladd(a: &[u8], b: &[u8], c: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sc_muladd_gen(a, b, c)
}

/// `sc_reduce($s)`: reduce a 64-byte value mod l.
pub fn sc_reduce(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sc_reduce_gen(s)
}

/// `ge_mul_l($A)`: the PHP loop never feeds its result back, so only the last step counts.
pub fn ge_mul_l(a: &GeP3) -> GeP3 {
    const ASLIDE: [i64; 253] = [
        13, 0, 0, 0, 0, -1, 0, 0, 0, 0, -11, 0, 0, 0, 0, 0, 0, -5, 0, 0, 0, 0, 0, 0, -3, 0, 0, 0,
        0, -13, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, -13, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0,
        0, 0, 11, 0, 0, 0, 0, 0, 11, 0, 0, 0, 0, -13, 0, 0, 0, 0, 0, 0, -3, 0, 0, 0, 0, 0, -1, 0,
        0, 0, 0, 3, 0, 0, 0, 0, -11, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, -1, 0, 0, 0, 0, -1, 0,
        0, 0, 0, 7, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
    ];
    let mut ai: Vec<GeCached> = vec![ge_p3_to_cached(&GeP3::default()); 8];
    ai[0] = ge_p3_to_cached(a);
    let t = ge_p3_dbl(a);
    let a2 = ge_p1p1_to_p3(&t);
    for i in 1..8 {
        let t = ge_add(&a2, &ai[i - 1]);
        let u = ge_p1p1_to_p3(&t);
        ai[i] = ge_p3_to_cached(&u);
    }
    let r = ge_p3_0();
    let mut t = GeP1p1::default();
    for i in (0..=252usize).rev() {
        t = ge_p3_dbl(&r);
        if ASLIDE[i] > 0 {
            let u = ge_p1p1_to_p3(&t);
            t = ge_add(&u, &ai[(ASLIDE[i] / 2) as usize]);
        } else if ASLIDE[i] < 0 {
            let u = ge_p1p1_to_p3(&t);
            t = ge_sub(&u, &ai[((-ASLIDE[i]) / 2) as usize]);
        }
    }
    ge_p1p1_to_p3(&t)
}

/// `sc25519_mul($a, $b)`
pub fn sc25519_mul(a: &[u8], b: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sc25519_mul_gen(a, b)
}

/// `sc25519_sq($s)`
pub fn sc25519_sq(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sc25519_mul(s, s)
}

/// `sc25519_sqmul($s, $n, $a)`
pub fn sc25519_sqmul(s: &[u8], n: i64, a: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut s = s.to_vec();
    for _ in 0..n {
        s = sc25519_sq(&s)?;
    }
    sc25519_mul(&s, a)
}

/// `sc25519_invert($s)`: inverse mod l via a fixed addition chain.
#[allow(clippy::just_underscores_and_digits)]
pub fn sc25519_invert(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let m = sc25519_mul;
    let q = sc25519_sq;
    let _10 = q(s)?;
    let _11 = m(s, &_10)?;
    let _100 = m(s, &_11)?;
    let _1000 = q(&_100)?;
    let _1010 = m(&_10, &_1000)?;
    let _1011 = m(s, &_1010)?;
    let _10000 = q(&_1000)?;
    let _10110 = q(&_1011)?;
    let _100000 = m(&_1010, &_10110)?;
    let _100110 = m(&_10000, &_10110)?;
    let _1000000 = q(&_100000)?;
    let _1010000 = m(&_10000, &_1000000)?;
    let _1010011 = m(&_11, &_1010000)?;
    let _1100011 = m(&_10000, &_1010011)?;
    let _1100111 = m(&_100, &_1100011)?;
    let _1101011 = m(&_100, &_1100111)?;
    let _10010011 = m(&_1000000, &_1010011)?;
    let _10010111 = m(&_100, &_10010011)?;
    let _10111101 = m(&_100110, &_10010111)?;
    let _11010011 = m(&_10110, &_10111101)?;
    let _11100111 = m(&_1010000, &_10010111)?;
    let _11101011 = m(&_100, &_11100111)?;
    let _11110101 = m(&_1010, &_11101011)?;
    let mut recip = m(&_1011, &_11110101)?;
    recip = sc25519_sqmul(&recip, 126, &_1010011)?;
    recip = sc25519_sqmul(&recip, 9, &_10)?;
    recip = m(&recip, &_11110101)?;
    recip = sc25519_sqmul(&recip, 7, &_1100111)?;
    recip = sc25519_sqmul(&recip, 9, &_11110101)?;
    recip = sc25519_sqmul(&recip, 11, &_10111101)?;
    recip = sc25519_sqmul(&recip, 8, &_11100111)?;
    recip = sc25519_sqmul(&recip, 9, &_1101011)?;
    recip = sc25519_sqmul(&recip, 6, &_1011)?;
    recip = sc25519_sqmul(&recip, 14, &_10010011)?;
    recip = sc25519_sqmul(&recip, 10, &_1100011)?;
    recip = sc25519_sqmul(&recip, 9, &_10010111)?;
    recip = sc25519_sqmul(&recip, 10, &_11110101)?;
    recip = sc25519_sqmul(&recip, 8, &_11010011)?;
    sc25519_sqmul(&recip, 8, &_11101011)
}

/// `clamp($s)`: `$s_[0] &= 248; $s_[31] |= 64; $s_[31] &= 127;` on an `array_values(unpack)`
/// list. Missing keys are created (as `null` operands, i.e. 0) at the end of the PHP array,
/// so their bytes follow the existing ones when packed.
pub fn clamp(s: &[u8]) -> Vec<u8> {
    let mut items: Vec<(usize, i64)> = s
        .iter()
        .enumerate()
        .map(|(i, &b)| (i, i64::from(b)))
        .collect();
    let mut apply = |key: usize, f: &dyn Fn(i64) -> i64| {
        if let Some(slot) = items.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = f(slot.1);
        } else {
            items.push((key, f(0)));
        }
    };
    apply(0, &|v| v & 248);
    apply(31, &|v| v | 64);
    apply(31, &|v| v & 127);
    items.iter().map(|&(_, v)| (v & 0xff) as u8).collect()
}

// ---- mechanically translated from the PHP source ----

#[allow(unused_assignments)]
fn sc_muladd_gen(a: &[u8], b: &[u8], c: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let ld3 = |s: &[u8], at: i64| -> Result<W, SodiumError> {
        Ok(W(util::load_3_bytes(&util::substr_bytes(s, at, Some(3)))?))
    };
    let ld4 = |s: &[u8], at: i64| -> Result<W, SodiumError> {
        Ok(W(util::load_4_bytes(&util::substr_bytes(s, at, Some(4)))?))
    };
    let a0 = W(2097151) & ld3(a, 0)?;
    let a1 = W(2097151) & (ld4(a, 2)? >> 5);
    let a2 = W(2097151) & (ld3(a, 5)? >> 2);
    let a3 = W(2097151) & (ld4(a, 7)? >> 7);
    let a4 = W(2097151) & (ld4(a, 10)? >> 4);
    let a5 = W(2097151) & (ld3(a, 13)? >> 1);
    let a6 = W(2097151) & (ld4(a, 15)? >> 6);
    let a7 = W(2097151) & (ld3(a, 18)? >> 3);
    let a8 = W(2097151) & ld3(a, 21)?;
    let a9 = W(2097151) & (ld4(a, 23)? >> 5);
    let a10 = W(2097151) & (ld3(a, 26)? >> 2);
    let a11 = ld4(a, 28)? >> 7;
    let b0 = W(2097151) & ld3(b, 0)?;
    let b1 = W(2097151) & (ld4(b, 2)? >> 5);
    let b2 = W(2097151) & (ld3(b, 5)? >> 2);
    let b3 = W(2097151) & (ld4(b, 7)? >> 7);
    let b4 = W(2097151) & (ld4(b, 10)? >> 4);
    let b5 = W(2097151) & (ld3(b, 13)? >> 1);
    let b6 = W(2097151) & (ld4(b, 15)? >> 6);
    let b7 = W(2097151) & (ld3(b, 18)? >> 3);
    let b8 = W(2097151) & ld3(b, 21)?;
    let b9 = W(2097151) & (ld4(b, 23)? >> 5);
    let b10 = W(2097151) & (ld3(b, 26)? >> 2);
    let b11 = ld4(b, 28)? >> 7;
    let c0 = W(2097151) & ld3(c, 0)?;
    let c1 = W(2097151) & (ld4(c, 2)? >> 5);
    let c2 = W(2097151) & (ld3(c, 5)? >> 2);
    let c3 = W(2097151) & (ld4(c, 7)? >> 7);
    let c4 = W(2097151) & (ld4(c, 10)? >> 4);
    let c5 = W(2097151) & (ld3(c, 13)? >> 1);
    let c6 = W(2097151) & (ld4(c, 15)? >> 6);
    let c7 = W(2097151) & (ld3(c, 18)? >> 3);
    let c8 = W(2097151) & ld3(c, 21)?;
    let c9 = W(2097151) & (ld4(c, 23)? >> 5);
    let c10 = W(2097151) & (ld3(c, 26)? >> 2);
    let c11 = ld4(c, 28)? >> 7;
    let mut s0 = c0 + mul(a0, b0, 24);
    let mut s1 = c1 + mul(a0, b1, 24) + mul(a1, b0, 24);
    let mut s2 = c2 + mul(a0, b2, 24) + mul(a1, b1, 24) + mul(a2, b0, 24);
    let mut s3 = c3 + mul(a0, b3, 24) + mul(a1, b2, 24) + mul(a2, b1, 24) + mul(a3, b0, 24);
    let mut s4 = c4
        + mul(a0, b4, 24)
        + mul(a1, b3, 24)
        + mul(a2, b2, 24)
        + mul(a3, b1, 24)
        + mul(a4, b0, 24);
    let mut s5 = c5
        + mul(a0, b5, 24)
        + mul(a1, b4, 24)
        + mul(a2, b3, 24)
        + mul(a3, b2, 24)
        + mul(a4, b1, 24)
        + mul(a5, b0, 24);
    let mut s6 = c6
        + mul(a0, b6, 24)
        + mul(a1, b5, 24)
        + mul(a2, b4, 24)
        + mul(a3, b3, 24)
        + mul(a4, b2, 24)
        + mul(a5, b1, 24)
        + mul(a6, b0, 24);
    let mut s7 = c7
        + mul(a0, b7, 24)
        + mul(a1, b6, 24)
        + mul(a2, b5, 24)
        + mul(a3, b4, 24)
        + mul(a4, b3, 24)
        + mul(a5, b2, 24)
        + mul(a6, b1, 24)
        + mul(a7, b0, 24);
    let mut s8 = c8
        + mul(a0, b8, 24)
        + mul(a1, b7, 24)
        + mul(a2, b6, 24)
        + mul(a3, b5, 24)
        + mul(a4, b4, 24)
        + mul(a5, b3, 24)
        + mul(a6, b2, 24)
        + mul(a7, b1, 24)
        + mul(a8, b0, 24);
    let mut s9 = c9
        + mul(a0, b9, 24)
        + mul(a1, b8, 24)
        + mul(a2, b7, 24)
        + mul(a3, b6, 24)
        + mul(a4, b5, 24)
        + mul(a5, b4, 24)
        + mul(a6, b3, 24)
        + mul(a7, b2, 24)
        + mul(a8, b1, 24)
        + mul(a9, b0, 24);
    let mut s10 = c10
        + mul(a0, b10, 24)
        + mul(a1, b9, 24)
        + mul(a2, b8, 24)
        + mul(a3, b7, 24)
        + mul(a4, b6, 24)
        + mul(a5, b5, 24)
        + mul(a6, b4, 24)
        + mul(a7, b3, 24)
        + mul(a8, b2, 24)
        + mul(a9, b1, 24)
        + mul(a10, b0, 24);
    let mut s11 = c11
        + mul(a0, b11, 24)
        + mul(a1, b10, 24)
        + mul(a2, b9, 24)
        + mul(a3, b8, 24)
        + mul(a4, b7, 24)
        + mul(a5, b6, 24)
        + mul(a6, b5, 24)
        + mul(a7, b4, 24)
        + mul(a8, b3, 24)
        + mul(a9, b2, 24)
        + mul(a10, b1, 24)
        + mul(a11, b0, 24);
    let mut s12 = mul(a1, b11, 24)
        + mul(a2, b10, 24)
        + mul(a3, b9, 24)
        + mul(a4, b8, 24)
        + mul(a5, b7, 24)
        + mul(a6, b6, 24)
        + mul(a7, b5, 24)
        + mul(a8, b4, 24)
        + mul(a9, b3, 24)
        + mul(a10, b2, 24)
        + mul(a11, b1, 24);
    let mut s13 = mul(a2, b11, 24)
        + mul(a3, b10, 24)
        + mul(a4, b9, 24)
        + mul(a5, b8, 24)
        + mul(a6, b7, 24)
        + mul(a7, b6, 24)
        + mul(a8, b5, 24)
        + mul(a9, b4, 24)
        + mul(a10, b3, 24)
        + mul(a11, b2, 24);
    let mut s14 = mul(a3, b11, 24)
        + mul(a4, b10, 24)
        + mul(a5, b9, 24)
        + mul(a6, b8, 24)
        + mul(a7, b7, 24)
        + mul(a8, b6, 24)
        + mul(a9, b5, 24)
        + mul(a10, b4, 24)
        + mul(a11, b3, 24);
    let mut s15 = mul(a4, b11, 24)
        + mul(a5, b10, 24)
        + mul(a6, b9, 24)
        + mul(a7, b8, 24)
        + mul(a8, b7, 24)
        + mul(a9, b6, 24)
        + mul(a10, b5, 24)
        + mul(a11, b4, 24);
    let mut s16 = mul(a5, b11, 24)
        + mul(a6, b10, 24)
        + mul(a7, b9, 24)
        + mul(a8, b8, 24)
        + mul(a9, b7, 24)
        + mul(a10, b6, 24)
        + mul(a11, b5, 24);
    let mut s17 = mul(a6, b11, 24)
        + mul(a7, b10, 24)
        + mul(a8, b9, 24)
        + mul(a9, b8, 24)
        + mul(a10, b7, 24)
        + mul(a11, b6, 24);
    let mut s18 =
        mul(a7, b11, 24) + mul(a8, b10, 24) + mul(a9, b9, 24) + mul(a10, b8, 24) + mul(a11, b7, 24);
    let mut s19 = mul(a8, b11, 24) + mul(a9, b10, 24) + mul(a10, b9, 24) + mul(a11, b8, 24);
    let mut s20 = mul(a9, b11, 24) + mul(a10, b10, 24) + mul(a11, b9, 24);
    let mut s21 = mul(a10, b11, 24) + mul(a11, b10, 24);
    let mut s22 = mul(a11, b11, 24);
    let mut s23 = W(0);
    let mut carry0 = (s0 + (W(1) << 20)) >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    let mut carry2 = (s2 + (W(1) << 20)) >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    let mut carry4 = (s4 + (W(1) << 20)) >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    let mut carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    let mut carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    let mut carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    let mut carry12 = (s12 + (W(1) << 20)) >> 21;
    s13 += carry12;
    s12 -= carry12 << 21;
    let mut carry14 = (s14 + (W(1) << 20)) >> 21;
    s15 += carry14;
    s14 -= carry14 << 21;
    let mut carry16 = (s16 + (W(1) << 20)) >> 21;
    s17 += carry16;
    s16 -= carry16 << 21;
    let carry18 = (s18 + (W(1) << 20)) >> 21;
    s19 += carry18;
    s18 -= carry18 << 21;
    let carry20 = (s20 + (W(1) << 20)) >> 21;
    s21 += carry20;
    s20 -= carry20 << 21;
    let carry22 = (s22 + (W(1) << 20)) >> 21;
    s23 += carry22;
    s22 -= carry22 << 21;
    let mut carry1 = (s1 + (W(1) << 20)) >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    let mut carry3 = (s3 + (W(1) << 20)) >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    let mut carry5 = (s5 + (W(1) << 20)) >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    let mut carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    let mut carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    let mut carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    let mut carry13 = (s13 + (W(1) << 20)) >> 21;
    s14 += carry13;
    s13 -= carry13 << 21;
    let mut carry15 = (s15 + (W(1) << 20)) >> 21;
    s16 += carry15;
    s15 -= carry15 << 21;
    let carry17 = (s17 + (W(1) << 20)) >> 21;
    s18 += carry17;
    s17 -= carry17 << 21;
    let carry19 = (s19 + (W(1) << 20)) >> 21;
    s20 += carry19;
    s19 -= carry19 << 21;
    let carry21 = (s21 + (W(1) << 20)) >> 21;
    s22 += carry21;
    s21 -= carry21 << 21;
    s11 += mul(s23, W(666643), 20);
    s12 += mul(s23, W(470296), 19);
    s13 += mul(s23, W(654183), 20);
    s14 -= mul(s23, W(997805), 20);
    s15 += mul(s23, W(136657), 18);
    s16 -= mul(s23, W(683901), 20);
    s10 += mul(s22, W(666643), 20);
    s11 += mul(s22, W(470296), 19);
    s12 += mul(s22, W(654183), 20);
    s13 -= mul(s22, W(997805), 20);
    s14 += mul(s22, W(136657), 18);
    s15 -= mul(s22, W(683901), 20);
    s9 += mul(s21, W(666643), 20);
    s10 += mul(s21, W(470296), 19);
    s11 += mul(s21, W(654183), 20);
    s12 -= mul(s21, W(997805), 20);
    s13 += mul(s21, W(136657), 18);
    s14 -= mul(s21, W(683901), 20);
    s8 += mul(s20, W(666643), 20);
    s9 += mul(s20, W(470296), 19);
    s10 += mul(s20, W(654183), 20);
    s11 -= mul(s20, W(997805), 20);
    s12 += mul(s20, W(136657), 18);
    s13 -= mul(s20, W(683901), 20);
    s7 += mul(s19, W(666643), 20);
    s8 += mul(s19, W(470296), 19);
    s9 += mul(s19, W(654183), 20);
    s10 -= mul(s19, W(997805), 20);
    s11 += mul(s19, W(136657), 18);
    s12 -= mul(s19, W(683901), 20);
    s6 += mul(s18, W(666643), 20);
    s7 += mul(s18, W(470296), 19);
    s8 += mul(s18, W(654183), 20);
    s9 -= mul(s18, W(997805), 20);
    s10 += mul(s18, W(136657), 18);
    s11 -= mul(s18, W(683901), 20);
    carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    carry12 = (s12 + (W(1) << 20)) >> 21;
    s13 += carry12;
    s12 -= carry12 << 21;
    carry14 = (s14 + (W(1) << 20)) >> 21;
    s15 += carry14;
    s14 -= carry14 << 21;
    carry16 = (s16 + (W(1) << 20)) >> 21;
    s17 += carry16;
    s16 -= carry16 << 21;
    carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    carry13 = (s13 + (W(1) << 20)) >> 21;
    s14 += carry13;
    s13 -= carry13 << 21;
    carry15 = (s15 + (W(1) << 20)) >> 21;
    s16 += carry15;
    s15 -= carry15 << 21;
    s5 += mul(s17, W(666643), 20);
    s6 += mul(s17, W(470296), 19);
    s7 += mul(s17, W(654183), 20);
    s8 -= mul(s17, W(997805), 20);
    s9 += mul(s17, W(136657), 18);
    s10 -= mul(s17, W(683901), 20);
    s4 += mul(s16, W(666643), 20);
    s5 += mul(s16, W(470296), 19);
    s6 += mul(s16, W(654183), 20);
    s7 -= mul(s16, W(997805), 20);
    s8 += mul(s16, W(136657), 18);
    s9 -= mul(s16, W(683901), 20);
    s3 += mul(s15, W(666643), 20);
    s4 += mul(s15, W(470296), 19);
    s5 += mul(s15, W(654183), 20);
    s6 -= mul(s15, W(997805), 20);
    s7 += mul(s15, W(136657), 18);
    s8 -= mul(s15, W(683901), 20);
    s2 += mul(s14, W(666643), 20);
    s3 += mul(s14, W(470296), 19);
    s4 += mul(s14, W(654183), 20);
    s5 -= mul(s14, W(997805), 20);
    s6 += mul(s14, W(136657), 18);
    s7 -= mul(s14, W(683901), 20);
    s1 += mul(s13, W(666643), 20);
    s2 += mul(s13, W(470296), 19);
    s3 += mul(s13, W(654183), 20);
    s4 -= mul(s13, W(997805), 20);
    s5 += mul(s13, W(136657), 18);
    s6 -= mul(s13, W(683901), 20);
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    s12 = W(0);
    carry0 = (s0 + (W(1) << 20)) >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry2 = (s2 + (W(1) << 20)) >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry4 = (s4 + (W(1) << 20)) >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    carry1 = (s1 + (W(1) << 20)) >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry3 = (s3 + (W(1) << 20)) >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry5 = (s5 + (W(1) << 20)) >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    s12 = W(0);
    carry0 = s0 >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry1 = s1 >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry2 = s2 >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry3 = s3 >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry4 = s4 >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry5 = s5 >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry6 = s6 >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry7 = s7 >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry8 = s8 >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry9 = s9 >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry10 = s10 >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    carry11 = s11 >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    carry0 = s0 >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry1 = s1 >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry2 = s2 >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry3 = s3 >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry4 = s4 >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry5 = s5 >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry6 = s6 >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry7 = s7 >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry8 = s8 >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry9 = s9 >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry10 = s10 >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    let arr: [W; 32] = [
        (W(0xff) & (s0 >> 0)),
        (W(0xff) & (s0 >> 8)),
        (W(0xff) & ((s0 >> 16) | s1 << 5)),
        (W(0xff) & (s1 >> 3)),
        (W(0xff) & (s1 >> 11)),
        (W(0xff) & ((s1 >> 19) | s2 << 2)),
        (W(0xff) & (s2 >> 6)),
        (W(0xff) & ((s2 >> 14) | s3 << 7)),
        (W(0xff) & (s3 >> 1)),
        (W(0xff) & (s3 >> 9)),
        (W(0xff) & ((s3 >> 17) | s4 << 4)),
        (W(0xff) & (s4 >> 4)),
        (W(0xff) & (s4 >> 12)),
        (W(0xff) & ((s4 >> 20) | s5 << 1)),
        (W(0xff) & (s5 >> 7)),
        (W(0xff) & ((s5 >> 15) | s6 << 6)),
        (W(0xff) & (s6 >> 2)),
        (W(0xff) & (s6 >> 10)),
        (W(0xff) & ((s6 >> 18) | s7 << 3)),
        (W(0xff) & (s7 >> 5)),
        (W(0xff) & (s7 >> 13)),
        (W(0xff) & (s8 >> 0)),
        (W(0xff) & (s8 >> 8)),
        (W(0xff) & ((s8 >> 16) | s9 << 5)),
        (W(0xff) & (s9 >> 3)),
        (W(0xff) & (s9 >> 11)),
        (W(0xff) & ((s9 >> 19) | s10 << 2)),
        (W(0xff) & (s10 >> 6)),
        (W(0xff) & ((s10 >> 14) | s11 << 7)),
        (W(0xff) & (s11 >> 1)),
        (W(0xff) & (s11 >> 9)),
        W(0xff) & (s11 >> 17),
    ];
    Ok(ints_to_bytes(&arr))
}

#[allow(unused_assignments)]
fn sc_reduce_gen(s: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let ld3 = |s: &[u8], at: i64| -> Result<W, SodiumError> {
        Ok(W(util::load_3_bytes(&util::substr_bytes(s, at, Some(3)))?))
    };
    let ld4 = |s: &[u8], at: i64| -> Result<W, SodiumError> {
        Ok(W(util::load_4_bytes(&util::substr_bytes(s, at, Some(4)))?))
    };
    let mut s0 = W(2097151) & ld3(s, 0)?;
    let mut s1 = W(2097151) & (ld4(s, 2)? >> 5);
    let mut s2 = W(2097151) & (ld3(s, 5)? >> 2);
    let mut s3 = W(2097151) & (ld4(s, 7)? >> 7);
    let mut s4 = W(2097151) & (ld4(s, 10)? >> 4);
    let mut s5 = W(2097151) & (ld3(s, 13)? >> 1);
    let mut s6 = W(2097151) & (ld4(s, 15)? >> 6);
    let mut s7 = W(2097151) & (ld3(s, 18)? >> 3);
    let mut s8 = W(2097151) & ld3(s, 21)?;
    let mut s9 = W(2097151) & (ld4(s, 23)? >> 5);
    let mut s10 = W(2097151) & (ld3(s, 26)? >> 2);
    let mut s11 = W(2097151) & (ld4(s, 28)? >> 7);
    let mut s12 = W(2097151) & (ld4(s, 31)? >> 4);
    let mut s13 = W(2097151) & (ld3(s, 34)? >> 1);
    let mut s14 = W(2097151) & (ld4(s, 36)? >> 6);
    let mut s15 = W(2097151) & (ld3(s, 39)? >> 3);
    let mut s16 = W(2097151) & ld3(s, 42)?;
    let mut s17 = W(2097151) & (ld4(s, 44)? >> 5);
    let s18 = W(2097151) & (ld3(s, 47)? >> 2);
    let s19 = W(2097151) & (ld4(s, 49)? >> 7);
    let s20 = W(2097151) & (ld4(s, 52)? >> 4);
    let s21 = W(2097151) & (ld3(s, 55)? >> 1);
    let s22 = W(2097151) & (ld4(s, 57)? >> 6);
    let s23 = W(0x1fffffff) & (ld4(s, 60)? >> 3);
    s11 += mul(s23, W(666643), 20);
    s12 += mul(s23, W(470296), 19);
    s13 += mul(s23, W(654183), 20);
    s14 -= mul(s23, W(997805), 20);
    s15 += mul(s23, W(136657), 18);
    s16 -= mul(s23, W(683901), 20);
    s10 += mul(s22, W(666643), 20);
    s11 += mul(s22, W(470296), 19);
    s12 += mul(s22, W(654183), 20);
    s13 -= mul(s22, W(997805), 20);
    s14 += mul(s22, W(136657), 18);
    s15 -= mul(s22, W(683901), 20);
    s9 += mul(s21, W(666643), 20);
    s10 += mul(s21, W(470296), 19);
    s11 += mul(s21, W(654183), 20);
    s12 -= mul(s21, W(997805), 20);
    s13 += mul(s21, W(136657), 18);
    s14 -= mul(s21, W(683901), 20);
    s8 += mul(s20, W(666643), 20);
    s9 += mul(s20, W(470296), 19);
    s10 += mul(s20, W(654183), 20);
    s11 -= mul(s20, W(997805), 20);
    s12 += mul(s20, W(136657), 18);
    s13 -= mul(s20, W(683901), 20);
    s7 += mul(s19, W(666643), 20);
    s8 += mul(s19, W(470296), 19);
    s9 += mul(s19, W(654183), 20);
    s10 -= mul(s19, W(997805), 20);
    s11 += mul(s19, W(136657), 18);
    s12 -= mul(s19, W(683901), 20);
    s6 += mul(s18, W(666643), 20);
    s7 += mul(s18, W(470296), 19);
    s8 += mul(s18, W(654183), 20);
    s9 -= mul(s18, W(997805), 20);
    s10 += mul(s18, W(136657), 18);
    s11 -= mul(s18, W(683901), 20);
    let mut carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    let mut carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    let mut carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    let carry12 = (s12 + (W(1) << 20)) >> 21;
    s13 += carry12;
    s12 -= carry12 << 21;
    let carry14 = (s14 + (W(1) << 20)) >> 21;
    s15 += carry14;
    s14 -= carry14 << 21;
    let carry16 = (s16 + (W(1) << 20)) >> 21;
    s17 += carry16;
    s16 -= carry16 << 21;
    let mut carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    let mut carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    let mut carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    let carry13 = (s13 + (W(1) << 20)) >> 21;
    s14 += carry13;
    s13 -= carry13 << 21;
    let carry15 = (s15 + (W(1) << 20)) >> 21;
    s16 += carry15;
    s15 -= carry15 << 21;
    s5 += mul(s17, W(666643), 20);
    s6 += mul(s17, W(470296), 19);
    s7 += mul(s17, W(654183), 20);
    s8 -= mul(s17, W(997805), 20);
    s9 += mul(s17, W(136657), 18);
    s10 -= mul(s17, W(683901), 20);
    s4 += mul(s16, W(666643), 20);
    s5 += mul(s16, W(470296), 19);
    s6 += mul(s16, W(654183), 20);
    s7 -= mul(s16, W(997805), 20);
    s8 += mul(s16, W(136657), 18);
    s9 -= mul(s16, W(683901), 20);
    s3 += mul(s15, W(666643), 20);
    s4 += mul(s15, W(470296), 19);
    s5 += mul(s15, W(654183), 20);
    s6 -= mul(s15, W(997805), 20);
    s7 += mul(s15, W(136657), 18);
    s8 -= mul(s15, W(683901), 20);
    s2 += mul(s14, W(666643), 20);
    s3 += mul(s14, W(470296), 19);
    s4 += mul(s14, W(654183), 20);
    s5 -= mul(s14, W(997805), 20);
    s6 += mul(s14, W(136657), 18);
    s7 -= mul(s14, W(683901), 20);
    s1 += mul(s13, W(666643), 20);
    s2 += mul(s13, W(470296), 19);
    s3 += mul(s13, W(654183), 20);
    s4 -= mul(s13, W(997805), 20);
    s5 += mul(s13, W(136657), 18);
    s6 -= mul(s13, W(683901), 20);
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    s12 = W(0);
    let mut carry0 = (s0 + (W(1) << 20)) >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    let mut carry2 = (s2 + (W(1) << 20)) >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    let mut carry4 = (s4 + (W(1) << 20)) >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    let mut carry1 = (s1 + (W(1) << 20)) >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    let mut carry3 = (s3 + (W(1) << 20)) >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    let mut carry5 = (s5 + (W(1) << 20)) >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    s12 = W(0);
    carry0 = s0 >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry1 = s1 >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry2 = s2 >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry3 = s3 >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry4 = s4 >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry5 = s5 >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry6 = s6 >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry7 = s7 >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry8 = s8 >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry9 = s9 >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry10 = s10 >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    carry11 = s11 >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    carry0 = s0 >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry1 = s1 >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry2 = s2 >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry3 = s3 >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry4 = s4 >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry5 = s5 >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry6 = s6 >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry7 = s7 >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry8 = s8 >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry9 = s9 >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry10 = s10 >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    let arr: [W; 32] = [
        (W(0xff) & (s0 >> 0)),
        (W(0xff) & (s0 >> 8)),
        (W(0xff) & ((s0 >> 16) | s1 << 5)),
        (W(0xff) & (s1 >> 3)),
        (W(0xff) & (s1 >> 11)),
        (W(0xff) & ((s1 >> 19) | s2 << 2)),
        (W(0xff) & (s2 >> 6)),
        (W(0xff) & ((s2 >> 14) | s3 << 7)),
        (W(0xff) & (s3 >> 1)),
        (W(0xff) & (s3 >> 9)),
        (W(0xff) & ((s3 >> 17) | s4 << 4)),
        (W(0xff) & (s4 >> 4)),
        (W(0xff) & (s4 >> 12)),
        (W(0xff) & ((s4 >> 20) | s5 << 1)),
        (W(0xff) & (s5 >> 7)),
        (W(0xff) & ((s5 >> 15) | s6 << 6)),
        (W(0xff) & (s6 >> 2)),
        (W(0xff) & (s6 >> 10)),
        (W(0xff) & ((s6 >> 18) | s7 << 3)),
        (W(0xff) & (s7 >> 5)),
        (W(0xff) & (s7 >> 13)),
        (W(0xff) & (s8 >> 0)),
        (W(0xff) & (s8 >> 8)),
        (W(0xff) & ((s8 >> 16) | s9 << 5)),
        (W(0xff) & (s9 >> 3)),
        (W(0xff) & (s9 >> 11)),
        (W(0xff) & ((s9 >> 19) | s10 << 2)),
        (W(0xff) & (s10 >> 6)),
        (W(0xff) & ((s10 >> 14) | s11 << 7)),
        (W(0xff) & (s11 >> 1)),
        (W(0xff) & (s11 >> 9)),
        (W(0xff) & (s11 >> 17)),
    ];
    Ok(ints_to_bytes(&arr))
}

#[allow(unused_assignments)]
fn sc25519_mul_gen(a: &[u8], b: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let ld3 = |s: &[u8], at: i64| -> Result<W, SodiumError> {
        Ok(W(util::load_3_bytes(&util::substr_bytes(s, at, Some(3)))?))
    };
    let ld4 = |s: &[u8], at: i64| -> Result<W, SodiumError> {
        Ok(W(util::load_4_bytes(&util::substr_bytes(s, at, Some(4)))?))
    };
    let mut s = [W(0); 32];
    let a0 = W(2097151) & ld3(a, 0)?;
    let a1 = W(2097151) & (ld4(a, 2)? >> 5);
    let a2 = W(2097151) & (ld3(a, 5)? >> 2);
    let a3 = W(2097151) & (ld4(a, 7)? >> 7);
    let a4 = W(2097151) & (ld4(a, 10)? >> 4);
    let a5 = W(2097151) & (ld3(a, 13)? >> 1);
    let a6 = W(2097151) & (ld4(a, 15)? >> 6);
    let a7 = W(2097151) & (ld3(a, 18)? >> 3);
    let a8 = W(2097151) & ld3(a, 21)?;
    let a9 = W(2097151) & (ld4(a, 23)? >> 5);
    let a10 = W(2097151) & (ld3(a, 26)? >> 2);
    let a11 = ld4(a, 28)? >> 7;
    let b0 = W(2097151) & ld3(b, 0)?;
    let b1 = W(2097151) & (ld4(b, 2)? >> 5);
    let b2 = W(2097151) & (ld3(b, 5)? >> 2);
    let b3 = W(2097151) & (ld4(b, 7)? >> 7);
    let b4 = W(2097151) & (ld4(b, 10)? >> 4);
    let b5 = W(2097151) & (ld3(b, 13)? >> 1);
    let b6 = W(2097151) & (ld4(b, 15)? >> 6);
    let b7 = W(2097151) & (ld3(b, 18)? >> 3);
    let b8 = W(2097151) & ld3(b, 21)?;
    let b9 = W(2097151) & (ld4(b, 23)? >> 5);
    let b10 = W(2097151) & (ld3(b, 26)? >> 2);
    let b11 = ld4(b, 28)? >> 7;
    let mut s0 = mul(a0, b0, 22);
    let mut s1 = mul(a0, b1, 22) + mul(a1, b0, 22);
    let mut s2 = mul(a0, b2, 22) + mul(a1, b1, 22) + mul(a2, b0, 22);
    let mut s3 = mul(a0, b3, 22) + mul(a1, b2, 22) + mul(a2, b1, 22) + mul(a3, b0, 22);
    let mut s4 =
        mul(a0, b4, 22) + mul(a1, b3, 22) + mul(a2, b2, 22) + mul(a3, b1, 22) + mul(a4, b0, 22);
    let mut s5 = mul(a0, b5, 22)
        + mul(a1, b4, 22)
        + mul(a2, b3, 22)
        + mul(a3, b2, 22)
        + mul(a4, b1, 22)
        + mul(a5, b0, 22);
    let mut s6 = mul(a0, b6, 22)
        + mul(a1, b5, 22)
        + mul(a2, b4, 22)
        + mul(a3, b3, 22)
        + mul(a4, b2, 22)
        + mul(a5, b1, 22)
        + mul(a6, b0, 22);
    let mut s7 = mul(a0, b7, 22)
        + mul(a1, b6, 22)
        + mul(a2, b5, 22)
        + mul(a3, b4, 22)
        + mul(a4, b3, 22)
        + mul(a5, b2, 22)
        + mul(a6, b1, 22)
        + mul(a7, b0, 22);
    let mut s8 = mul(a0, b8, 22)
        + mul(a1, b7, 22)
        + mul(a2, b6, 22)
        + mul(a3, b5, 22)
        + mul(a4, b4, 22)
        + mul(a5, b3, 22)
        + mul(a6, b2, 22)
        + mul(a7, b1, 22)
        + mul(a8, b0, 22);
    let mut s9 = mul(a0, b9, 22)
        + mul(a1, b8, 22)
        + mul(a2, b7, 22)
        + mul(a3, b6, 22)
        + mul(a4, b5, 22)
        + mul(a5, b4, 22)
        + mul(a6, b3, 22)
        + mul(a7, b2, 22)
        + mul(a8, b1, 22)
        + mul(a9, b0, 22);
    let mut s10 = mul(a0, b10, 22)
        + mul(a1, b9, 22)
        + mul(a2, b8, 22)
        + mul(a3, b7, 22)
        + mul(a4, b6, 22)
        + mul(a5, b5, 22)
        + mul(a6, b4, 22)
        + mul(a7, b3, 22)
        + mul(a8, b2, 22)
        + mul(a9, b1, 22)
        + mul(a10, b0, 22);
    let mut s11 = mul(a0, b11, 22)
        + mul(a1, b10, 22)
        + mul(a2, b9, 22)
        + mul(a3, b8, 22)
        + mul(a4, b7, 22)
        + mul(a5, b6, 22)
        + mul(a6, b5, 22)
        + mul(a7, b4, 22)
        + mul(a8, b3, 22)
        + mul(a9, b2, 22)
        + mul(a10, b1, 22)
        + mul(a11, b0, 22);
    let mut s12 = mul(a1, b11, 22)
        + mul(a2, b10, 22)
        + mul(a3, b9, 22)
        + mul(a4, b8, 22)
        + mul(a5, b7, 22)
        + mul(a6, b6, 22)
        + mul(a7, b5, 22)
        + mul(a8, b4, 22)
        + mul(a9, b3, 22)
        + mul(a10, b2, 22)
        + mul(a11, b1, 22);
    let mut s13 = mul(a2, b11, 22)
        + mul(a3, b10, 22)
        + mul(a4, b9, 22)
        + mul(a5, b8, 22)
        + mul(a6, b7, 22)
        + mul(a7, b6, 22)
        + mul(a8, b5, 22)
        + mul(a9, b4, 22)
        + mul(a10, b3, 22)
        + mul(a11, b2, 22);
    let mut s14 = mul(a3, b11, 22)
        + mul(a4, b10, 22)
        + mul(a5, b9, 22)
        + mul(a6, b8, 22)
        + mul(a7, b7, 22)
        + mul(a8, b6, 22)
        + mul(a9, b5, 22)
        + mul(a10, b4, 22)
        + mul(a11, b3, 22);
    let mut s15 = mul(a4, b11, 22)
        + mul(a5, b10, 22)
        + mul(a6, b9, 22)
        + mul(a7, b8, 22)
        + mul(a8, b7, 22)
        + mul(a9, b6, 22)
        + mul(a10, b5, 22)
        + mul(a11, b4, 22);
    let mut s16 = mul(a5, b11, 22)
        + mul(a6, b10, 22)
        + mul(a7, b9, 22)
        + mul(a8, b8, 22)
        + mul(a9, b7, 22)
        + mul(a10, b6, 22)
        + mul(a11, b5, 22);
    let mut s17 = mul(a6, b11, 22)
        + mul(a7, b10, 22)
        + mul(a8, b9, 22)
        + mul(a9, b8, 22)
        + mul(a10, b7, 22)
        + mul(a11, b6, 22);
    let mut s18 =
        mul(a7, b11, 22) + mul(a8, b10, 22) + mul(a9, b9, 22) + mul(a10, b8, 22) + mul(a11, b7, 22);
    let mut s19 = mul(a8, b11, 22) + mul(a9, b10, 22) + mul(a10, b9, 22) + mul(a11, b8, 22);
    let mut s20 = mul(a9, b11, 22) + mul(a10, b10, 22) + mul(a11, b9, 22);
    let mut s21 = mul(a10, b11, 22) + mul(a11, b10, 22);
    let mut s22 = mul(a11, b11, 22);
    let mut s23 = W(0);
    let mut carry0 = (s0 + (W(1) << 20)) >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    let mut carry2 = (s2 + (W(1) << 20)) >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    let mut carry4 = (s4 + (W(1) << 20)) >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    let mut carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    let mut carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    let mut carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    let mut carry12 = (s12 + (W(1) << 20)) >> 21;
    s13 += carry12;
    s12 -= carry12 << 21;
    let mut carry14 = (s14 + (W(1) << 20)) >> 21;
    s15 += carry14;
    s14 -= carry14 << 21;
    let mut carry16 = (s16 + (W(1) << 20)) >> 21;
    s17 += carry16;
    s16 -= carry16 << 21;
    let carry18 = (s18 + (W(1) << 20)) >> 21;
    s19 += carry18;
    s18 -= carry18 << 21;
    let carry20 = (s20 + (W(1) << 20)) >> 21;
    s21 += carry20;
    s20 -= carry20 << 21;
    let carry22 = (s22 + (W(1) << 20)) >> 21;
    s23 += carry22;
    s22 -= carry22 << 21;
    let mut carry1 = (s1 + (W(1) << 20)) >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    let mut carry3 = (s3 + (W(1) << 20)) >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    let mut carry5 = (s5 + (W(1) << 20)) >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    let mut carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    let mut carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    let mut carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    let mut carry13 = (s13 + (W(1) << 20)) >> 21;
    s14 += carry13;
    s13 -= carry13 << 21;
    let mut carry15 = (s15 + (W(1) << 20)) >> 21;
    s16 += carry15;
    s15 -= carry15 << 21;
    let carry17 = (s17 + (W(1) << 20)) >> 21;
    s18 += carry17;
    s17 -= carry17 << 21;
    let carry19 = (s19 + (W(1) << 20)) >> 21;
    s20 += carry19;
    s19 -= carry19 << 21;
    let carry21 = (s21 + (W(1) << 20)) >> 21;
    s22 += carry21;
    s21 -= carry21 << 21;
    s11 += mul(s23, W(666643), 20);
    s12 += mul(s23, W(470296), 19);
    s13 += mul(s23, W(654183), 20);
    s14 -= mul(s23, W(997805), 20);
    s15 += mul(s23, W(136657), 18);
    s16 -= mul(s23, W(683901), 20);
    s10 += mul(s22, W(666643), 20);
    s11 += mul(s22, W(470296), 19);
    s12 += mul(s22, W(654183), 20);
    s13 -= mul(s22, W(997805), 20);
    s14 += mul(s22, W(136657), 18);
    s15 -= mul(s22, W(683901), 20);
    s9 += mul(s21, W(666643), 20);
    s10 += mul(s21, W(470296), 19);
    s11 += mul(s21, W(654183), 20);
    s12 -= mul(s21, W(997805), 20);
    s13 += mul(s21, W(136657), 18);
    s14 -= mul(s21, W(683901), 20);
    s8 += mul(s20, W(666643), 20);
    s9 += mul(s20, W(470296), 19);
    s10 += mul(s20, W(654183), 20);
    s11 -= mul(s20, W(997805), 20);
    s12 += mul(s20, W(136657), 18);
    s13 -= mul(s20, W(683901), 20);
    s7 += mul(s19, W(666643), 20);
    s8 += mul(s19, W(470296), 19);
    s9 += mul(s19, W(654183), 20);
    s10 -= mul(s19, W(997805), 20);
    s11 += mul(s19, W(136657), 18);
    s12 -= mul(s19, W(683901), 20);
    s6 += mul(s18, W(666643), 20);
    s7 += mul(s18, W(470296), 19);
    s8 += mul(s18, W(654183), 20);
    s9 -= mul(s18, W(997805), 20);
    s10 += mul(s18, W(136657), 18);
    s11 -= mul(s18, W(683901), 20);
    carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    carry12 = (s12 + (W(1) << 20)) >> 21;
    s13 += carry12;
    s12 -= carry12 << 21;
    carry14 = (s14 + (W(1) << 20)) >> 21;
    s15 += carry14;
    s14 -= carry14 << 21;
    carry16 = (s16 + (W(1) << 20)) >> 21;
    s17 += carry16;
    s16 -= carry16 << 21;
    carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    carry13 = (s13 + (W(1) << 20)) >> 21;
    s14 += carry13;
    s13 -= carry13 << 21;
    carry15 = (s15 + (W(1) << 20)) >> 21;
    s16 += carry15;
    s15 -= carry15 << 21;
    s5 += mul(s17, W(666643), 20);
    s6 += mul(s17, W(470296), 19);
    s7 += mul(s17, W(654183), 20);
    s8 -= mul(s17, W(997805), 20);
    s9 += mul(s17, W(136657), 18);
    s10 -= mul(s17, W(683901), 20);
    s4 += mul(s16, W(666643), 20);
    s5 += mul(s16, W(470296), 19);
    s6 += mul(s16, W(654183), 20);
    s7 -= mul(s16, W(997805), 20);
    s8 += mul(s16, W(136657), 18);
    s9 -= mul(s16, W(683901), 20);
    s3 += mul(s15, W(666643), 20);
    s4 += mul(s15, W(470296), 19);
    s5 += mul(s15, W(654183), 20);
    s6 -= mul(s15, W(997805), 20);
    s7 += mul(s15, W(136657), 18);
    s8 -= mul(s15, W(683901), 20);
    s2 += mul(s14, W(666643), 20);
    s3 += mul(s14, W(470296), 19);
    s4 += mul(s14, W(654183), 20);
    s5 -= mul(s14, W(997805), 20);
    s6 += mul(s14, W(136657), 18);
    s7 -= mul(s14, W(683901), 20);
    s1 += mul(s13, W(666643), 20);
    s2 += mul(s13, W(470296), 19);
    s3 += mul(s13, W(654183), 20);
    s4 -= mul(s13, W(997805), 20);
    s5 += mul(s13, W(136657), 18);
    s6 -= mul(s13, W(683901), 20);
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    s12 = W(0);
    carry0 = (s0 + (W(1) << 20)) >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry2 = (s2 + (W(1) << 20)) >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry4 = (s4 + (W(1) << 20)) >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry6 = (s6 + (W(1) << 20)) >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry8 = (s8 + (W(1) << 20)) >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry10 = (s10 + (W(1) << 20)) >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    carry1 = (s1 + (W(1) << 20)) >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry3 = (s3 + (W(1) << 20)) >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry5 = (s5 + (W(1) << 20)) >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry7 = (s7 + (W(1) << 20)) >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry9 = (s9 + (W(1) << 20)) >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry11 = (s11 + (W(1) << 20)) >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    s12 = W(0);
    carry0 = s0 >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry1 = s1 >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry2 = s2 >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry3 = s3 >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry4 = s4 >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry5 = s5 >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry6 = s6 >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry7 = s7 >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry8 = s8 >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry9 = s9 >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry10 = s10 >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    carry11 = s11 >> 21;
    s12 += carry11;
    s11 -= carry11 << 21;
    s0 += mul(s12, W(666643), 20);
    s1 += mul(s12, W(470296), 19);
    s2 += mul(s12, W(654183), 20);
    s3 -= mul(s12, W(997805), 20);
    s4 += mul(s12, W(136657), 18);
    s5 -= mul(s12, W(683901), 20);
    carry0 = s0 >> 21;
    s1 += carry0;
    s0 -= carry0 << 21;
    carry1 = s1 >> 21;
    s2 += carry1;
    s1 -= carry1 << 21;
    carry2 = s2 >> 21;
    s3 += carry2;
    s2 -= carry2 << 21;
    carry3 = s3 >> 21;
    s4 += carry3;
    s3 -= carry3 << 21;
    carry4 = s4 >> 21;
    s5 += carry4;
    s4 -= carry4 << 21;
    carry5 = s5 >> 21;
    s6 += carry5;
    s5 -= carry5 << 21;
    carry6 = s6 >> 21;
    s7 += carry6;
    s6 -= carry6 << 21;
    carry7 = s7 >> 21;
    s8 += carry7;
    s7 -= carry7 << 21;
    carry8 = s8 >> 21;
    s9 += carry8;
    s8 -= carry8 << 21;
    carry9 = s9 >> 21;
    s10 += carry9;
    s9 -= carry9 << 21;
    carry10 = s10 >> 21;
    s11 += carry10;
    s10 -= carry10 << 21;
    s[0] = s0 >> 0;
    s[1] = s0 >> 8;
    s[2] = (s0 >> 16) | (s1 << 5);
    s[3] = s1 >> 3;
    s[4] = s1 >> 11;
    s[5] = (s1 >> 19) | (s2 << 2);
    s[6] = s2 >> 6;
    s[7] = (s2 >> 14) | (s3 << 7);
    s[8] = s3 >> 1;
    s[9] = s3 >> 9;
    s[10] = (s3 >> 17) | (s4 << 4);
    s[11] = s4 >> 4;
    s[12] = s4 >> 12;
    s[13] = (s4 >> 20) | (s5 << 1);
    s[14] = s5 >> 7;
    s[15] = (s5 >> 15) | (s6 << 6);
    s[16] = s6 >> 2;
    s[17] = s6 >> 10;
    s[18] = (s6 >> 18) | (s7 << 3);
    s[19] = s7 >> 5;
    s[20] = s7 >> 13;
    s[21] = s8 >> 0;
    s[22] = s8 >> 8;
    s[23] = (s8 >> 16) | (s9 << 5);
    s[24] = s9 >> 3;
    s[25] = s9 >> 11;
    s[26] = (s9 >> 19) | (s10 << 2);
    s[27] = s10 >> 6;
    s[28] = (s10 >> 14) | (s11 << 7);
    s[29] = s11 >> 1;
    s[30] = s11 >> 9;
    s[31] = s11 >> 17;
    Ok(ints_to_bytes(&s))
}
