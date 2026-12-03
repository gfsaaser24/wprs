//! `ParagonIE_Sodium_Core32_Curve25519_Fe` and `Ge_{Cached,P1p1,P2,P3,Precomp}`.
use std::collections::BTreeMap;

use wprs_php::Value;

use super::{SodiumError, core32::Int32, php_debug_type, util};

type R<T> = Result<T, SodiumError>;

/// `ParagonIE_Sodium_Core32_Curve25519_Fe`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Core32Fe {
    pub container: BTreeMap<i64, Int32>,
}

impl Core32Fe {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fe_0() -> Self {
        let mut container = BTreeMap::new();
        for i in 0..10 {
            container.insert(i, Int32::new([0, 0], false));
        }
        Self { container }
    }

    /// `ParagonIE_Sodium_Core32_Curve25519_Fe::fromArray( $array, $save_indexes = null )`.
    pub fn from_array(items: &[(Value, Result<Int32, Value>)], save_indexes: bool) -> R<Self> {
        let mut obj = Self::new();
        if save_indexes {
            for (key, val) in items {
                let mut v = match val {
                    Ok(w) => w.clone(),
                    Err(other) => {
                        return Err(SodiumError {
                            class: "Error",
                            message: format!(
                                "Attempt to assign property \"overflow\" on {}",
                                php_debug_type(other)
                            ),
                        });
                    }
                };
                v.overflow = 0;
                obj.offset_set(key, Some(v))?;
            }
        } else {
            for (i, (_, val)) in items.iter().enumerate() {
                let mut v = match val {
                    Ok(w) => w.clone(),
                    Err(_) => {
                        return Err(SodiumError::type_error(
                            "Expected ParagonIE_Sodium_Core32_Int32",
                        ));
                    }
                };
                v.overflow = 0;
                obj.offset_set(&Value::Int(i as i64), Some(v))?;
            }
        }
        Ok(obj)
    }

    /// `ParagonIE_Sodium_Core32_Curve25519_Fe::fromIntArray( $array, $save_indexes = null )`.
    pub fn from_int_array(items: &[(Value, i64)], save_indexes: bool) -> R<Self> {
        let mut obj = Self::new();
        if save_indexes {
            for (key, n) in items {
                let mut v = Int32::from_int(*n);
                v.overflow = 0;
                obj.offset_set(key, Some(v))?;
            }
        } else {
            for (i, (_, n)) in items.iter().enumerate() {
                let mut v = Int32::from_int(*n);
                v.overflow = 0;
                obj.offset_set(&Value::Int(i as i64), Some(v))?;
            }
        }
        Ok(obj)
    }

    /// `ParagonIE_Sodium_Core32_Curve25519_Fe::offsetSet( $offset, $value )`.
    pub fn offset_set(&mut self, offset: &Value, value: Option<Int32>) -> R<()> {
        let Some(val) = value else {
            return Err(SodiumError::invalid_argument(
                "Expected an instance of ParagonIE_Sodium_Core32_Int32",
            ));
        };
        if matches!(offset, Value::Null) {
            let next_key = self
                .container
                .keys()
                .next_back()
                .map_or(0, |&k| if k < 0 { 0 } else { k + 1 });
            self.container.insert(next_key, val);
        } else {
            let coerced = util::declare_scalar_type(&[
                offset.clone(),
                Value::String(b"int".to_vec()),
                Value::Int(1),
            ])?;
            self.container.insert(coerced.to_int(), val);
        }
        Ok(())
    }

    fn php_array_key(offset: &Value) -> Option<i64> {
        match offset {
            Value::Int(i) => Some(*i),
            Value::Bool(b) => Some(i64::from(*b)),
            Value::Float(f) => Some(*f as i64),
            Value::Null => None,
            Value::String(bytes) => {
                let s = std::str::from_utf8(bytes).ok()?;
                if s == "0" {
                    return Some(0);
                }
                if s.starts_with('0') || s.starts_with("-0") || s.starts_with('+') {
                    return None;
                }
                s.parse::<i64>().ok()
            }
            _ => None,
        }
    }

    /// `ParagonIE_Sodium_Core32_Curve25519_Fe::offsetExists( $offset )`.
    pub fn offset_exists(&self, offset: &Value) -> R<bool> {
        if matches!(offset, Value::Array(_) | Value::Object { .. }) {
            return Err(SodiumError::type_error(format!(
                "Cannot access offset of type {} in isset or empty",
                php_debug_type(offset)
            )));
        }
        Ok(Self::php_array_key(offset).is_some_and(|k| self.container.contains_key(&k)))
    }

    /// `ParagonIE_Sodium_Core32_Curve25519_Fe::offsetUnset( $offset )`.
    pub fn offset_unset(&mut self, offset: &Value) -> R<()> {
        if matches!(offset, Value::Array(_) | Value::Object { .. }) {
            return Err(SodiumError::type_error(format!(
                "Cannot unset offset of type {} on array",
                php_debug_type(offset)
            )));
        }
        if let Some(k) = Self::php_array_key(offset) {
            self.container.remove(&k);
        }
        Ok(())
    }

    /// `ParagonIE_Sodium_Core32_Curve25519_Fe::offsetGet( $offset )`.
    pub fn offset_get(&mut self, offset: &Value) -> R<Option<Int32>> {
        if matches!(offset, Value::Array(_) | Value::Object { .. }) {
            return Err(SodiumError::type_error(format!(
                "Cannot access offset of type {} in isset or empty",
                php_debug_type(offset)
            )));
        }
        if let Some(k) = Self::php_array_key(offset) {
            if let Some(v) = self.container.get(&k) {
                return Ok(Some(v.clone()));
            }
            let z = Int32::new([0, 0], false);
            self.container.insert(offset.to_int(), z.clone());
            Ok(Some(z))
        } else {
            let k = offset.to_int();
            let z = Int32::new([0, 0], false);
            self.container.insert(k, z);
            Ok(None)
        }
    }

    /// `ParagonIE_Sodium_Core32_Curve25519_Fe::__debugInfo()`.
    pub fn debug_info(&self) -> R<Vec<String>> {
        if self.container.is_empty() {
            return Ok(Vec::new());
        }
        let mut parts = Vec::with_capacity(10);
        for i in 0..10 {
            let Some(v) = self.container.get(&i) else {
                return Err(SodiumError {
                    class: "Error",
                    message: "Call to a member function toInt() on null".to_owned(),
                });
            };
            parts.push(v.to_int().to_string());
        }
        Ok(vec![parts.join(", ")])
    }

    pub fn to_limbs(&self) -> [i64; 10] {
        std::array::from_fn(|i| self.container.get(&(i as i64)).map_or(0, Int32::to_int))
    }
}

/// Argument to a `Core32_Curve25519_Ge_*::__construct` call.
#[derive(Clone, Debug)]
pub enum Core32GeArg {
    Null,
    Fe(Core32Fe),
    Other(Value),
}

fn check_ge_arg(
    class: &str,
    pos: usize,
    param: &str,
    arg: Option<&Core32GeArg>,
    default_fe0: bool,
) -> R<Core32Fe> {
    match arg {
        None | Some(Core32GeArg::Null) => Ok(if default_fe0 {
            Core32Fe::fe_0()
        } else {
            Core32Fe::new()
        }),
        Some(Core32GeArg::Fe(fe)) => Ok(fe.clone()),
        Some(Core32GeArg::Other(v)) => Err(SodiumError::type_error(format!(
            "ParagonIE_Sodium_Core32_Curve25519_Ge_{class}::__construct(): Argument #{pos} (${param}) must be of type ?ParagonIE_Sodium_Core32_Curve25519_Fe, {} given",
            php_debug_type(v)
        ))),
    }
}

/// Construct a `ParagonIE_Sodium_Core32_Curve25519_Ge_{Cached,P1p1,P2,P3,Precomp}` and return its field limbs.
pub fn ge_ctor(class: &str, args: &[Core32GeArg]) -> R<Vec<[i64; 10]>> {
    let (params, default_fe0): (&[&str], bool) = match class {
        "P1p1" => (&["x", "y", "z", "t"], true),
        "P2" => (&["x", "y", "z"], false),
        "P3" => (&["x", "y", "z", "t"], false),
        "Cached" => (&["YplusX", "YminusX", "Z", "T2d"], false),
        "Precomp" => (&["yplusx", "yminusx", "xy2d"], true),
        _ => return Err(SodiumError::runtime(format!("unknown ge class: {class}"))),
    };
    let mut out = Vec::with_capacity(params.len());
    for (i, &param) in params.iter().enumerate() {
        let fe = check_ge_arg(class, i + 1, param, args.get(i), default_fe0)?;
        out.push(fe.to_limbs());
    }
    Ok(out)
}

fn to_signed32(w: &Int32) -> i64 {
    let n = w.to_int();
    if n >= 0x8000_0000 {
        n - 0x1_0000_0000
    } else {
        n
    }
}

/// `ParagonIE_Sodium_Core32_Curve25519::fe_frombytes( $s )`.
pub fn fe_frombytes_32(s: &[u8]) -> R<super::curve25519::Fe> {
    if s.len() != 32 {
        return Err(SodiumError::range("Expected a 32-byte string."));
    }
    let mut h0 = Int32::from_int(util::load_4_bytes(s)?);
    let mut h1 = Int32::from_int(util::load_3_bytes(&s[4..7])? << 6);
    let mut h2 = Int32::from_int(util::load_3_bytes(&s[7..10])? << 5);
    let mut h3 = Int32::from_int(util::load_3_bytes(&s[10..13])? << 3);
    let mut h4 = Int32::from_int(util::load_3_bytes(&s[13..16])? << 2);
    let mut h5 = Int32::from_int(util::load_4_bytes(&s[16..20])?);
    let mut h6 = Int32::from_int(util::load_3_bytes(&s[20..23])? << 7);
    let mut h7 = Int32::from_int(util::load_3_bytes(&s[23..26])? << 5);
    let mut h8 = Int32::from_int(util::load_3_bytes(&s[26..29])? << 4);
    let mut h9 = Int32::from_int((util::load_3_bytes(&s[29..32])? & 8_388_607) << 2);

    let carry9 = h9.add_int(1 << 24).shift_right(25)?;
    h0 = h0.add_int32(&carry9.mul_int(19, 5, false)?);
    h9 = h9.sub_int32(&carry9.shift_left(25)?);

    let carry1 = h1.add_int(1 << 24).shift_right(25)?;
    h2 = h2.add_int32(&carry1);
    h1 = h1.sub_int32(&carry1.shift_left(25)?);

    let carry3 = h3.add_int(1 << 24).shift_right(25)?;
    h4 = h4.add_int32(&carry3);
    h3 = h3.sub_int32(&carry3.shift_left(25)?);

    let carry5 = h5.add_int(1 << 24).shift_right(25)?;
    h6 = h6.add_int32(&carry5);
    h5 = h5.sub_int32(&carry5.shift_left(25)?);

    let carry7 = h7.add_int(1 << 24).shift_right(25)?;
    h8 = h8.add_int32(&carry7);
    h7 = h7.sub_int32(&carry7.shift_left(25)?);

    let carry0 = h0.add_int(1 << 25).shift_right(26)?;
    h1 = h1.add_int32(&carry0);
    h0 = h0.sub_int32(&carry0.shift_left(26)?);

    let carry2 = h2.add_int(1 << 25).shift_right(26)?;
    h3 = h3.add_int32(&carry2);
    h2 = h2.sub_int32(&carry2.shift_left(26)?);

    let carry4 = h4.add_int(1 << 25).shift_right(26)?;
    h5 = h5.add_int32(&carry4);
    h4 = h4.sub_int32(&carry4.shift_left(26)?);

    let carry6 = h6.add_int(1 << 25).shift_right(26)?;
    h7 = h7.add_int32(&carry6);
    h6 = h6.sub_int32(&carry6.shift_left(26)?);

    let carry8 = h8.add_int(1 << 25).shift_right(26)?;
    h9 = h9.add_int32(&carry8);
    h8 = h8.sub_int32(&carry8.shift_left(26)?);

    Ok(super::curve25519::Fe {
        e: [
            to_signed32(&h0),
            to_signed32(&h1),
            to_signed32(&h2),
            to_signed32(&h3),
            to_signed32(&h4),
            to_signed32(&h5),
            to_signed32(&h6),
            to_signed32(&h7),
            to_signed32(&h8),
            to_signed32(&h9),
        ],
    })
}

/// `ParagonIE_Sodium_Core32_Curve25519::fe_cmov( $f, $g, $b )`: masks directly by `$b` (not `-$b`).
pub fn fe_cmov_32(
    f: &super::curve25519::Fe,
    g: &super::curve25519::Fe,
    b: i64,
) -> super::curve25519::Fe {
    let mut out = [0i64; 10];
    for (i, slot) in out.iter_mut().enumerate() {
        let fi = Int32::from_int(f.e[i]);
        let gi = Int32::from_int(g.e[i]);
        let hi = fi.xor_int32(&fi.xor_int32(&gi).mask(b));
        *slot = to_signed32(&hi);
    }
    super::curve25519::Fe { e: out }
}

/// `ParagonIE_Sodium_Core32_Curve25519::cmov( $t, $u, $b )`.
pub fn cmov_32(
    t: &super::curve25519::GePrecomp,
    u: &super::curve25519::GePrecomp,
    b: i64,
) -> super::curve25519::GePrecomp {
    super::curve25519::GePrecomp {
        yplusx: fe_cmov_32(&t.yplusx, &u.yplusx, b),
        yminusx: fe_cmov_32(&t.yminusx, &u.yminusx, b),
        xy2d: fe_cmov_32(&t.xy2d, &u.xy2d, b),
    }
}

/// `ParagonIE_Sodium_Core32_X25519::crypto_scalarmult_curve25519_ref10( $n, $p )`.
pub fn x25519_ref10(n: &[u8], p: &[u8]) -> R<[u8; 32]> {
    use super::curve25519::{
        fe_0, fe_1, fe_add, fe_copy, fe_invert, fe_mul, fe_sq, fe_sub, fe_tobytes,
    };
    use super::x25519::{fe_cswap, fe_mul121666};
    if n.len() < 32 {
        return Err(SodiumError::sodium(
            "chrToInt() expects a string that is exactly 1 character long",
        ));
    }
    let mut e = n.to_vec();
    e[0] &= 248;
    e[31] = (e[31] & 127) | 64;
    let x1 = fe_frombytes_32(p)?;
    let mut x2 = fe_1();
    let mut z2 = fe_0();
    let mut x3 = fe_copy(&x1);
    let mut z3 = fe_1();
    let mut swap = 0i64;
    for pos in (0..=254).rev() {
        let b = (i64::from(e[pos / 8]) >> (pos & 7)) & 1;
        swap ^= b;
        fe_cswap(&mut x2, &mut x3, swap);
        fe_cswap(&mut z2, &mut z3, swap);
        swap = b;

        let tmp0 = fe_sub(&x3, &z3);
        let tmp1 = fe_sub(&x2, &z2);
        let x2_new = fe_add(&x2, &z2);
        let z2_new = fe_add(&x3, &z3);
        let z3_new = fe_mul(&tmp0, &x2_new);
        let z2_mul = fe_mul(&z2_new, &tmp1);
        let tmp0_sq = fe_sq(&tmp1);
        let tmp1_sq = fe_sq(&x2_new);
        x3 = fe_add(&z3_new, &z2_mul);
        let z2_sub = fe_sub(&z3_new, &z2_mul);
        x2 = fe_mul(&tmp1_sq, &tmp0_sq);
        let tmp1_diff = fe_sub(&tmp1_sq, &tmp0_sq);
        z2 = fe_sq(&z2_sub);
        let z3_m = fe_mul121666(&tmp1_diff);
        x3 = fe_sq(&x3);
        let tmp0_sum = fe_add(&tmp0_sq, &z3_m);
        z3 = fe_mul(&x1, &z2);
        z2 = fe_mul(&tmp1_diff, &tmp0_sum);
    }
    fe_cswap(&mut x2, &mut x3, swap);
    fe_cswap(&mut z2, &mut z3, swap);
    z2 = fe_invert(&z2);
    x2 = fe_mul(&x2, &z2);
    Ok(fe_tobytes(&x2))
}

/// `ParagonIE_Sodium_Core32_Ed25519::seed_keypair( $pk, $sk, $seed )`.
pub fn ed25519_seed_keypair(seed: &[u8]) -> R<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    if seed.len() != 32 {
        return Err(SodiumError::range(
            "crypto_sign keypair seed must be 32 bytes long",
        ));
    }
    let (pk, sk) = super::ed25519::seed_keypair(seed)?;
    let ret = sk.clone();
    Ok((pk, sk, ret))
}

/// `ParagonIE_Sodium_Core32_Ed25519::publickey( $keypair )`.
pub fn ed25519_publickey(kp: &[u8]) -> R<Vec<u8>> {
    if kp.len() != 96 {
        return Err(SodiumError::range(
            "crypto_sign keypair must be 96 bytes long",
        ));
    }
    super::ed25519::publickey(kp)
}

/// `ParagonIE_Sodium_Core32_Ed25519::secretkey( $keypair )`.
pub fn ed25519_secretkey(kp: &[u8]) -> R<Vec<u8>> {
    if kp.len() != 96 {
        return Err(SodiumError::range(
            "crypto_sign keypair must be 96 bytes long",
        ));
    }
    super::ed25519::secretkey(kp)
}

/// `ParagonIE_Sodium_Core32_Ed25519::pk_to_curve25519( $pk )`.
pub fn ed25519_pk_to_curve25519(pk: &[u8]) -> R<[u8; 32]> {
    if super::ed25519::small_order(pk)? {
        return Err(SodiumError::sodium("Public key is on a small order"));
    }
    let _ = fe_frombytes_32(pk)?;
    let a = super::curve25519_ge::ge_frombytes_negate_vartime(pk)?;
    let p1 = super::curve25519_ge::ge_mul_l(&a);
    if !super::curve25519::fe_isnonzero(&p1.x) {
        return Err(SodiumError::sodium("Unexpected zero result"));
    }
    let x = super::x25519::edwards_to_montgomery(&a.y, &a.z);
    Ok(super::curve25519::fe_tobytes(&x))
}

/// `ParagonIE_Sodium_Core32_Ed25519::sign_detached( $message, $sk )`.
pub fn ed25519_sign_detached(message: &[u8], sk: &[u8]) -> R<Vec<u8>> {
    use sha2::{Digest, Sha512};
    let mut az = {
        let mut h = Sha512::new();
        h.update(util::substr_bytes(sk, 0, Some(32)));
        h.finalize().to_vec()
    };
    az[0] &= 248;
    az[31] &= 63;
    az[31] |= 64;

    let nonce = {
        let mut h = Sha512::new();
        h.update(&az[32..64]);
        h.update(message);
        h.finalize().to_vec()
    };
    let nonce_red = super::curve25519_ge::sc_reduce(&nonce)?;
    let r_pt = super::curve25519_ge::ge_scalarmult_base(&nonce_red)?;
    let r_bytes = super::curve25519_ge::ge_p3_tobytes(&r_pt);

    let pk = util::substr_bytes(sk, 32, None);
    let hram_digest = {
        let mut h = Sha512::new();
        h.update(r_bytes);
        h.update(util::substr_bytes(&pk, 0, Some(32)));
        h.update(message);
        h.finalize().to_vec()
    };
    let hram = super::curve25519_ge::sc_reduce(&hram_digest)?;
    let sig_s = super::curve25519_ge::sc_muladd(&hram, &az[..32], &nonce_red)?;
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&r_bytes);
    out.extend_from_slice(&sig_s[..32]);
    Ok(out)
}

/// `ParagonIE_Sodium_Core32_Ed25519::sign( $message, $sk )`.
pub fn ed25519_sign(message: &[u8], sk: &[u8]) -> R<Vec<u8>> {
    let mut sig = ed25519_sign_detached(message, sk)?;
    sig.extend_from_slice(message);
    Ok(sig)
}

/// `ParagonIE_Sodium_Core32_Ed25519::verify_detached( $sig, $message, $pk )`.
pub fn ed25519_verify_detached(sig: &[u8], message: &[u8], pk: &[u8]) -> R<bool> {
    if sig.len() < 64 {
        return Err(SodiumError::sodium("Signature is too short"));
    }
    if (sig[63] & 240) != 0 && super::ed25519::check_s_lt_l(&sig[32..64])? {
        return Err(SodiumError::sodium("S < L - Invalid signature"));
    }
    if super::ed25519::small_order(sig)? {
        return Err(SodiumError::sodium("Signature is on too small of an order"));
    }
    if (sig[63] & 224) != 0 {
        return Err(SodiumError::sodium("Invalid signature"));
    }
    let pk32 = util::substr_bytes(pk, 0, Some(32));
    let mut d = 0u8;
    for &b in &pk32 {
        d |= b;
    }
    if d == 0 {
        return Err(SodiumError::sodium("All zero public key"));
    }
    let _ = fe_frombytes_32(pk)?;
    super::curve25519::with_core32_fast_mult(|| {
        let a = super::curve25519_ge::ge_frombytes_negate_vartime(pk)?;
        let mut h_in = Vec::with_capacity(64 + message.len());
        h_in.extend_from_slice(&sig[..32]);
        h_in.extend_from_slice(&pk32);
        h_in.extend_from_slice(message);
        let h_digest = {
            use sha2::{Digest, Sha512};
            let mut hasher = Sha512::new();
            hasher.update(&h_in);
            hasher.finalize()
        };
        let mut h = super::curve25519_ge::sc_reduce(&h_digest)?;
        h.extend_from_slice(&h_digest[32..]);
        let r = super::curve25519_ge::ge_double_scalarmult_vartime(&h, &a, &sig[32..])?;
        let rcheck = super::curve25519_ge::ge_tobytes(&r);
        Ok(util::hash_equals_bytes(&rcheck, &sig[..32]))
    })
}

/// `ParagonIE_Sodium_Core32_Ed25519::sign_open( $message, $pk )`.
pub fn ed25519_sign_open(message: &[u8], pk: &[u8]) -> R<Vec<u8>> {
    let sig = util::substr_bytes(message, 0, Some(64));
    let msg = util::substr_bytes(message, 64, None);
    if ed25519_verify_detached(&sig, &msg, pk)? {
        Ok(msg)
    } else {
        Err(SodiumError::sodium("Invalid signature"))
    }
}

/// `sodiumCompatAutoloader( $class )` from `wp-includes/sodium_compat/autoload.php`.
pub fn sodium_compat_autoloader(class: &str, src_dir: &std::path::Path) -> bool {
    const PREFIX: &str = "ParagonIE_Sodium_";
    let Some(rel) = class.strip_prefix(PREFIX) else {
        return false;
    };
    let file = src_dir.join(format!("{}.php", rel.replace('_', "/")));
    file.exists()
}
