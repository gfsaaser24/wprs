//! Port of `ParagonIE_Sodium_Core_X25519`
//! (`wp-includes/sodium_compat/src/Core/X25519.php`).

use super::curve25519::{
    Fe, fe_0, fe_1, fe_add, fe_copy, fe_frombytes, fe_invert, fe_mul, fe_sq, fe_sub, fe_tobytes,
};
use super::curve25519_ge::ge_scalarmult_base;
use super::{SodiumError, util};
use std::num::Wrapping;

type W = Wrapping<i64>;

#[allow(non_snake_case)]
fn W(v: i64) -> W {
    Wrapping(v)
}

fn mul(a: W, b: W, size: i64) -> W {
    Wrapping(util::mul_ints(a.0, b.0, size))
}

/// `$a[$i]` followed by `Util::chrToInt(...)`; an absent offset reads as `""`.
fn chr_at(s: &[u8], i: usize) -> Result<i64, SodiumError> {
    s.get(i).map(|&b| i64::from(b)).ok_or_else(|| {
        SodiumError::sodium("chrToInt() expects a string that is exactly 1 character long")
    })
}

/// `fe_cswap($f, $g, $b)`: constant-time conditional swap, in place.
pub fn fe_cswap(f: &mut Fe, g: &mut Fe, b: i64) {
    let b = b.wrapping_neg();
    let mut x = [0i64; 10];
    for (i, slot) in x.iter_mut().enumerate() {
        *slot = (f.e[i] ^ g.e[i]) & b;
    }
    for (i, v) in x.iter().enumerate() {
        f.e[i] ^= v;
        g.e[i] ^= v;
    }
}

/// `fe_mul121666($f)`
pub fn fe_mul121666(f: &Fe) -> Fe {
    let mut h = [W(0); 10];
    for (slot, limb) in h.iter_mut().zip(f.e) {
        *slot = mul(W(limb), W(121666), 17);
    }
    let one24 = W(1) << 24;
    let one25 = W(1) << 25;
    let carry9 = (h[9] + one24) >> 25;
    h[0] += mul(carry9, W(19), 5);
    h[9] -= carry9 << 25;
    for i in [1usize, 3, 5, 7] {
        let carry = (h[i] + one24) >> 25;
        h[i + 1] += carry;
        h[i] -= carry << 25;
    }
    for i in [0usize, 2, 4, 6, 8] {
        let carry = (h[i] + one25) >> 26;
        h[i + 1] += carry;
        h[i] -= carry << 26;
    }
    Fe { e: h.map(|v| v.0) }
}

/// `$e = '' . $n; $e[0] = ... & 248; $e[31] = (... & 127) | 64;`
fn clamp_scalar(n: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut e = n.to_vec();
    let first = chr_at(&e, 0)?;
    e[0] = (first & 248) as u8;
    let last = chr_at(&e, 31)?;
    e[31] = (((last & 127) | 64) & 0xff) as u8;
    Ok(e)
}

/// `crypto_scalarmult_curve25519_ref10($n, $p)`
pub fn crypto_scalarmult_curve25519_ref10(n: &[u8], p: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let e = clamp_scalar(n)?;
    let x1 = fe_frombytes(p)?;
    let mut x2 = fe_1();
    let mut z2 = fe_0();
    let mut x3 = fe_copy(&x1);
    let mut z3 = fe_1();
    let mut swap = 0i64;
    for pos in (0..=254usize).rev() {
        let mut b = chr_at(&e, pos / 8)? >> (pos & 7);
        b &= 1;
        swap ^= b;
        fe_cswap(&mut x2, &mut x3, swap);
        fe_cswap(&mut z2, &mut z3, swap);
        swap = b;
        let mut tmp0 = fe_sub(&x3, &z3);
        let mut tmp1 = fe_sub(&x2, &z2);
        x2 = fe_add(&x2, &z2);
        z2 = fe_add(&x3, &z3);
        z3 = fe_mul(&tmp0, &x2);
        z2 = fe_mul(&z2, &tmp1);
        tmp0 = fe_sq(&tmp1);
        tmp1 = fe_sq(&x2);
        x3 = fe_add(&z3, &z2);
        z2 = fe_sub(&z3, &z2);
        x2 = fe_mul(&tmp1, &tmp0);
        tmp1 = fe_sub(&tmp1, &tmp0);
        z2 = fe_sq(&z2);
        z3 = fe_mul121666(&tmp1);
        x3 = fe_sq(&x3);
        tmp0 = fe_add(&tmp0, &z3);
        z3 = fe_mul(&x1, &z2);
        z2 = fe_mul(&tmp1, &tmp0);
    }
    fe_cswap(&mut x2, &mut x3, swap);
    fe_cswap(&mut z2, &mut z3, swap);
    z2 = fe_invert(&z2);
    x2 = fe_mul(&x2, &z2);
    Ok(fe_tobytes(&x2).to_vec())
}

/// `edwards_to_montgomery($edwardsY, $edwardsZ)`
pub fn edwards_to_montgomery(edwards_y: &Fe, edwards_z: &Fe) -> Fe {
    let temp_x = fe_add(edwards_z, edwards_y);
    let mut temp_z = fe_sub(edwards_z, edwards_y);
    temp_z = fe_invert(&temp_z);
    fe_mul(&temp_x, &temp_z)
}

/// `crypto_scalarmult_curve25519_ref10_base($n)`
pub fn crypto_scalarmult_curve25519_ref10_base(n: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let e = clamp_scalar(n)?;
    let a = ge_scalarmult_base(&e)?;
    let pk = edwards_to_montgomery(&a.y, &a.z);
    Ok(fe_tobytes(&pk).to_vec())
}
