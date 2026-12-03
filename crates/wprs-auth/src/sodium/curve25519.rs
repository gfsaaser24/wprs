//! Port of `ParagonIE_Sodium_Core_Curve25519` field arithmetic, the `Fe` field element
//! and the `Ge\{P1p1,P2,P3,Cached,Precomp}` point classes
//! (`wp-includes/sodium_compat/src/Core/Curve25519.php` and `src/Core/Curve25519/*`).
//!
//! `fe_mul`, `fe_sq` and `fe_sq2` below are mechanical translations of the PHP
//! straight-line integer code, run over `Wrapping<i64>` and calling the same bit-serial
//! `Util::mul` (which only looks at `size + 1` low bits of its second operand).

use super::{SodiumError, util};
use std::cell::Cell;
use std::cmp::Ordering;
use std::num::Wrapping;
use wprs_php::{Key, Value};

thread_local! {
    static CORE32_FAST_MULT: Cell<bool> = const { Cell::new(false) };
}

/// Run `f` using `ParagonIE_Sodium_Core32_Int64::mulInt64Fast` semantics (matching
/// `ParagonIE_Sodium_Core32_Ed25519::verify_detached`, which sets `$fastMult = true`).
pub fn with_core32_fast_mult<T>(f: impl FnOnce() -> T) -> T {
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) {
            CORE32_FAST_MULT.with(|c| c.set(self.0));
        }
    }
    let prev = CORE32_FAST_MULT.with(|c| c.replace(true));
    let _g = Guard(prev);
    f()
}

type W = Wrapping<i64>;

#[allow(non_snake_case)]
fn W(v: i64) -> W {
    Wrapping(v)
}

fn mul(a: W, b: W, size: i64) -> W {
    if CORE32_FAST_MULT.with(Cell::get) {
        let ia = super::core32::Int64::from_ints(a.0 & 0xffff_ffff, (a.0 >> 32) & 0xffff_ffff);
        let ib = super::core32::Int64::from_ints(b.0 & 0xffff_ffff, (b.0 >> 32) & 0xffff_ffff);
        if let Ok(p) = ia.mul_int64_fast(&ib) {
            let v = ((p.limbs[0] & 0xffff) << 48)
                | ((p.limbs[1] & 0xffff) << 32)
                | ((p.limbs[2] & 0xffff) << 16)
                | (p.limbs[3] & 0xffff);
            return Wrapping(v);
        }
    }
    Wrapping(util::mul_ints(a.0, b.0, size))
}

/// Port of `ParagonIE_Sodium_Core_Curve25519_Fe` (ten integer limbs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fe {
    pub e: [i64; 10],
}

/// PHP 8 `$value <=> $int` for the scalar types a caller can pass as an offset.
fn cmp_value_int(value: &Value, n: i64) -> Ordering {
    match value {
        Value::Int(i) => i.cmp(&n),
        Value::Float(f) => f.partial_cmp(&(n as f64)).unwrap_or(Ordering::Greater),
        Value::Null => false.cmp(&(n != 0)),
        Value::Bool(b) => b.cmp(&(n != 0)),
        Value::String(s) => match Value::String(s.clone()).numeric_value() {
            Some(Value::Int(i)) => i.cmp(&n),
            Some(other) => other
                .to_float()
                .partial_cmp(&(n as f64))
                .unwrap_or(Ordering::Greater),
            None => s.as_slice().cmp(n.to_string().as_bytes()),
        },
        Value::Array(_) => Ordering::Greater,
        Value::Object { .. } => 1i64.cmp(&n),
    }
}

impl Fe {
    /// `new ParagonIE_Sodium_Core_Curve25519_Fe(...$limbs)`; absent limbs default to 0.
    pub fn new(limbs: &[i64]) -> Self {
        let mut e = [0i64; 10];
        for (slot, v) in e.iter_mut().zip(limbs) {
            *slot = *v;
        }
        Self { e }
    }

    /// `fromArray($array)`: `isset($array[$i]) ? (int) $array[$i] : 0`.
    pub fn from_array(array: &Value) -> Self {
        let mut e = [0i64; 10];
        if let Value::Array(arr) = array {
            for (i, slot) in e.iter_mut().enumerate() {
                if let Some(v) = arr.get(&Key::Int(i as i64))
                    && !matches!(v, Value::Null)
                {
                    *slot = v.to_int();
                }
            }
        }
        Self { e }
    }

    /// The `switch ($offset) { case 0: ... }` lookup (loose `==` comparisons, in order).
    fn index(offset: &Value) -> Result<usize, SodiumError> {
        (0..10usize)
            .find(|&i| offset.loose_eq(&Value::Int(i as i64)))
            .ok_or_else(|| SodiumError::out_of_bounds("Index out of bounds"))
    }

    /// `offsetSet($offset, $value)`
    pub fn offset_set(&mut self, offset: &Value, value: &Value) -> Result<(), SodiumError> {
        let Value::Int(v) = value else {
            return Err(SodiumError::invalid_argument("Expected an integer"));
        };
        self.e[Self::index(offset)?] = *v;
        Ok(())
    }

    /// `offsetExists($offset)`: `$offset >= 0 && $offset < 10`
    pub fn offset_exists(&self, offset: &Value) -> bool {
        cmp_value_int(offset, 0) != Ordering::Less && cmp_value_int(offset, 10) == Ordering::Less
    }

    /// `offsetUnset($offset)`
    pub fn offset_unset(&mut self, offset: &Value) -> Result<(), SodiumError> {
        self.e[Self::index(offset)?] = 0;
        Ok(())
    }

    /// `offsetGet($offset)`
    pub fn offset_get(&self, offset: &Value) -> Result<i64, SodiumError> {
        Ok(self.e[Self::index(offset)?])
    }

    /// `__debugInfo()`
    pub fn debug_info(&self) -> Vec<String> {
        vec![
            self.e
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        ]
    }
}

/// An argument to a `Ge\*` constructor: `null`, an `Fe`, or anything else (a `TypeError`).
#[derive(Debug, Clone)]
pub enum GeArg {
    Null,
    Fe(Fe),
    Other,
}

fn ge_fields<const N: usize>(args: &[GeArg; N]) -> Result<[Fe; N], SodiumError> {
    let mut out = [Fe::default(); N];
    for (i, (slot, arg)) in out.iter_mut().zip(args).enumerate() {
        match arg {
            GeArg::Null => {}
            GeArg::Fe(fe) => *slot = *fe,
            GeArg::Other => {
                return Err(SodiumError::type_error(format!(
                    "Argument {} must be an instance of ParagonIE_Sodium_Core_Curve25519_Fe",
                    i + 1
                )));
            }
        }
    }
    Ok(out)
}

macro_rules! ge_class {
    ($(#[$meta:meta])* $name:ident, $n:expr, [$($field:ident),+]) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Default)]
        pub struct $name {
            $(pub $field: Fe,)+
        }

        impl $name {
            /// The PHP constructor: each argument is `null` (a zero `Fe`) or an `Fe`.
            pub fn new(args: &[GeArg; $n]) -> Result<Self, SodiumError> {
                let [$($field),+] = ge_fields(args)?;
                Ok(Self { $($field),+ })
            }

            /// All limbs, in constructor order.
            pub fn fields(&self) -> Vec<Fe> {
                vec![$(self.$field),+]
            }
        }
    };
}

ge_class!(
    /// `ParagonIE_Sodium_Core_Curve25519_Ge_P1p1` (completed point, `X Y Z T`).
    GeP1p1,
    4,
    [x, y, z, t]
);
ge_class!(
    /// `ParagonIE_Sodium_Core_Curve25519_Ge_P2` (projective point, `X Y Z`).
    GeP2,
    3,
    [x, y, z]
);
ge_class!(
    /// `ParagonIE_Sodium_Core_Curve25519_Ge_P3` (extended point, `X Y Z T`).
    GeP3,
    4,
    [x, y, z, t]
);
ge_class!(
    /// `ParagonIE_Sodium_Core_Curve25519_Ge_Cached` (`YplusX YminusX Z T2d`).
    GeCached,
    4,
    [y_plus_x, y_minus_x, z, t2d]
);
ge_class!(
    /// `ParagonIE_Sodium_Core_Curve25519_Ge_Precomp` (`yplusx yminusx xy2d`).
    GePrecomp,
    3,
    [yplusx, yminusx, xy2d]
);

/// `fe_0()`
pub fn fe_0() -> Fe {
    Fe::default()
}

/// `fe_1()`
pub fn fe_1() -> Fe {
    let mut fe = Fe::default();
    fe.e[0] = 1;
    fe
}

/// `fe_add($f, $g)`: `(int) ($f->eN + $g->eN)` per limb (no reduction).
pub fn fe_add(f: &Fe, g: &Fe) -> Fe {
    let mut e = [0i64; 10];
    for (i, slot) in e.iter_mut().enumerate() {
        *slot = f.e[i].wrapping_add(g.e[i]);
    }
    Fe { e }
}

/// `fe_cmov($f, $g, $b)`: constant-time select (`$b *= -1` gives the mask).
pub fn fe_cmov(f: &Fe, g: &Fe, b: i64) -> Fe {
    let b = b.wrapping_mul(-1);
    let mut e = [0i64; 10];
    for (i, slot) in e.iter_mut().enumerate() {
        let x = (f.e[i] ^ g.e[i]) & b;
        *slot = f.e[i] ^ x;
    }
    Fe { e }
}

/// `fe_copy($f)`
pub fn fe_copy(f: &Fe) -> Fe {
    *f
}

/// `fe_normalize($f)`: clamp every limb to a signed 27-bit magnitude without branching.
pub fn fe_normalize(f: &Fe) -> Fe {
    let mut e = f.e;
    for v in e.iter_mut() {
        let mask = -((*v >> 63) & 1);
        let a = *v & 0x7ff_ffff;
        let b = -(v.wrapping_neg() & 0x7ff_ffff);
        *v = a ^ ((a ^ b) & mask);
    }
    Fe { e }
}

/// `fe_sub($f, $g)`
pub fn fe_sub(f: &Fe, g: &Fe) -> Fe {
    let mut e = [0i64; 10];
    for (i, slot) in e.iter_mut().enumerate() {
        *slot = f.e[i].wrapping_sub(g.e[i]);
    }
    fe_normalize(&Fe { e })
}

/// `fe_neg($f)`
pub fn fe_neg(f: &Fe) -> Fe {
    let mut e = [0i64; 10];
    for (i, slot) in e.iter_mut().enumerate() {
        *slot = f.e[i].wrapping_neg();
    }
    fe_normalize(&Fe { e })
}

/// `fe_frombytes($s)`
pub fn fe_frombytes(s: &[u8]) -> Result<Fe, SodiumError> {
    if s.len() != 32 {
        return Err(SodiumError::range("Expected a 32-byte string."));
    }
    let l3 = |at: usize| util::load_3_bytes(&util::substr_bytes(s, at as i64, Some(3)));
    let mut h0 = W(util::load_4_bytes(s)?);
    let mut h1 = W(l3(4)?) << 6;
    let mut h2 = W(l3(7)?) << 5;
    let mut h3 = W(l3(10)?) << 3;
    let mut h4 = W(l3(13)?) << 2;
    let mut h5 = W(util::load_4_bytes(&util::substr_bytes(s, 16, Some(4)))?);
    let mut h6 = W(l3(20)?) << 7;
    let mut h7 = W(l3(23)?) << 5;
    let mut h8 = W(l3(26)?) << 4;
    let mut h9 = W(l3(29)? & 8_388_607) << 2;
    let carry9 = (h9 + (W(1) << 24)) >> 25;
    h0 += mul(carry9, W(19), 5);
    h9 -= carry9 << 25;
    let carry1 = (h1 + (W(1) << 24)) >> 25;
    h2 += carry1;
    h1 -= carry1 << 25;
    let carry3 = (h3 + (W(1) << 24)) >> 25;
    h4 += carry3;
    h3 -= carry3 << 25;
    let carry5 = (h5 + (W(1) << 24)) >> 25;
    h6 += carry5;
    h5 -= carry5 << 25;
    let carry7 = (h7 + (W(1) << 24)) >> 25;
    h8 += carry7;
    h7 -= carry7 << 25;
    let carry0 = (h0 + (W(1) << 25)) >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    let carry2 = (h2 + (W(1) << 25)) >> 26;
    h3 += carry2;
    h2 -= carry2 << 26;
    let carry4 = (h4 + (W(1) << 25)) >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry6 = (h6 + (W(1) << 25)) >> 26;
    h7 += carry6;
    h6 -= carry6 << 26;
    let carry8 = (h8 + (W(1) << 25)) >> 26;
    h9 += carry8;
    h8 -= carry8 << 26;
    Ok(Fe {
        e: [h0.0, h1.0, h2.0, h3.0, h4.0, h5.0, h6.0, h7.0, h8.0, h9.0],
    })
}

/// `fe_tobytes($h)`
pub fn fe_tobytes(h: &Fe) -> [u8; 32] {
    let [
        mut h0,
        mut h1,
        mut h2,
        mut h3,
        mut h4,
        mut h5,
        mut h6,
        mut h7,
        mut h8,
        mut h9,
    ] = h.e.map(W);
    let mut q = (mul(h9, W(19), 5) + (W(1) << 24)) >> 25;
    q = (h0 + q) >> 26;
    q = (h1 + q) >> 25;
    q = (h2 + q) >> 26;
    q = (h3 + q) >> 25;
    q = (h4 + q) >> 26;
    q = (h5 + q) >> 25;
    q = (h6 + q) >> 26;
    q = (h7 + q) >> 25;
    q = (h8 + q) >> 26;
    q = (h9 + q) >> 25;
    h0 += mul(q, W(19), 5);
    let carry0 = h0 >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    let carry1 = h1 >> 25;
    h2 += carry1;
    h1 -= carry1 << 25;
    let carry2 = h2 >> 26;
    h3 += carry2;
    h2 -= carry2 << 26;
    let carry3 = h3 >> 25;
    h4 += carry3;
    h3 -= carry3 << 25;
    let carry4 = h4 >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry5 = h5 >> 25;
    h6 += carry5;
    h5 -= carry5 << 25;
    let carry6 = h6 >> 26;
    h7 += carry6;
    h6 -= carry6 << 26;
    let carry7 = h7 >> 25;
    h8 += carry7;
    h7 -= carry7 << 25;
    let carry8 = h8 >> 26;
    h9 += carry8;
    h8 -= carry8 << 26;
    let carry9 = h9 >> 25;
    h9 -= carry9 << 25;
    [
        ((h0 >> 0) & W(0xff)).0 as u8,
        ((h0 >> 8) & W(0xff)).0 as u8,
        ((h0 >> 16) & W(0xff)).0 as u8,
        (((h0 >> 24) | (h1 << 2)) & W(0xff)).0 as u8,
        ((h1 >> 6) & W(0xff)).0 as u8,
        ((h1 >> 14) & W(0xff)).0 as u8,
        (((h1 >> 22) | (h2 << 3)) & W(0xff)).0 as u8,
        ((h2 >> 5) & W(0xff)).0 as u8,
        ((h2 >> 13) & W(0xff)).0 as u8,
        (((h2 >> 21) | (h3 << 5)) & W(0xff)).0 as u8,
        ((h3 >> 3) & W(0xff)).0 as u8,
        ((h3 >> 11) & W(0xff)).0 as u8,
        (((h3 >> 19) | (h4 << 6)) & W(0xff)).0 as u8,
        ((h4 >> 2) & W(0xff)).0 as u8,
        ((h4 >> 10) & W(0xff)).0 as u8,
        ((h4 >> 18) & W(0xff)).0 as u8,
        ((h5 >> 0) & W(0xff)).0 as u8,
        ((h5 >> 8) & W(0xff)).0 as u8,
        ((h5 >> 16) & W(0xff)).0 as u8,
        (((h5 >> 24) | (h6 << 1)) & W(0xff)).0 as u8,
        ((h6 >> 7) & W(0xff)).0 as u8,
        ((h6 >> 15) & W(0xff)).0 as u8,
        (((h6 >> 23) | (h7 << 3)) & W(0xff)).0 as u8,
        ((h7 >> 5) & W(0xff)).0 as u8,
        ((h7 >> 13) & W(0xff)).0 as u8,
        (((h7 >> 21) | (h8 << 4)) & W(0xff)).0 as u8,
        ((h8 >> 4) & W(0xff)).0 as u8,
        ((h8 >> 12) & W(0xff)).0 as u8,
        (((h8 >> 20) | (h9 << 6)) & W(0xff)).0 as u8,
        ((h9 >> 2) & W(0xff)).0 as u8,
        ((h9 >> 10) & W(0xff)).0 as u8,
        ((h9 >> 18) & W(0xff)).0 as u8,
    ]
}

/// `fe_isnegative($f)`
pub fn fe_isnegative(f: &Fe) -> i64 {
    i64::from(fe_tobytes(f)[0] & 1)
}

/// `fe_isnonzero($f)`: true when the encoding differs from 32 zero bytes.
pub fn fe_isnonzero(f: &Fe) -> bool {
    !util::hash_equals_bytes(&fe_tobytes(f), &[0u8; 32])
}

/// Square `t` once and then `n - 1` more times (the `for ($i = 1; $i < n; ++$i)` loops).
fn sq_times(t: &Fe, n: usize) -> Fe {
    let mut t = fe_sq(t);
    for _ in 1..n {
        t = fe_sq(&t);
    }
    t
}

/// `fe_invert($Z)`
pub fn fe_invert(z: &Fe) -> Fe {
    let z = *z;
    let mut t0 = fe_sq(&z);
    let mut t1 = fe_sq(&t0);
    t1 = fe_sq(&t1);
    t1 = fe_mul(&z, &t1);
    t0 = fe_mul(&t0, &t1);
    let mut t2 = fe_sq(&t0);
    t1 = fe_mul(&t1, &t2);
    t2 = sq_times(&t1, 5);
    t1 = fe_mul(&t2, &t1);
    t2 = sq_times(&t1, 10);
    t2 = fe_mul(&t2, &t1);
    let mut t3 = sq_times(&t2, 20);
    t2 = fe_mul(&t3, &t2);
    t2 = sq_times(&t2, 10);
    t1 = fe_mul(&t2, &t1);
    t2 = sq_times(&t1, 50);
    t2 = fe_mul(&t2, &t1);
    t3 = sq_times(&t2, 100);
    t2 = fe_mul(&t3, &t2);
    t2 = sq_times(&t2, 50);
    t1 = fe_mul(&t2, &t1);
    t1 = sq_times(&t1, 5);
    fe_mul(&t1, &t0)
}

/// `fe_pow22523($z)`
pub fn fe_pow22523(z: &Fe) -> Fe {
    let z = fe_normalize(z);
    let mut t0 = fe_sq(&z);
    let mut t1 = fe_sq(&t0);
    t1 = fe_sq(&t1);
    t1 = fe_mul(&z, &t1);
    t0 = fe_mul(&t0, &t1);
    t0 = fe_sq(&t0);
    t0 = fe_mul(&t1, &t0);
    t1 = sq_times(&t0, 5);
    t0 = fe_mul(&t1, &t0);
    t1 = sq_times(&t0, 10);
    t1 = fe_mul(&t1, &t0);
    let mut t2 = sq_times(&t1, 20);
    t1 = fe_mul(&t2, &t1);
    t1 = sq_times(&t1, 10);
    t0 = fe_mul(&t1, &t0);
    t1 = sq_times(&t0, 50);
    t1 = fe_mul(&t1, &t0);
    t2 = sq_times(&t1, 100);
    t1 = fe_mul(&t2, &t1);
    t1 = sq_times(&t1, 50);
    t0 = fe_mul(&t1, &t0);
    t0 = fe_sq(&t0);
    t0 = fe_sq(&t0);
    fe_mul(&t0, &z)
}

/// `fe_mul($f, $g)`
pub fn fe_mul(f: &Fe, g: &Fe) -> Fe {
    fe_mul_gen(f, g)
}

/// `fe_sq($f)`
pub fn fe_sq(f: &Fe) -> Fe {
    fe_sq_gen(f)
}

/// `fe_sq2($f)`: `2 * f * f`
pub fn fe_sq2(f: &Fe) -> Fe {
    fe_sq2_gen(f)
}

// ---- mechanically translated from the PHP source ----

fn fe_mul_gen(f: &Fe, g: &Fe) -> Fe {
    let f = fe_normalize(f);
    let g = fe_normalize(g);
    let f0 = W(f.e[0]);
    let f1 = W(f.e[1]);
    let f2 = W(f.e[2]);
    let f3 = W(f.e[3]);
    let f4 = W(f.e[4]);
    let f5 = W(f.e[5]);
    let f6 = W(f.e[6]);
    let f7 = W(f.e[7]);
    let f8 = W(f.e[8]);
    let f9 = W(f.e[9]);
    let g0 = W(g.e[0]);
    let g1 = W(g.e[1]);
    let g2 = W(g.e[2]);
    let g3 = W(g.e[3]);
    let g4 = W(g.e[4]);
    let g5 = W(g.e[5]);
    let g6 = W(g.e[6]);
    let g7 = W(g.e[7]);
    let g8 = W(g.e[8]);
    let g9 = W(g.e[9]);
    let g1_19 = mul(g1, W(19), 5);
    let g2_19 = mul(g2, W(19), 5);
    let g3_19 = mul(g3, W(19), 5);
    let g4_19 = mul(g4, W(19), 5);
    let g5_19 = mul(g5, W(19), 5);
    let g6_19 = mul(g6, W(19), 5);
    let g7_19 = mul(g7, W(19), 5);
    let g8_19 = mul(g8, W(19), 5);
    let g9_19 = mul(g9, W(19), 5);
    let f1_2 = f1 << 1;
    let f3_2 = f3 << 1;
    let f5_2 = f5 << 1;
    let f7_2 = f7 << 1;
    let f9_2 = f9 << 1;
    let f0g0 = mul(f0, g0, 26);
    let f0g1 = mul(f0, g1, 25);
    let f0g2 = mul(f0, g2, 26);
    let f0g3 = mul(f0, g3, 25);
    let f0g4 = mul(f0, g4, 26);
    let f0g5 = mul(f0, g5, 25);
    let f0g6 = mul(f0, g6, 26);
    let f0g7 = mul(f0, g7, 25);
    let f0g8 = mul(f0, g8, 26);
    let f0g9 = mul(f0, g9, 26);
    let f1g0 = mul(f1, g0, 26);
    let f1g1_2 = mul(f1_2, g1, 25);
    let f1g2 = mul(f1, g2, 26);
    let f1g3_2 = mul(f1_2, g3, 25);
    let f1g4 = mul(f1, g4, 26);
    let f1g5_2 = mul(f1_2, g5, 25);
    let f1g6 = mul(f1, g6, 26);
    let f1g7_2 = mul(f1_2, g7, 25);
    let f1g8 = mul(f1, g8, 26);
    let f1g9_38 = mul(g9_19, f1_2, 26);
    let f2g0 = mul(f2, g0, 26);
    let f2g1 = mul(f2, g1, 25);
    let f2g2 = mul(f2, g2, 26);
    let f2g3 = mul(f2, g3, 25);
    let f2g4 = mul(f2, g4, 26);
    let f2g5 = mul(f2, g5, 25);
    let f2g6 = mul(f2, g6, 26);
    let f2g7 = mul(f2, g7, 25);
    let f2g8_19 = mul(g8_19, f2, 26);
    let f2g9_19 = mul(g9_19, f2, 26);
    let f3g0 = mul(f3, g0, 26);
    let f3g1_2 = mul(f3_2, g1, 25);
    let f3g2 = mul(f3, g2, 26);
    let f3g3_2 = mul(f3_2, g3, 25);
    let f3g4 = mul(f3, g4, 26);
    let f3g5_2 = mul(f3_2, g5, 25);
    let f3g6 = mul(f3, g6, 26);
    let f3g7_38 = mul(g7_19, f3_2, 26);
    let f3g8_19 = mul(g8_19, f3, 25);
    let f3g9_38 = mul(g9_19, f3_2, 26);
    let f4g0 = mul(f4, g0, 26);
    let f4g1 = mul(f4, g1, 25);
    let f4g2 = mul(f4, g2, 26);
    let f4g3 = mul(f4, g3, 25);
    let f4g4 = mul(f4, g4, 26);
    let f4g5 = mul(f4, g5, 25);
    let f4g6_19 = mul(g6_19, f4, 26);
    let f4g7_19 = mul(g7_19, f4, 26);
    let f4g8_19 = mul(g8_19, f4, 26);
    let f4g9_19 = mul(g9_19, f4, 26);
    let f5g0 = mul(f5, g0, 26);
    let f5g1_2 = mul(f5_2, g1, 25);
    let f5g2 = mul(f5, g2, 26);
    let f5g3_2 = mul(f5_2, g3, 25);
    let f5g4 = mul(f5, g4, 26);
    let f5g5_38 = mul(g5_19, f5_2, 26);
    let f5g6_19 = mul(g6_19, f5, 25);
    let f5g7_38 = mul(g7_19, f5_2, 26);
    let f5g8_19 = mul(g8_19, f5, 25);
    let f5g9_38 = mul(g9_19, f5_2, 26);
    let f6g0 = mul(f6, g0, 26);
    let f6g1 = mul(f6, g1, 25);
    let f6g2 = mul(f6, g2, 26);
    let f6g3 = mul(f6, g3, 25);
    let f6g4_19 = mul(g4_19, f6, 26);
    let f6g5_19 = mul(g5_19, f6, 26);
    let f6g6_19 = mul(g6_19, f6, 26);
    let f6g7_19 = mul(g7_19, f6, 26);
    let f6g8_19 = mul(g8_19, f6, 26);
    let f6g9_19 = mul(g9_19, f6, 26);
    let f7g0 = mul(f7, g0, 26);
    let f7g1_2 = mul(f7_2, g1, 25);
    let f7g2 = mul(f7, g2, 26);
    let f7g3_38 = mul(g3_19, f7_2, 26);
    let f7g4_19 = mul(g4_19, f7, 26);
    let f7g5_38 = mul(g5_19, f7_2, 26);
    let f7g6_19 = mul(g6_19, f7, 25);
    let f7g7_38 = mul(g7_19, f7_2, 26);
    let f7g8_19 = mul(g8_19, f7, 25);
    let f7g9_38 = mul(g9_19, f7_2, 26);
    let f8g0 = mul(f8, g0, 26);
    let f8g1 = mul(f8, g1, 25);
    let f8g2_19 = mul(g2_19, f8, 26);
    let f8g3_19 = mul(g3_19, f8, 26);
    let f8g4_19 = mul(g4_19, f8, 26);
    let f8g5_19 = mul(g5_19, f8, 26);
    let f8g6_19 = mul(g6_19, f8, 26);
    let f8g7_19 = mul(g7_19, f8, 26);
    let f8g8_19 = mul(g8_19, f8, 26);
    let f8g9_19 = mul(g9_19, f8, 26);
    let f9g0 = mul(f9, g0, 26);
    let f9g1_38 = mul(g1_19, f9_2, 26);
    let f9g2_19 = mul(g2_19, f9, 25);
    let f9g3_38 = mul(g3_19, f9_2, 26);
    let f9g4_19 = mul(g4_19, f9, 25);
    let f9g5_38 = mul(g5_19, f9_2, 26);
    let f9g6_19 = mul(g6_19, f9, 25);
    let f9g7_38 = mul(g7_19, f9_2, 26);
    let f9g8_19 = mul(g8_19, f9, 25);
    let f9g9_38 = mul(g9_19, f9_2, 26);
    let mut h0 = f0g0
        + f1g9_38
        + f2g8_19
        + f3g7_38
        + f4g6_19
        + f5g5_38
        + f6g4_19
        + f7g3_38
        + f8g2_19
        + f9g1_38;
    let mut h1 =
        f0g1 + f1g0 + f2g9_19 + f3g8_19 + f4g7_19 + f5g6_19 + f6g5_19 + f7g4_19 + f8g3_19 + f9g2_19;
    let mut h2 =
        f0g2 + f1g1_2 + f2g0 + f3g9_38 + f4g8_19 + f5g7_38 + f6g6_19 + f7g5_38 + f8g4_19 + f9g3_38;
    let mut h3 =
        f0g3 + f1g2 + f2g1 + f3g0 + f4g9_19 + f5g8_19 + f6g7_19 + f7g6_19 + f8g5_19 + f9g4_19;
    let mut h4 =
        f0g4 + f1g3_2 + f2g2 + f3g1_2 + f4g0 + f5g9_38 + f6g8_19 + f7g7_38 + f8g6_19 + f9g5_38;
    let mut h5 = f0g5 + f1g4 + f2g3 + f3g2 + f4g1 + f5g0 + f6g9_19 + f7g8_19 + f8g7_19 + f9g6_19;
    let mut h6 = f0g6 + f1g5_2 + f2g4 + f3g3_2 + f4g2 + f5g1_2 + f6g0 + f7g9_38 + f8g8_19 + f9g7_38;
    let mut h7 = f0g7 + f1g6 + f2g5 + f3g4 + f4g3 + f5g2 + f6g1 + f7g0 + f8g9_19 + f9g8_19;
    let mut h8 = f0g8 + f1g7_2 + f2g6 + f3g5_2 + f4g4 + f5g3_2 + f6g2 + f7g1_2 + f8g0 + f9g9_38;
    let mut h9 = f0g9 + f1g8 + f2g7 + f3g6 + f4g5 + f5g4 + f6g3 + f7g2 + f8g1 + f9g0;
    let mut carry0 = (h0 + (W(1) << 25)) >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    let mut carry4 = (h4 + (W(1) << 25)) >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry1 = (h1 + (W(1) << 24)) >> 25;
    h2 += carry1;
    h1 -= carry1 << 25;
    let carry5 = (h5 + (W(1) << 24)) >> 25;
    h6 += carry5;
    h5 -= carry5 << 25;
    let carry2 = (h2 + (W(1) << 25)) >> 26;
    h3 += carry2;
    h2 -= carry2 << 26;
    let carry6 = (h6 + (W(1) << 25)) >> 26;
    h7 += carry6;
    h6 -= carry6 << 26;
    let carry3 = (h3 + (W(1) << 24)) >> 25;
    h4 += carry3;
    h3 -= carry3 << 25;
    let carry7 = (h7 + (W(1) << 24)) >> 25;
    h8 += carry7;
    h7 -= carry7 << 25;
    carry4 = (h4 + (W(1) << 25)) >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry8 = (h8 + (W(1) << 25)) >> 26;
    h9 += carry8;
    h8 -= carry8 << 26;
    let carry9 = (h9 + (W(1) << 24)) >> 25;
    h0 += mul(carry9, W(19), 5);
    h9 -= carry9 << 25;
    carry0 = (h0 + (W(1) << 25)) >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    fe_normalize(&Fe {
        e: [h0.0, h1.0, h2.0, h3.0, h4.0, h5.0, h6.0, h7.0, h8.0, h9.0],
    })
}

fn fe_sq_gen(f: &Fe) -> Fe {
    let f = fe_normalize(f);
    let f0 = W(f.e[0]);
    let f1 = W(f.e[1]);
    let f2 = W(f.e[2]);
    let f3 = W(f.e[3]);
    let f4 = W(f.e[4]);
    let f5 = W(f.e[5]);
    let f6 = W(f.e[6]);
    let f7 = W(f.e[7]);
    let f8 = W(f.e[8]);
    let f9 = W(f.e[9]);
    let f0_2 = f0 << 1;
    let f1_2 = f1 << 1;
    let f2_2 = f2 << 1;
    let f3_2 = f3 << 1;
    let f4_2 = f4 << 1;
    let f5_2 = f5 << 1;
    let f6_2 = f6 << 1;
    let f7_2 = f7 << 1;
    let f5_38 = mul(f5, W(38), 6);
    let f6_19 = mul(f6, W(19), 5);
    let f7_38 = mul(f7, W(38), 6);
    let f8_19 = mul(f8, W(19), 5);
    let f9_38 = mul(f9, W(38), 6);
    let f0f0 = mul(f0, f0, 26);
    let f0f1_2 = mul(f0_2, f1, 26);
    let f0f2_2 = mul(f0_2, f2, 26);
    let f0f3_2 = mul(f0_2, f3, 26);
    let f0f4_2 = mul(f0_2, f4, 26);
    let f0f5_2 = mul(f0_2, f5, 26);
    let f0f6_2 = mul(f0_2, f6, 26);
    let f0f7_2 = mul(f0_2, f7, 26);
    let f0f8_2 = mul(f0_2, f8, 26);
    let f0f9_2 = mul(f0_2, f9, 26);
    let f1f1_2 = mul(f1_2, f1, 26);
    let f1f2_2 = mul(f1_2, f2, 26);
    let f1f3_4 = mul(f1_2, f3_2, 26);
    let f1f4_2 = mul(f1_2, f4, 26);
    let f1f5_4 = mul(f1_2, f5_2, 26);
    let f1f6_2 = mul(f1_2, f6, 26);
    let f1f7_4 = mul(f1_2, f7_2, 26);
    let f1f8_2 = mul(f1_2, f8, 26);
    let f1f9_76 = mul(f9_38, f1_2, 27);
    let f2f2 = mul(f2, f2, 27);
    let f2f3_2 = mul(f2_2, f3, 27);
    let f2f4_2 = mul(f2_2, f4, 27);
    let f2f5_2 = mul(f2_2, f5, 27);
    let f2f6_2 = mul(f2_2, f6, 27);
    let f2f7_2 = mul(f2_2, f7, 27);
    let f2f8_38 = mul(f8_19, f2_2, 27);
    let f2f9_38 = mul(f9_38, f2, 26);
    let f3f3_2 = mul(f3_2, f3, 26);
    let f3f4_2 = mul(f3_2, f4, 26);
    let f3f5_4 = mul(f3_2, f5_2, 26);
    let f3f6_2 = mul(f3_2, f6, 26);
    let f3f7_76 = mul(f7_38, f3_2, 26);
    let f3f8_38 = mul(f8_19, f3_2, 26);
    let f3f9_76 = mul(f9_38, f3_2, 26);
    let f4f4 = mul(f4, f4, 26);
    let f4f5_2 = mul(f4_2, f5, 26);
    let f4f6_38 = mul(f6_19, f4_2, 27);
    let f4f7_38 = mul(f7_38, f4, 26);
    let f4f8_38 = mul(f8_19, f4_2, 27);
    let f4f9_38 = mul(f9_38, f4, 26);
    let f5f5_38 = mul(f5_38, f5, 26);
    let f5f6_38 = mul(f6_19, f5_2, 26);
    let f5f7_76 = mul(f7_38, f5_2, 26);
    let f5f8_38 = mul(f8_19, f5_2, 26);
    let f5f9_76 = mul(f9_38, f5_2, 26);
    let f6f6_19 = mul(f6_19, f6, 26);
    let f6f7_38 = mul(f7_38, f6, 26);
    let f6f8_38 = mul(f8_19, f6_2, 27);
    let f6f9_38 = mul(f9_38, f6, 26);
    let f7f7_38 = mul(f7_38, f7, 26);
    let f7f8_38 = mul(f8_19, f7_2, 26);
    let f7f9_76 = mul(f9_38, f7_2, 26);
    let f8f8_19 = mul(f8_19, f8, 26);
    let f8f9_38 = mul(f9_38, f8, 26);
    let f9f9_38 = mul(f9_38, f9, 26);
    let mut h0 = f0f0 + f1f9_76 + f2f8_38 + f3f7_76 + f4f6_38 + f5f5_38;
    let mut h1 = f0f1_2 + f2f9_38 + f3f8_38 + f4f7_38 + f5f6_38;
    let mut h2 = f0f2_2 + f1f1_2 + f3f9_76 + f4f8_38 + f5f7_76 + f6f6_19;
    let mut h3 = f0f3_2 + f1f2_2 + f4f9_38 + f5f8_38 + f6f7_38;
    let mut h4 = f0f4_2 + f1f3_4 + f2f2 + f5f9_76 + f6f8_38 + f7f7_38;
    let mut h5 = f0f5_2 + f1f4_2 + f2f3_2 + f6f9_38 + f7f8_38;
    let mut h6 = f0f6_2 + f1f5_4 + f2f4_2 + f3f3_2 + f7f9_76 + f8f8_19;
    let mut h7 = f0f7_2 + f1f6_2 + f2f5_2 + f3f4_2 + f8f9_38;
    let mut h8 = f0f8_2 + f1f7_4 + f2f6_2 + f3f5_4 + f4f4 + f9f9_38;
    let mut h9 = f0f9_2 + f1f8_2 + f2f7_2 + f3f6_2 + f4f5_2;
    let mut carry0 = (h0 + (W(1) << 25)) >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    let mut carry4 = (h4 + (W(1) << 25)) >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry1 = (h1 + (W(1) << 24)) >> 25;
    h2 += carry1;
    h1 -= carry1 << 25;
    let carry5 = (h5 + (W(1) << 24)) >> 25;
    h6 += carry5;
    h5 -= carry5 << 25;
    let carry2 = (h2 + (W(1) << 25)) >> 26;
    h3 += carry2;
    h2 -= carry2 << 26;
    let carry6 = (h6 + (W(1) << 25)) >> 26;
    h7 += carry6;
    h6 -= carry6 << 26;
    let carry3 = (h3 + (W(1) << 24)) >> 25;
    h4 += carry3;
    h3 -= carry3 << 25;
    let carry7 = (h7 + (W(1) << 24)) >> 25;
    h8 += carry7;
    h7 -= carry7 << 25;
    carry4 = (h4 + (W(1) << 25)) >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry8 = (h8 + (W(1) << 25)) >> 26;
    h9 += carry8;
    h8 -= carry8 << 26;
    let carry9 = (h9 + (W(1) << 24)) >> 25;
    h0 += mul(carry9, W(19), 5);
    h9 -= carry9 << 25;
    carry0 = (h0 + (W(1) << 25)) >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    fe_normalize(&Fe {
        e: [h0.0, h1.0, h2.0, h3.0, h4.0, h5.0, h6.0, h7.0, h8.0, h9.0],
    })
}

fn fe_sq2_gen(f: &Fe) -> Fe {
    let f = fe_normalize(f);
    let f0 = W(f.e[0]);
    let f1 = W(f.e[1]);
    let f2 = W(f.e[2]);
    let f3 = W(f.e[3]);
    let f4 = W(f.e[4]);
    let f5 = W(f.e[5]);
    let f6 = W(f.e[6]);
    let f7 = W(f.e[7]);
    let f8 = W(f.e[8]);
    let f9 = W(f.e[9]);
    let f0_2 = f0 << 1;
    let f1_2 = f1 << 1;
    let f2_2 = f2 << 1;
    let f3_2 = f3 << 1;
    let f4_2 = f4 << 1;
    let f5_2 = f5 << 1;
    let f6_2 = f6 << 1;
    let f7_2 = f7 << 1;
    let f5_38 = mul(f5, W(38), 6);
    let f6_19 = mul(f6, W(19), 5);
    let f7_38 = mul(f7, W(38), 6);
    let f8_19 = mul(f8, W(19), 5);
    let f9_38 = mul(f9, W(38), 6);
    let f0f0 = mul(f0, f0, 24);
    let f0f1_2 = mul(f0_2, f1, 24);
    let f0f2_2 = mul(f0_2, f2, 24);
    let f0f3_2 = mul(f0_2, f3, 24);
    let f0f4_2 = mul(f0_2, f4, 24);
    let f0f5_2 = mul(f0_2, f5, 24);
    let f0f6_2 = mul(f0_2, f6, 24);
    let f0f7_2 = mul(f0_2, f7, 24);
    let f0f8_2 = mul(f0_2, f8, 24);
    let f0f9_2 = mul(f0_2, f9, 24);
    let f1f1_2 = mul(f1_2, f1, 24);
    let f1f2_2 = mul(f1_2, f2, 24);
    let f1f3_4 = mul(f1_2, f3_2, 24);
    let f1f4_2 = mul(f1_2, f4, 24);
    let f1f5_4 = mul(f1_2, f5_2, 24);
    let f1f6_2 = mul(f1_2, f6, 24);
    let f1f7_4 = mul(f1_2, f7_2, 24);
    let f1f8_2 = mul(f1_2, f8, 24);
    let f1f9_76 = mul(f9_38, f1_2, 24);
    let f2f2 = mul(f2, f2, 24);
    let f2f3_2 = mul(f2_2, f3, 24);
    let f2f4_2 = mul(f2_2, f4, 24);
    let f2f5_2 = mul(f2_2, f5, 24);
    let f2f6_2 = mul(f2_2, f6, 24);
    let f2f7_2 = mul(f2_2, f7, 24);
    let f2f8_38 = mul(f8_19, f2_2, 25);
    let f2f9_38 = mul(f9_38, f2, 24);
    let f3f3_2 = mul(f3_2, f3, 24);
    let f3f4_2 = mul(f3_2, f4, 24);
    let f3f5_4 = mul(f3_2, f5_2, 24);
    let f3f6_2 = mul(f3_2, f6, 24);
    let f3f7_76 = mul(f7_38, f3_2, 24);
    let f3f8_38 = mul(f8_19, f3_2, 24);
    let f3f9_76 = mul(f9_38, f3_2, 24);
    let f4f4 = mul(f4, f4, 24);
    let f4f5_2 = mul(f4_2, f5, 24);
    let f4f6_38 = mul(f6_19, f4_2, 25);
    let f4f7_38 = mul(f7_38, f4, 24);
    let f4f8_38 = mul(f8_19, f4_2, 25);
    let f4f9_38 = mul(f9_38, f4, 24);
    let f5f5_38 = mul(f5_38, f5, 24);
    let f5f6_38 = mul(f6_19, f5_2, 24);
    let f5f7_76 = mul(f7_38, f5_2, 24);
    let f5f8_38 = mul(f8_19, f5_2, 24);
    let f5f9_76 = mul(f9_38, f5_2, 24);
    let f6f6_19 = mul(f6_19, f6, 24);
    let f6f7_38 = mul(f7_38, f6, 24);
    let f6f8_38 = mul(f8_19, f6_2, 25);
    let f6f9_38 = mul(f9_38, f6, 24);
    let f7f7_38 = mul(f7_38, f7, 24);
    let f7f8_38 = mul(f8_19, f7_2, 24);
    let f7f9_76 = mul(f9_38, f7_2, 24);
    let f8f8_19 = mul(f8_19, f8, 24);
    let f8f9_38 = mul(f9_38, f8, 24);
    let f9f9_38 = mul(f9_38, f9, 24);
    let mut h0 = (f0f0 + f1f9_76 + f2f8_38 + f3f7_76 + f4f6_38 + f5f5_38) << 1;
    let mut h1 = (f0f1_2 + f2f9_38 + f3f8_38 + f4f7_38 + f5f6_38) << 1;
    let mut h2 = (f0f2_2 + f1f1_2 + f3f9_76 + f4f8_38 + f5f7_76 + f6f6_19) << 1;
    let mut h3 = (f0f3_2 + f1f2_2 + f4f9_38 + f5f8_38 + f6f7_38) << 1;
    let mut h4 = (f0f4_2 + f1f3_4 + f2f2 + f5f9_76 + f6f8_38 + f7f7_38) << 1;
    let mut h5 = (f0f5_2 + f1f4_2 + f2f3_2 + f6f9_38 + f7f8_38) << 1;
    let mut h6 = (f0f6_2 + f1f5_4 + f2f4_2 + f3f3_2 + f7f9_76 + f8f8_19) << 1;
    let mut h7 = (f0f7_2 + f1f6_2 + f2f5_2 + f3f4_2 + f8f9_38) << 1;
    let mut h8 = (f0f8_2 + f1f7_4 + f2f6_2 + f3f5_4 + f4f4 + f9f9_38) << 1;
    let mut h9 = (f0f9_2 + f1f8_2 + f2f7_2 + f3f6_2 + f4f5_2) << 1;
    let mut carry0 = (h0 + (W(1) << 25)) >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    let mut carry4 = (h4 + (W(1) << 25)) >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry1 = (h1 + (W(1) << 24)) >> 25;
    h2 += carry1;
    h1 -= carry1 << 25;
    let carry5 = (h5 + (W(1) << 24)) >> 25;
    h6 += carry5;
    h5 -= carry5 << 25;
    let carry2 = (h2 + (W(1) << 25)) >> 26;
    h3 += carry2;
    h2 -= carry2 << 26;
    let carry6 = (h6 + (W(1) << 25)) >> 26;
    h7 += carry6;
    h6 -= carry6 << 26;
    let carry3 = (h3 + (W(1) << 24)) >> 25;
    h4 += carry3;
    h3 -= carry3 << 25;
    let carry7 = (h7 + (W(1) << 24)) >> 25;
    h8 += carry7;
    h7 -= carry7 << 25;
    carry4 = (h4 + (W(1) << 25)) >> 26;
    h5 += carry4;
    h4 -= carry4 << 26;
    let carry8 = (h8 + (W(1) << 25)) >> 26;
    h9 += carry8;
    h8 -= carry8 << 26;
    let carry9 = (h9 + (W(1) << 24)) >> 25;
    h0 += mul(carry9, W(19), 5);
    h9 -= carry9 << 25;
    carry0 = (h0 + (W(1) << 25)) >> 26;
    h1 += carry0;
    h0 -= carry0 << 26;
    fe_normalize(&Fe {
        e: [h0.0, h1.0, h2.0, h3.0, h4.0, h5.0, h6.0, h7.0, h8.0, h9.0],
    })
}
