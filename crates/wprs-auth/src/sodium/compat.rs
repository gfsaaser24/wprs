//! Port of `ParagonIE_Sodium_Compat` (`wp-includes/sodium_compat/src/Compat.php`), pure-PHP path.
//!
//! The reference runs with `ParagonIE_Sodium_Compat::$disableFallbackForUnitTests = true`:
//! `useNewSodiumAPI()` and `use_fallback()` are false, so every method validates its arguments
//! and then calls `ParagonIE_Sodium_Crypto` / `Core` (the 32-bit `Crypto32` branch is never taken).
//! Methods take PHP values (`&Value`) and run `declareScalarType` on them like PHP does; by-reference
//! parameters are `&mut Value`. The simple methods are mechanical translations of the PHP source.
//!
//! Not ported: the three AES-256-GCM methods (they depend on OpenSSL).

#![allow(non_snake_case, unused_variables)]

use super::base64::Base64Variant;
use super::{
    SodiumError, aegis, chacha20, crypto, curve25519_ge, ed25519, ristretto255, salsa20, siphash,
    util,
};
use sha2::{Digest, Sha512};
use wprs_php::Value;

/// A PHP return value.
#[derive(Debug, Clone, PartialEq)]
pub enum Ret {
    Null,
    Bool(bool),
    Int(i64),
    Bytes(Vec<u8>),
    List(Vec<Ret>),
}

impl From<Vec<u8>> for Ret {
    fn from(v: Vec<u8>) -> Self {
        Ret::Bytes(v)
    }
}
impl From<[u8; 8]> for Ret {
    fn from(v: [u8; 8]) -> Self {
        Ret::Bytes(v.to_vec())
    }
}
impl From<bool> for Ret {
    fn from(v: bool) -> Self {
        Ret::Bool(v)
    }
}
impl From<i64> for Ret {
    fn from(v: i64) -> Self {
        Ret::Int(v)
    }
}

pub const LIBRARY_MAJOR_VERSION: i64 = 9;
pub const LIBRARY_MINOR_VERSION: i64 = 1;
pub const LIBRARY_VERSION_MAJOR: i64 = 9;
pub const LIBRARY_VERSION_MINOR: i64 = 1;
pub const VERSION_STRING: &str = "polyfill-1.0.8";
pub const BASE64_VARIANT_ORIGINAL: i64 = 1;
pub const BASE64_VARIANT_ORIGINAL_NO_PADDING: i64 = 3;
pub const BASE64_VARIANT_URLSAFE: i64 = 5;
pub const BASE64_VARIANT_URLSAFE_NO_PADDING: i64 = 7;
pub const CRYPTO_AEAD_AES256GCM_KEYBYTES: i64 = 32;
pub const CRYPTO_AEAD_AES256GCM_NSECBYTES: i64 = 0;
pub const CRYPTO_AEAD_AES256GCM_NPUBBYTES: i64 = 12;
pub const CRYPTO_AEAD_AES256GCM_ABYTES: i64 = 16;
pub const CRYPTO_AEAD_AEGIS128L_KEYBYTES: i64 = 16;
pub const CRYPTO_AEAD_AEGIS128L_NSECBYTES: i64 = 0;
pub const CRYPTO_AEAD_AEGIS128L_NPUBBYTES: i64 = 16;
pub const CRYPTO_AEAD_AEGIS128L_ABYTES: i64 = 32;
pub const CRYPTO_AEAD_AEGIS256_KEYBYTES: i64 = 32;
pub const CRYPTO_AEAD_AEGIS256_NSECBYTES: i64 = 0;
pub const CRYPTO_AEAD_AEGIS256_NPUBBYTES: i64 = 32;
pub const CRYPTO_AEAD_AEGIS256_ABYTES: i64 = 32;
pub const CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES: i64 = 32;
pub const CRYPTO_AEAD_CHACHA20POLY1305_NSECBYTES: i64 = 0;
pub const CRYPTO_AEAD_CHACHA20POLY1305_NPUBBYTES: i64 = 8;
pub const CRYPTO_AEAD_CHACHA20POLY1305_ABYTES: i64 = 16;
pub const CRYPTO_AEAD_CHACHA20POLY1305_IETF_KEYBYTES: i64 = 32;
pub const CRYPTO_AEAD_CHACHA20POLY1305_IETF_NSECBYTES: i64 = 0;
pub const CRYPTO_AEAD_CHACHA20POLY1305_IETF_NPUBBYTES: i64 = 12;
pub const CRYPTO_AEAD_CHACHA20POLY1305_IETF_ABYTES: i64 = 16;
pub const CRYPTO_AEAD_XCHACHA20POLY1305_IETF_KEYBYTES: i64 = 32;
pub const CRYPTO_AEAD_XCHACHA20POLY1305_IETF_NSECBYTES: i64 = 0;
pub const CRYPTO_AEAD_XCHACHA20POLY1305_IETF_NPUBBYTES: i64 = 24;
pub const CRYPTO_AEAD_XCHACHA20POLY1305_IETF_ABYTES: i64 = 16;
pub const CRYPTO_AUTH_BYTES: i64 = 32;
pub const CRYPTO_AUTH_KEYBYTES: i64 = 32;
pub const CRYPTO_BOX_SEALBYTES: i64 = 16;
pub const CRYPTO_BOX_SECRETKEYBYTES: i64 = 32;
pub const CRYPTO_BOX_PUBLICKEYBYTES: i64 = 32;
pub const CRYPTO_BOX_KEYPAIRBYTES: i64 = 64;
pub const CRYPTO_BOX_MACBYTES: i64 = 16;
pub const CRYPTO_BOX_NONCEBYTES: i64 = 24;
pub const CRYPTO_BOX_SEEDBYTES: i64 = 32;
pub const CRYPTO_CORE_RISTRETTO255_BYTES: i64 = 32;
pub const CRYPTO_CORE_RISTRETTO255_SCALARBYTES: i64 = 32;
pub const CRYPTO_CORE_RISTRETTO255_HASHBYTES: i64 = 64;
pub const CRYPTO_CORE_RISTRETTO255_NONREDUCEDSCALARBYTES: i64 = 64;
pub const CRYPTO_KDF_BYTES_MIN: i64 = 16;
pub const CRYPTO_KDF_BYTES_MAX: i64 = 64;
pub const CRYPTO_KDF_CONTEXTBYTES: i64 = 8;
pub const CRYPTO_KDF_KEYBYTES: i64 = 32;
pub const CRYPTO_KX_BYTES: i64 = 32;
pub const CRYPTO_KX_PRIMITIVE: &str = "x25519blake2b";
pub const CRYPTO_KX_SEEDBYTES: i64 = 32;
pub const CRYPTO_KX_KEYPAIRBYTES: i64 = 64;
pub const CRYPTO_KX_PUBLICKEYBYTES: i64 = 32;
pub const CRYPTO_KX_SECRETKEYBYTES: i64 = 32;
pub const CRYPTO_KX_SESSIONKEYBYTES: i64 = 32;
pub const CRYPTO_GENERICHASH_BYTES: i64 = 32;
pub const CRYPTO_GENERICHASH_BYTES_MIN: i64 = 16;
pub const CRYPTO_GENERICHASH_BYTES_MAX: i64 = 64;
pub const CRYPTO_GENERICHASH_KEYBYTES: i64 = 32;
pub const CRYPTO_GENERICHASH_KEYBYTES_MIN: i64 = 16;
pub const CRYPTO_GENERICHASH_KEYBYTES_MAX: i64 = 64;
pub const CRYPTO_PWHASH_SALTBYTES: i64 = 16;
pub const CRYPTO_PWHASH_STRPREFIX: &str = "$argon2id$";
pub const CRYPTO_PWHASH_ALG_ARGON2I13: i64 = 1;
pub const CRYPTO_PWHASH_ALG_ARGON2ID13: i64 = 2;
pub const CRYPTO_PWHASH_MEMLIMIT_INTERACTIVE: i64 = 33554432;
pub const CRYPTO_PWHASH_OPSLIMIT_INTERACTIVE: i64 = 4;
pub const CRYPTO_PWHASH_MEMLIMIT_MODERATE: i64 = 134217728;
pub const CRYPTO_PWHASH_OPSLIMIT_MODERATE: i64 = 6;
pub const CRYPTO_PWHASH_MEMLIMIT_SENSITIVE: i64 = 536870912;
pub const CRYPTO_PWHASH_OPSLIMIT_SENSITIVE: i64 = 8;
pub const CRYPTO_PWHASH_SCRYPTSALSA208SHA256_SALTBYTES: i64 = 32;
pub const CRYPTO_PWHASH_SCRYPTSALSA208SHA256_STRPREFIX: &str = "$7$";
pub const CRYPTO_PWHASH_SCRYPTSALSA208SHA256_OPSLIMIT_INTERACTIVE: i64 = 534288;
pub const CRYPTO_PWHASH_SCRYPTSALSA208SHA256_MEMLIMIT_INTERACTIVE: i64 = 16777216;
pub const CRYPTO_PWHASH_SCRYPTSALSA208SHA256_OPSLIMIT_SENSITIVE: i64 = 33554432;
pub const CRYPTO_PWHASH_SCRYPTSALSA208SHA256_MEMLIMIT_SENSITIVE: i64 = 1073741824;
pub const CRYPTO_SCALARMULT_BYTES: i64 = 32;
pub const CRYPTO_SCALARMULT_SCALARBYTES: i64 = 32;
pub const CRYPTO_SCALARMULT_RISTRETTO255_BYTES: i64 = 32;
pub const CRYPTO_SCALARMULT_RISTRETTO255_SCALARBYTES: i64 = 32;
pub const CRYPTO_SHORTHASH_BYTES: i64 = 8;
pub const CRYPTO_SHORTHASH_KEYBYTES: i64 = 16;
pub const CRYPTO_SECRETBOX_KEYBYTES: i64 = 32;
pub const CRYPTO_SECRETBOX_MACBYTES: i64 = 16;
pub const CRYPTO_SECRETBOX_NONCEBYTES: i64 = 24;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_ABYTES: i64 = 17;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_HEADERBYTES: i64 = 24;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_KEYBYTES: i64 = 32;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_TAG_PUSH: i64 = 0;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_TAG_PULL: i64 = 1;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_TAG_REKEY: i64 = 2;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_TAG_FINAL: i64 = 3;
pub const CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_MESSAGEBYTES_MAX: i64 = 0x3fffffff80;
pub const CRYPTO_SIGN_BYTES: i64 = 64;
pub const CRYPTO_SIGN_SEEDBYTES: i64 = 32;
pub const CRYPTO_SIGN_PUBLICKEYBYTES: i64 = 32;
pub const CRYPTO_SIGN_SECRETKEYBYTES: i64 = 64;
pub const CRYPTO_SIGN_KEYPAIRBYTES: i64 = 96;
pub const CRYPTO_STREAM_KEYBYTES: i64 = 32;
pub const CRYPTO_STREAM_NONCEBYTES: i64 = 24;
pub const CRYPTO_STREAM_XCHACHA20_KEYBYTES: i64 = 32;
pub const CRYPTO_STREAM_XCHACHA20_NONCEBYTES: i64 = 24;

fn ds(v: &Value, idx: i64) -> Result<Vec<u8>, SodiumError> {
    match util::declare_scalar_type(&[
        v.clone(),
        Value::String(b"string".to_vec()),
        Value::Int(idx),
    ])? {
        Value::String(s) => Ok(s),
        _ => Err(SodiumError::type_error("String expected")),
    }
}

fn di(v: &Value, idx: i64) -> Result<i64, SodiumError> {
    match util::declare_scalar_type(&[v.clone(), Value::String(b"int".to_vec()), Value::Int(idx)])?
    {
        Value::Int(i) => Ok(i),
        _ => Err(SodiumError::type_error("Integer expected")),
    }
}

/// A PHP value used as a string without a `declareScalarType` check.
fn ds_raw(v: &Value) -> Result<Vec<u8>, SodiumError> {
    match v {
        Value::String(s) => Ok(s.clone()),
        _ => Err(SodiumError::type_error("String expected")),
    }
}

fn ds_of(r: &Ret) -> Vec<u8> {
    match r {
        Ret::Bytes(b) => b.clone(),
        _ => Vec::new(),
    }
}

/// PHP `empty($string)`: `""` and `"0"`.
fn php_empty(s: &[u8]) -> bool {
    s.is_empty() || s == b"0"
}

/// PHP `empty($value)`.
fn php_empty_value(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Int(i) => *i == 0,
        Value::Float(f) => *f == 0.0,
        Value::String(s) => php_empty(s),
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
    }
}

trait IsNull {
    fn is_null(&self) -> bool;
}
impl IsNull for Value {
    fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
}

fn str_replace(search: &[u8], subject: &[u8]) -> Vec<u8> {
    if search.is_empty() {
        return subject.to_vec();
    }
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if subject[i..].starts_with(search) {
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

fn str_pad_right(s: &[u8], len: usize) -> Vec<u8> {
    let mut v = s.to_vec();
    if v.len() < len {
        v.resize(len, 0);
    }
    v
}

fn sha512_bytes(data: &[u8]) -> Vec<u8> {
    Sha512::digest(data).to_vec()
}

fn php_gettype_name(v: &Value) -> String {
    super::php_gettype(v).to_string()
}

/// PHP `random_bytes($n)`.
fn random_bytes(n: i64) -> Result<Vec<u8>, SodiumError> {
    if n < 1 {
        return Err(SodiumError::value_error(
            "random_bytes(): Argument #1 ($length) must be greater than 0",
        ));
    }
    let mut buf = vec![0u8; n as usize];
    getrandom::fill(&mut buf).map_err(|e| SodiumError::runtime(e.to_string()))?;
    Ok(buf)
}

/// PHP `random_int($min, $max)`.
fn random_int(min: i64, max: i64) -> Result<i64, SodiumError> {
    if min > max {
        return Err(SodiumError::value_error(
            "random_int(): Argument #1 ($min) must be less than or equal to argument #2 ($max)",
        ));
    }
    let span = (max as i128 - min as i128 + 1) as u128;
    let mut buf = [0u8; 8];
    loop {
        getrandom::fill(&mut buf).map_err(|e| SodiumError::runtime(e.to_string()))?;
        let r = u64::from_le_bytes(buf) as u128;
        let limit = (u64::MAX as u128 + 1) / span * span;
        if r < limit {
            return Ok((min as i128 + (r % span) as i128) as i64);
        }
    }
}

fn fill(args: &[Value], defaults: &[Value]) -> Vec<Value> {
    let mut out = args.to_vec();
    while out.len() < defaults.len() {
        out.push(defaults[out.len()].clone());
    }
    out
}

/// Call a `ParagonIE_Sodium_Compat` method by name. `args` holds the positional arguments (missing
/// trailing ones take their PHP defaults) and is updated in place for by-reference parameters.
pub fn call(name: &str, args: &mut Vec<Value>) -> Result<Ret, SodiumError> {
    match name {
        "add" => {
            let mut a = fill(args, &[Value::Null, Value::Null]);
            let (first, rest) = a.split_at_mut(1);
            let r = add(&mut first[0], &rest[0]);
            *args = a;
            r
        }
        "base642bin" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::String(Vec::new())]);
            base642bin(&a[0], &a[1], &a[2])
        }
        "bin2base64" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            bin2base64(&a[0], &a[1])
        }
        "bin2hex" => {
            let a = fill(args, &[Value::Null]);
            bin2hex(&a[0])
        }
        "compare" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            compare(&a[0], &a[1])
        }
        "crypto_aead_aegis128l_decrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_aegis128l_decrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_aegis128l_encrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_aegis128l_encrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_aegis128l_keygen" => crypto_aead_aegis128l_keygen(),
        "crypto_aead_aegis256_decrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_aegis256_decrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_aegis256_encrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_aegis256_encrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_aegis256_keygen" => crypto_aead_aegis256_keygen(),
        "crypto_aead_aes256gcm_is_available" => crypto_aead_aes256gcm_is_available(),
        "crypto_aead_aes256gcm_decrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_aes256gcm_decrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_aes256gcm_encrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_aes256gcm_encrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_aes256gcm_keygen" => crypto_aead_aes256gcm_keygen(),
        "crypto_aead_chacha20poly1305_decrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_chacha20poly1305_decrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_chacha20poly1305_encrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_chacha20poly1305_encrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_chacha20poly1305_ietf_decrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_chacha20poly1305_ietf_decrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_chacha20poly1305_keygen" => crypto_aead_chacha20poly1305_keygen(),
        "crypto_aead_chacha20poly1305_ietf_encrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_aead_chacha20poly1305_ietf_encrypt(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_aead_chacha20poly1305_ietf_keygen" => crypto_aead_chacha20poly1305_ietf_keygen(),
        "crypto_aead_xchacha20poly1305_ietf_decrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::Bool(false),
                ],
            );
            crypto_aead_xchacha20poly1305_ietf_decrypt(&a[0], &a[1], &a[2], &a[3], &a[4])
        }
        "crypto_aead_xchacha20poly1305_ietf_encrypt" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                    Value::Bool(false),
                ],
            );
            crypto_aead_xchacha20poly1305_ietf_encrypt(&a[0], &a[1], &a[2], &a[3], &a[4])
        }
        "crypto_aead_xchacha20poly1305_ietf_keygen" => crypto_aead_xchacha20poly1305_ietf_keygen(),
        "crypto_auth" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_auth(&a[0], &a[1])
        }
        "crypto_auth_keygen" => crypto_auth_keygen(),
        "crypto_auth_verify" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_auth_verify(&a[0], &a[1], &a[2])
        }
        "crypto_box" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_box(&a[0], &a[1], &a[2])
        }
        "crypto_box_seal" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_box_seal(&a[0], &a[1])
        }
        "crypto_box_seal_open" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_box_seal_open(&a[0], &a[1])
        }
        "crypto_box_keypair" => crypto_box_keypair(),
        "crypto_box_keypair_from_secretkey_and_publickey" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_box_keypair_from_secretkey_and_publickey(&a[0], &a[1])
        }
        "crypto_box_open" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_box_open(&a[0], &a[1], &a[2])
        }
        "crypto_box_publickey" => {
            let a = fill(args, &[Value::Null]);
            crypto_box_publickey(&a[0])
        }
        "crypto_box_publickey_from_secretkey" => {
            let a = fill(args, &[Value::Null]);
            crypto_box_publickey_from_secretkey(&a[0])
        }
        "crypto_box_secretkey" => {
            let a = fill(args, &[Value::Null]);
            crypto_box_secretkey(&a[0])
        }
        "crypto_box_seed_keypair" => {
            let a = fill(args, &[Value::Null]);
            crypto_box_seed_keypair(&a[0])
        }
        "crypto_generichash" => {
            let a = fill(
                args,
                &[
                    Value::Null,
                    Value::String(Vec::new()),
                    Value::Int(CRYPTO_GENERICHASH_BYTES),
                ],
            );
            crypto_generichash(&a[0], &a[1], &a[2])
        }
        "crypto_generichash_final" => {
            let mut a = fill(args, &[Value::Null, Value::Int(CRYPTO_GENERICHASH_BYTES)]);
            let (first, rest) = a.split_at_mut(1);
            let r = crypto_generichash_final(&mut first[0], &rest[0]);
            *args = a;
            r
        }
        "crypto_generichash_init" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::Int(CRYPTO_GENERICHASH_BYTES),
                ],
            );
            crypto_generichash_init(&a[0], &a[1])
        }
        "crypto_generichash_init_salt_personal" => {
            let a = fill(
                args,
                &[
                    Value::String(Vec::new()),
                    Value::Int(CRYPTO_GENERICHASH_BYTES),
                    Value::String(Vec::new()),
                    Value::String(Vec::new()),
                ],
            );
            crypto_generichash_init_salt_personal(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_generichash_update" => {
            let mut a = fill(args, &[Value::Null, Value::Null]);
            let (first, rest) = a.split_at_mut(1);
            let r = crypto_generichash_update(&mut first[0], &rest[0]);
            *args = a;
            r
        }
        "crypto_generichash_keygen" => crypto_generichash_keygen(),
        "crypto_kdf_derive_from_key" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            crypto_kdf_derive_from_key(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_kdf_keygen" => crypto_kdf_keygen(),
        "crypto_kx" => {
            let a = fill(
                args,
                &[
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Bool(false),
                ],
            );
            crypto_kx(&a[0], &a[1], &a[2], &a[3], &a[4])
        }
        "crypto_kx_seed_keypair" => {
            let a = fill(args, &[Value::Null]);
            crypto_kx_seed_keypair(&a[0])
        }
        "crypto_kx_keypair" => crypto_kx_keypair(),
        "crypto_kx_client_session_keys" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_kx_client_session_keys(&a[0], &a[1])
        }
        "crypto_kx_server_session_keys" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_kx_server_session_keys(&a[0], &a[1])
        }
        "crypto_kx_secretkey" => {
            let a = fill(args, &[Value::Null]);
            crypto_kx_secretkey(&a[0])
        }
        "crypto_kx_publickey" => {
            let a = fill(args, &[Value::Null]);
            crypto_kx_publickey(&a[0])
        }
        "crypto_pwhash" => {
            let a = fill(
                args,
                &[
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                ],
            );
            crypto_pwhash(&a[0], &a[1], &a[2], &a[3], &a[4], &a[5])
        }
        "crypto_pwhash_is_available" => crypto_pwhash_is_available(),
        "crypto_pwhash_str" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_pwhash_str(&a[0], &a[1], &a[2])
        }
        "crypto_pwhash_str_needs_rehash" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_pwhash_str_needs_rehash(&a[0], &a[1], &a[2])
        }
        "crypto_pwhash_str_verify" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_pwhash_str_verify(&a[0], &a[1])
        }
        "crypto_pwhash_scryptsalsa208sha256" => {
            let a = fill(
                args,
                &[
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                ],
            );
            crypto_pwhash_scryptsalsa208sha256(&a[0], &a[1], &a[2], &a[3], &a[4])
        }
        "crypto_pwhash_scryptsalsa208sha256_is_available" => {
            crypto_pwhash_scryptsalsa208sha256_is_available()
        }
        "crypto_pwhash_scryptsalsa208sha256_str" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_pwhash_scryptsalsa208sha256_str(&a[0], &a[1], &a[2])
        }
        "crypto_pwhash_scryptsalsa208sha256_str_verify" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_pwhash_scryptsalsa208sha256_str_verify(&a[0], &a[1])
        }
        "crypto_scalarmult" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_scalarmult(&a[0], &a[1])
        }
        "crypto_scalarmult_base" => {
            let a = fill(args, &[Value::Null]);
            crypto_scalarmult_base(&a[0])
        }
        "crypto_secretbox" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_secretbox(&a[0], &a[1], &a[2])
        }
        "crypto_secretbox_open" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_secretbox_open(&a[0], &a[1], &a[2])
        }
        "crypto_secretbox_keygen" => crypto_secretbox_keygen(),
        "crypto_secretbox_xchacha20poly1305" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_secretbox_xchacha20poly1305(&a[0], &a[1], &a[2])
        }
        "crypto_secretbox_xchacha20poly1305_open" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_secretbox_xchacha20poly1305_open(&a[0], &a[1], &a[2])
        }
        "crypto_secretstream_xchacha20poly1305_init_push" => {
            let a = fill(args, &[Value::Null]);
            crypto_secretstream_xchacha20poly1305_init_push(&a[0])
        }
        "crypto_secretstream_xchacha20poly1305_init_pull" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_secretstream_xchacha20poly1305_init_pull(&a[0], &a[1])
        }
        "crypto_secretstream_xchacha20poly1305_push" => {
            let mut a = fill(
                args,
                &[
                    Value::Null,
                    Value::Null,
                    Value::String(Vec::new()),
                    Value::Int(0),
                ],
            );
            let (first, rest) = a.split_at_mut(1);
            let r = crypto_secretstream_xchacha20poly1305_push(
                &mut first[0],
                &rest[0],
                &rest[1],
                &rest[2],
            );
            *args = a;
            r
        }
        "crypto_secretstream_xchacha20poly1305_pull" => {
            let mut a = fill(args, &[Value::Null, Value::Null, Value::String(Vec::new())]);
            let (first, rest) = a.split_at_mut(1);
            let r = crypto_secretstream_xchacha20poly1305_pull(&mut first[0], &rest[0], &rest[1]);
            *args = a;
            r
        }
        "crypto_secretstream_xchacha20poly1305_keygen" => {
            crypto_secretstream_xchacha20poly1305_keygen()
        }
        "crypto_secretstream_xchacha20poly1305_rekey" => {
            let mut a = fill(args, &[Value::Null]);
            let (first, rest) = a.split_at_mut(1);
            let r = crypto_secretstream_xchacha20poly1305_rekey(&mut first[0]);
            *args = a;
            r
        }
        "crypto_shorthash" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_shorthash(&a[0], &a[1])
        }
        "crypto_shorthash_keygen" => crypto_shorthash_keygen(),
        "crypto_sign" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_sign(&a[0], &a[1])
        }
        "crypto_sign_open" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_sign_open(&a[0], &a[1])
        }
        "crypto_sign_keypair" => crypto_sign_keypair(),
        "crypto_sign_keypair_from_secretkey_and_publickey" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_sign_keypair_from_secretkey_and_publickey(&a[0], &a[1])
        }
        "crypto_sign_seed_keypair" => {
            let a = fill(args, &[Value::Null]);
            crypto_sign_seed_keypair(&a[0])
        }
        "crypto_sign_publickey" => {
            let a = fill(args, &[Value::Null]);
            crypto_sign_publickey(&a[0])
        }
        "crypto_sign_publickey_from_secretkey" => {
            let a = fill(args, &[Value::Null]);
            crypto_sign_publickey_from_secretkey(&a[0])
        }
        "crypto_sign_secretkey" => {
            let a = fill(args, &[Value::Null]);
            crypto_sign_secretkey(&a[0])
        }
        "crypto_sign_detached" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            crypto_sign_detached(&a[0], &a[1])
        }
        "crypto_sign_verify_detached" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_sign_verify_detached(&a[0], &a[1], &a[2])
        }
        "crypto_sign_ed25519_pk_to_curve25519" => {
            let a = fill(args, &[Value::Null]);
            crypto_sign_ed25519_pk_to_curve25519(&a[0])
        }
        "crypto_sign_ed25519_sk_to_curve25519" => {
            let a = fill(args, &[Value::Null]);
            crypto_sign_ed25519_sk_to_curve25519(&a[0])
        }
        "crypto_stream" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_stream(&a[0], &a[1], &a[2])
        }
        "crypto_stream_xor" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            crypto_stream_xor(&a[0], &a[1], &a[2])
        }
        "crypto_stream_keygen" => crypto_stream_keygen(),
        "crypto_stream_xchacha20" => {
            let a = fill(
                args,
                &[Value::Null, Value::Null, Value::Null, Value::Bool(false)],
            );
            crypto_stream_xchacha20(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_stream_xchacha20_xor" => {
            let a = fill(
                args,
                &[Value::Null, Value::Null, Value::Null, Value::Bool(false)],
            );
            crypto_stream_xchacha20_xor(&a[0], &a[1], &a[2], &a[3])
        }
        "crypto_stream_xchacha20_xor_ic" => {
            let a = fill(
                args,
                &[
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Bool(false),
                ],
            );
            crypto_stream_xchacha20_xor_ic(&a[0], &a[1], &a[2], &a[3], &a[4])
        }
        "crypto_stream_xchacha20_keygen" => crypto_stream_xchacha20_keygen(),
        "hex2bin" => {
            let a = fill(args, &[Value::Null, Value::String(Vec::new())]);
            hex2bin(&a[0], &a[1])
        }
        "increment" => {
            let mut a = fill(args, &[Value::Null]);
            let (first, rest) = a.split_at_mut(1);
            let r = increment(&mut first[0]);
            *args = a;
            r
        }
        "is_zero" => {
            let a = fill(args, &[Value::Null]);
            is_zero(&a[0])
        }
        "library_version_major" => library_version_major(),
        "library_version_minor" => library_version_minor(),
        "memcmp" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            memcmp(&a[0], &a[1])
        }
        "memzero" => {
            let mut a = fill(args, &[Value::Null]);
            let (first, rest) = a.split_at_mut(1);
            let r = memzero(&mut first[0]);
            *args = a;
            r
        }
        "pad" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            pad(&a[0], &a[1], &a[2])
        }
        "unpad" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            unpad(&a[0], &a[1], &a[2])
        }
        "polyfill_is_fast" => polyfill_is_fast(),
        "randombytes_buf" => {
            let a = fill(args, &[Value::Null]);
            randombytes_buf(&a[0])
        }
        "randombytes_uniform" => {
            let a = fill(args, &[Value::Null]);
            randombytes_uniform(&a[0])
        }
        "randombytes_random16" => randombytes_random16(),
        "ristretto255_is_valid_point" => {
            let a = fill(args, &[Value::Null, Value::Bool(false)]);
            ristretto255_is_valid_point(&a[0], &a[1])
        }
        "ristretto255_add" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            ristretto255_add(&a[0], &a[1], &a[2])
        }
        "ristretto255_sub" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            ristretto255_sub(&a[0], &a[1], &a[2])
        }
        "ristretto255_from_hash" => {
            let a = fill(args, &[Value::Null, Value::Bool(false)]);
            ristretto255_from_hash(&a[0], &a[1])
        }
        "ristretto255_random" => {
            let a = fill(args, &[Value::Bool(false)]);
            ristretto255_random(&a[0])
        }
        "ristretto255_scalar_random" => {
            let a = fill(args, &[Value::Bool(false)]);
            ristretto255_scalar_random(&a[0])
        }
        "ristretto255_scalar_invert" => {
            let a = fill(args, &[Value::Null, Value::Bool(false)]);
            ristretto255_scalar_invert(&a[0], &a[1])
        }
        "ristretto255_scalar_negate" => {
            let a = fill(args, &[Value::Null, Value::Bool(false)]);
            ristretto255_scalar_negate(&a[0], &a[1])
        }
        "ristretto255_scalar_complement" => {
            let a = fill(args, &[Value::Null, Value::Bool(false)]);
            ristretto255_scalar_complement(&a[0], &a[1])
        }
        "ristretto255_scalar_add" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            ristretto255_scalar_add(&a[0], &a[1], &a[2])
        }
        "ristretto255_scalar_sub" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            ristretto255_scalar_sub(&a[0], &a[1], &a[2])
        }
        "ristretto255_scalar_mul" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            ristretto255_scalar_mul(&a[0], &a[1], &a[2])
        }
        "scalarmult_ristretto255" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Bool(false)]);
            scalarmult_ristretto255(&a[0], &a[1], &a[2])
        }
        "scalarmult_ristretto255_base" => {
            let a = fill(args, &[Value::Null, Value::Bool(false)]);
            scalarmult_ristretto255_base(&a[0], &a[1])
        }
        "ristretto255_scalar_reduce" => {
            let a = fill(args, &[Value::Null, Value::Bool(false)]);
            ristretto255_scalar_reduce(&a[0], &a[1])
        }
        "runtime_speed_test" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            runtime_speed_test(&a[0], &a[1])
        }
        "sub" => {
            let mut a = fill(args, &[Value::Null, Value::Null]);
            let (first, rest) = a.split_at_mut(1);
            let r = sub(&mut first[0], &rest[0]);
            *args = a;
            r
        }
        "version_string" => version_string(),
        "use_fallback" => {
            let a = fill(args, &[Value::String(Vec::new())]);
            use_fallback(&a[0])
        }
        "useNewSodiumAPI" => useNewSodiumAPI(),
        other => Err(SodiumError::runtime(format!(
            "unknown Compat method: {other}"
        ))),
    }
}

pub fn base642bin(encoded: &Value, variant: &Value, ignore: &Value) -> Result<Ret, SodiumError> {
    let encoded = ds(encoded, 1)?;
    let encoded = if php_empty_value(ignore) {
        encoded
    } else {
        str_replace(&ignore.to_string_bytes(), &encoded)
    };
    let wrap = |r: Result<Vec<u8>, SodiumError>| -> Result<Ret, SodiumError> {
        match r {
            Ok(v) => Ok(Ret::from(v)),
            Err(e) if e.class == "SodiumException" => Err(e),
            Err(_) => Err(SodiumError::sodium("invalid base64 string")),
        }
    };
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_ORIGINAL)) {
        return wrap(Base64Variant::Original.decode_bytes(&encoded, true));
    }
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_ORIGINAL_NO_PADDING)) {
        return wrap(Base64Variant::Original.decode_no_padding_bytes(&encoded));
    }
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_URLSAFE)) {
        return wrap(Base64Variant::UrlSafe.decode_bytes(&encoded, true));
    }
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_URLSAFE_NO_PADDING)) {
        return wrap(Base64Variant::UrlSafe.decode_no_padding_bytes(&encoded));
    }
    Err(SodiumError::sodium("invalid base64 variant identifier"))
}

pub fn bin2base64(decoded: &Value, variant: &Value) -> Result<Ret, SodiumError> {
    let decoded = ds(decoded, 1)?;
    if decoded.is_empty() {
        return Ok(Ret::from(Vec::<u8>::new()));
    }
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_ORIGINAL)) {
        return Ok(Ret::from(
            Base64Variant::Original.do_encode_bytes(&decoded, true),
        ));
    }
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_ORIGINAL_NO_PADDING)) {
        return Ok(Ret::from(
            Base64Variant::Original.do_encode_bytes(&decoded, false),
        ));
    }
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_URLSAFE)) {
        return Ok(Ret::from(
            Base64Variant::UrlSafe.do_encode_bytes(&decoded, true),
        ));
    }
    if variant.loose_eq(&Value::Int(BASE64_VARIANT_URLSAFE_NO_PADDING)) {
        return Ok(Ret::from(
            Base64Variant::UrlSafe.do_encode_bytes(&decoded, false),
        ));
    }
    Err(SodiumError::sodium("invalid base64 variant identifier"))
}

pub fn crypto_aead_aegis128l_decrypt(
    ciphertext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let assocData = ds(assocData, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_AEGIS128L_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_AEGIS128L_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_AEGIS128L_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_AEGIS128L_KEYBYTES long",
        ));
    }
    let ct_length = ciphertext.len() as i64;
    if ct_length < CRYPTO_AEAD_AEGIS128L_ABYTES {
        return Err(SodiumError::sodium(
            "Message must be at least CRYPTO_AEAD_AEGIS128L_ABYTES long",
        ));
    }
    let ct = util::substr_bytes(
        &ciphertext,
        0,
        Some(ct_length - CRYPTO_AEAD_AEGIS128L_ABYTES),
    );
    let tag = util::substr_bytes(
        &ciphertext,
        ct_length - CRYPTO_AEAD_AEGIS128L_ABYTES,
        Some(CRYPTO_AEAD_AEGIS128L_ABYTES),
    );
    Ok(Ret::from(aegis::decrypt_128l(
        &ct, &tag, &assocData, &key, &nonce,
    )?))
}

pub fn crypto_aead_aegis128l_encrypt(
    plaintext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let assocData = ds(assocData, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_AEGIS128L_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_AEGIS128L_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_AEGIS128L_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_AEGIS128L_KEYBYTES long",
        ));
    }
    let (ct, tag) = aegis::encrypt_128l(&plaintext, &assocData, &key, &nonce)?;
    Ok(Ret::from([ct, tag].concat()))
}

pub fn crypto_aead_aegis128l_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_AEAD_AEGIS128L_KEYBYTES)?))
}

pub fn crypto_aead_aegis256_decrypt(
    ciphertext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let assocData = ds(assocData, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_AEGIS256_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_AEGIS256_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_AEGIS256_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_AEGIS256_KEYBYTES long",
        ));
    }
    let ct_length = ciphertext.len() as i64;
    if ct_length < CRYPTO_AEAD_AEGIS256_ABYTES {
        return Err(SodiumError::sodium(
            "Message must be at least CRYPTO_AEAD_AEGIS256_ABYTES long",
        ));
    }
    let ct = util::substr_bytes(
        &ciphertext,
        0,
        Some(ct_length - CRYPTO_AEAD_AEGIS256_ABYTES),
    );
    let tag = util::substr_bytes(
        &ciphertext,
        ct_length - CRYPTO_AEAD_AEGIS256_ABYTES,
        Some(CRYPTO_AEAD_AEGIS256_ABYTES),
    );
    Ok(Ret::from(aegis::decrypt_256(
        &ct, &tag, &assocData, &key, &nonce,
    )?))
}

pub fn crypto_aead_aegis256_encrypt(
    plaintext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let assocData = ds(assocData, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_AEGIS256_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_AEGIS256_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_AEGIS256_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_AEGIS256_KEYBYTES long",
        ));
    }
    let (ct, tag) = aegis::encrypt_256(&plaintext, &assocData, &key, &nonce)?;
    Ok(Ret::from([ct, tag].concat()))
}

pub fn crypto_aead_aegis256_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_AEAD_AEGIS256_KEYBYTES)?))
}

pub fn crypto_aead_aes256gcm_is_available() -> Result<Ret, SodiumError> {
    Ok(Ret::Bool(true))
}

pub fn crypto_aead_aes256gcm_decrypt(
    ciphertext: &Value,
    assoc_data: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let assoc_data = ds(assoc_data, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_AES256GCM_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_AES256GCM_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_AES256GCM_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_AES256GCM_KEYBYTES long",
        ));
    }
    if (ciphertext.len() as i64) < CRYPTO_AEAD_AES256GCM_ABYTES {
        return Err(SodiumError::sodium(
            "Message must be at least CRYPTO_AEAD_AES256GCM_ABYTES long",
        ));
    }
    match super::aes::aes256_gcm_decrypt(&ciphertext, &assoc_data, &nonce, &key)? {
        Some(pt) => Ok(Ret::Bytes(pt)),
        None => Ok(Ret::Bool(false)),
    }
}

pub fn crypto_aead_aes256gcm_encrypt(
    plaintext: &Value,
    assoc_data: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let assoc_data = ds(assoc_data, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_AES256GCM_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_AES256GCM_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_AES256GCM_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_AES256GCM_KEYBYTES long",
        ));
    }
    super::aes::aes256_gcm_encrypt(&plaintext, &assoc_data, &nonce, &key).map(Ret::Bytes)
}

pub fn crypto_aead_aes256gcm_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_AEAD_AES256GCM_KEYBYTES)?))
}

pub fn crypto_aead_chacha20poly1305_decrypt(
    ciphertext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let assocData = ds(assocData, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_CHACHA20POLY1305_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_CHACHA20POLY1305_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES long",
        ));
    }
    if (ciphertext.len() as i64) < CRYPTO_AEAD_CHACHA20POLY1305_ABYTES {
        return Err(SodiumError::sodium(
            "Message must be at least CRYPTO_AEAD_CHACHA20POLY1305_ABYTES long",
        ));
    }
    Ok(Ret::from(crypto::aead_chacha20poly1305_decrypt(
        &ciphertext,
        &assocData,
        &nonce,
        &key,
    )?))
}

pub fn crypto_aead_chacha20poly1305_encrypt(
    plaintext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let assocData = ds(assocData, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_CHACHA20POLY1305_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_CHACHA20POLY1305_IETF_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_CHACHA20POLY1305_IETF_KEYBYTES long",
        ));
    }
    Ok(Ret::from(crypto::aead_chacha20poly1305_encrypt(
        &plaintext, &assocData, &nonce, &key,
    )?))
}

pub fn crypto_aead_chacha20poly1305_ietf_decrypt(
    ciphertext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let assocData = ds(assocData, 2)?;
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_AEAD_CHACHA20POLY1305_IETF_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_CHACHA20POLY1305_IETF_NPUBBYTES long",
        ));
    }
    if (key.len() as i64) != CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_CHACHA20POLY1305_IETF_KEYBYTES long",
        ));
    }
    if (ciphertext.len() as i64) < CRYPTO_AEAD_CHACHA20POLY1305_ABYTES {
        return Err(SodiumError::sodium(
            "Message must be at least CRYPTO_AEAD_CHACHA20POLY1305_IETF_ABYTES long",
        ));
    }
    Ok(Ret::from(crypto::aead_chacha20poly1305_ietf_decrypt(
        &ciphertext,
        &assocData,
        &nonce,
        &key,
    )?))
}

pub fn crypto_aead_chacha20poly1305_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(
        CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES,
    )?))
}

pub fn crypto_aead_chacha20poly1305_ietf_encrypt(
    plaintext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let assocData = if assocData.is_null() {
        None
    } else {
        Some(ds(assocData, 2)?)
    };
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if nonce.len() as i64 != CRYPTO_AEAD_CHACHA20POLY1305_IETF_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_CHACHA20POLY1305_IETF_NPUBBYTES long",
        ));
    }
    if key.len() as i64 != CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_CHACHA20POLY1305_KEYBYTES long",
        ));
    }
    // PHP hands `null` on to `Util::strlen`, which rejects it.
    let Some(assocData) = assocData else {
        return Err(SodiumError::type_error("String expected"));
    };
    Ok(Ret::from(crypto::aead_chacha20poly1305_ietf_encrypt(
        &plaintext, &assocData, &nonce, &key,
    )?))
}

pub fn crypto_aead_chacha20poly1305_ietf_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(
        CRYPTO_AEAD_CHACHA20POLY1305_IETF_KEYBYTES,
    )?))
}

pub fn crypto_aead_xchacha20poly1305_ietf_decrypt(
    ciphertext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
    dontFallback: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let assocData = if assocData.is_null() {
        Vec::new()
    } else {
        ds(assocData, 2)?
    };
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if nonce.len() as i64 != CRYPTO_AEAD_XCHACHA20POLY1305_IETF_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_XCHACHA20POLY1305_IETF_NPUBBYTES long",
        ));
    }
    if key.len() as i64 != CRYPTO_AEAD_XCHACHA20POLY1305_IETF_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_XCHACHA20POLY1305_IETF_KEYBYTES long",
        ));
    }
    if (ciphertext.len() as i64) < CRYPTO_AEAD_XCHACHA20POLY1305_IETF_ABYTES {
        return Err(SodiumError::sodium(
            "Message must be at least CRYPTO_AEAD_XCHACHA20POLY1305_IETF_ABYTES long",
        ));
    }
    Ok(Ret::from(crypto::aead_xchacha20poly1305_ietf_decrypt(
        &ciphertext,
        &assocData,
        &nonce,
        &key,
    )?))
}

pub fn crypto_aead_xchacha20poly1305_ietf_encrypt(
    plaintext: &Value,
    assocData: &Value,
    nonce: &Value,
    key: &Value,
    dontFallback: &Value,
) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let assocData = if assocData.is_null() {
        Vec::new()
    } else {
        ds(assocData, 2)?
    };
    let nonce = ds(nonce, 3)?;
    let key = ds(key, 4)?;
    if nonce.len() as i64 != CRYPTO_AEAD_XCHACHA20POLY1305_IETF_NPUBBYTES {
        return Err(SodiumError::sodium(
            "Nonce must be CRYPTO_AEAD_XCHACHA20POLY1305_NPUBBYTES long",
        ));
    }
    if key.len() as i64 != CRYPTO_AEAD_XCHACHA20POLY1305_IETF_KEYBYTES {
        return Err(SodiumError::sodium(
            "Key must be CRYPTO_AEAD_XCHACHA20POLY1305_KEYBYTES long",
        ));
    }
    Ok(Ret::from(crypto::aead_xchacha20poly1305_ietf_encrypt(
        &plaintext, &assocData, &nonce, &key,
    )?))
}

pub fn crypto_aead_xchacha20poly1305_ietf_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(
        CRYPTO_AEAD_XCHACHA20POLY1305_IETF_KEYBYTES,
    )?))
}

pub fn crypto_auth(message: &Value, key: &Value) -> Result<Ret, SodiumError> {
    let message = ds(message, 1)?;
    let key = ds(key, 2)?;
    if (key.len() as i64) != CRYPTO_AUTH_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_AUTH_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::auth(&message, &key)?))
}

pub fn crypto_auth_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_AUTH_KEYBYTES)?))
}

pub fn crypto_auth_verify(mac: &Value, message: &Value, key: &Value) -> Result<Ret, SodiumError> {
    let mac = ds(mac, 1)?;
    let message = ds(message, 2)?;
    let key = ds(key, 3)?;
    if (mac.len() as i64) != CRYPTO_AUTH_BYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_AUTH_BYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_AUTH_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_AUTH_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::auth_verify(&mac, &message, &key)?))
}

pub fn crypto_box(plaintext: &Value, nonce: &Value, keypair: &Value) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let nonce = ds(nonce, 2)?;
    let keypair = ds(keypair, 3)?;
    if (nonce.len() as i64) != CRYPTO_BOX_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_BOX_NONCEBYTES long.",
        ));
    }
    if (keypair.len() as i64) != CRYPTO_BOX_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_BOX_KEYPAIRBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::box_(&plaintext, &nonce, &keypair)?))
}

pub fn crypto_box_seal(plaintext: &Value, publicKey: &Value) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let publicKey = ds(publicKey, 2)?;
    if (publicKey.len() as i64) != CRYPTO_BOX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_BOX_PUBLICKEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::box_seal(&plaintext, &publicKey)?))
}

pub fn crypto_box_seal_open(ciphertext: &Value, keypair: &Value) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let keypair = ds(keypair, 2)?;
    if (keypair.len() as i64) != CRYPTO_BOX_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_BOX_KEYPAIRBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::box_seal_open(&ciphertext, &keypair)?))
}

pub fn crypto_box_keypair() -> Result<Ret, SodiumError> {
    Ok(Ret::from(crypto::box_keypair()?))
}

pub fn crypto_box_keypair_from_secretkey_and_publickey(
    secretKey: &Value,
    publicKey: &Value,
) -> Result<Ret, SodiumError> {
    let secretKey = ds(secretKey, 1)?;
    let publicKey = ds(publicKey, 2)?;
    if (secretKey.len() as i64) != CRYPTO_BOX_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_BOX_SECRETKEYBYTES long.",
        ));
    }
    if (publicKey.len() as i64) != CRYPTO_BOX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_BOX_PUBLICKEYBYTES long.",
        ));
    }
    Ok(Ret::from(Ok::<_, SodiumError>(
        crypto::box_keypair_from_secretkey_and_publickey(&secretKey, &publicKey),
    )?))
}

pub fn crypto_box_open(
    ciphertext: &Value,
    nonce: &Value,
    keypair: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let nonce = ds(nonce, 2)?;
    let keypair = ds(keypair, 3)?;
    if (ciphertext.len() as i64) < CRYPTO_BOX_MACBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be at least CRYPTO_BOX_MACBYTES long.",
        ));
    }
    if (nonce.len() as i64) != CRYPTO_BOX_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_BOX_NONCEBYTES long.",
        ));
    }
    if (keypair.len() as i64) != CRYPTO_BOX_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_BOX_KEYPAIRBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::box_open(&ciphertext, &nonce, &keypair)?))
}

pub fn crypto_box_publickey(keypair: &Value) -> Result<Ret, SodiumError> {
    let keypair = ds(keypair, 1)?;
    if (keypair.len() as i64) != CRYPTO_BOX_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_BOX_KEYPAIRBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::box_publickey(&keypair)?))
}

pub fn crypto_box_publickey_from_secretkey(secretKey: &Value) -> Result<Ret, SodiumError> {
    let secretKey = ds(secretKey, 1)?;
    if (secretKey.len() as i64) != CRYPTO_BOX_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_BOX_SECRETKEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::box_publickey_from_secretkey(&secretKey)?))
}

pub fn crypto_box_secretkey(keypair: &Value) -> Result<Ret, SodiumError> {
    let keypair = ds(keypair, 1)?;
    if (keypair.len() as i64) != CRYPTO_BOX_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_BOX_KEYPAIRBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::box_secretkey(&keypair)?))
}

pub fn crypto_box_seed_keypair(seed: &Value) -> Result<Ret, SodiumError> {
    let seed = ds(seed, 1)?;
    Ok(Ret::from(crypto::box_seed_keypair(&seed)?))
}

pub fn crypto_generichash(
    message: &Value,
    key: &Value,
    length: &Value,
) -> Result<Ret, SodiumError> {
    let message = ds(message, 1)?;
    let key = if key.is_null() {
        Vec::new()
    } else {
        ds(key, 2)?
    };
    let length = di(length, 3)?;
    if !php_empty(&key) {
        if (key.len() as i64) < CRYPTO_GENERICHASH_KEYBYTES_MIN {
            return Err(SodiumError::sodium(
                "Unsupported key size. Must be at least CRYPTO_GENERICHASH_KEYBYTES_MIN bytes long.",
            ));
        }
        if (key.len() as i64) > CRYPTO_GENERICHASH_KEYBYTES_MAX {
            return Err(SodiumError::sodium(
                "Unsupported key size. Must be at most CRYPTO_GENERICHASH_KEYBYTES_MAX bytes long.",
            ));
        }
    }
    Ok(Ret::from(crypto::generichash(&message, &key, length)?))
}

pub fn crypto_generichash_init(key: &Value, length: &Value) -> Result<Ret, SodiumError> {
    let key = if key.is_null() {
        Vec::new()
    } else {
        ds(key, 1)?
    };
    let length = di(length, 2)?;
    if !php_empty(&key) {
        if (key.len() as i64) < CRYPTO_GENERICHASH_KEYBYTES_MIN {
            return Err(SodiumError::sodium(
                "Unsupported key size. Must be at least CRYPTO_GENERICHASH_KEYBYTES_MIN bytes long.",
            ));
        }
        if (key.len() as i64) > CRYPTO_GENERICHASH_KEYBYTES_MAX {
            return Err(SodiumError::sodium(
                "Unsupported key size. Must be at most CRYPTO_GENERICHASH_KEYBYTES_MAX bytes long.",
            ));
        }
    }
    Ok(Ret::from(crypto::generichash_init(&key, length)?))
}

pub fn crypto_generichash_init_salt_personal(
    key: &Value,
    length: &Value,
    salt: &Value,
    personal: &Value,
) -> Result<Ret, SodiumError> {
    let key = if key.is_null() {
        Vec::new()
    } else {
        ds(key, 1)?
    };
    let length = di(length, 2)?;
    let salt = ds(salt, 3)?;
    let personal = ds(personal, 4)?;
    let salt = str_pad_right(&salt, 16);
    let personal = str_pad_right(&personal, 16);
    if !php_empty(&key) && (key.len() as i64) > CRYPTO_GENERICHASH_KEYBYTES_MAX {
        return Err(SodiumError::sodium(
            "Unsupported key size. Must be at most CRYPTO_GENERICHASH_KEYBYTES_MAX bytes long.",
        ));
    }
    Ok(Ret::from(crypto::generichash_init_salt_personal(
        &key, length, &salt, &personal,
    )?))
}

pub fn crypto_generichash_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_GENERICHASH_KEYBYTES)?))
}

pub fn crypto_kdf_derive_from_key(
    subkey_len: &Value,
    subkey_id: &Value,
    context: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let subkey_len = di(subkey_len, 1)?;
    let subkey_id = di(subkey_id, 2)?;
    let context = ds(context, 3)?;
    let key = ds(key, 4)?;
    if subkey_len < CRYPTO_KDF_BYTES_MIN {
        return Err(SodiumError::sodium(
            "subkey cannot be smaller than SODIUM_CRYPTO_KDF_BYTES_MIN",
        ));
    }
    if subkey_len > CRYPTO_KDF_BYTES_MAX {
        return Err(SodiumError::sodium(
            "subkey cannot be larger than SODIUM_CRYPTO_KDF_BYTES_MAX",
        ));
    }
    if subkey_id < 0 {
        return Err(SodiumError::sodium("subkey_id cannot be negative"));
    }
    if (context.len() as i64) != CRYPTO_KDF_CONTEXTBYTES {
        return Err(SodiumError::sodium(
            "context should be SODIUM_CRYPTO_KDF_CONTEXTBYTES bytes",
        ));
    }
    if (key.len() as i64) != CRYPTO_KDF_KEYBYTES {
        return Err(SodiumError::sodium(
            "key should be SODIUM_CRYPTO_KDF_KEYBYTES bytes",
        ));
    }
    let salt = util::store64_le_bytes(subkey_id);
    let state = ds_of(&crypto_generichash_init_salt_personal(
        &Value::String(key),
        &Value::Int(subkey_len),
        &Value::String(salt.to_vec()),
        &Value::String(context),
    )?);
    let mut state = Value::String(state);
    crypto_generichash_final(&mut state, &Value::Int(subkey_len))
}

pub fn crypto_kdf_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_KDF_KEYBYTES)?))
}

pub fn crypto_kx(
    my_secret: &Value,
    their_public: &Value,
    client_public: &Value,
    server_public: &Value,
    dontFallback: &Value,
) -> Result<Ret, SodiumError> {
    let my_secret = ds(my_secret, 1)?;
    let their_public = ds(their_public, 2)?;
    let client_public = ds(client_public, 3)?;
    let server_public = ds(server_public, 4)?;
    if (my_secret.len() as i64) != CRYPTO_BOX_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_BOX_SECRETKEYBYTES long.",
        ));
    }
    if (their_public.len() as i64) != CRYPTO_BOX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_BOX_PUBLICKEYBYTES long.",
        ));
    }
    if (client_public.len() as i64) != CRYPTO_BOX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_BOX_PUBLICKEYBYTES long.",
        ));
    }
    if (server_public.len() as i64) != CRYPTO_BOX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 4 must be CRYPTO_BOX_PUBLICKEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::key_exchange(
        &my_secret,
        &their_public,
        &client_public,
        &server_public,
    )?))
}

pub fn crypto_kx_seed_keypair(seed: &Value) -> Result<Ret, SodiumError> {
    let seed = ds(seed, 1)?;
    if (seed.len() as i64) != CRYPTO_KX_SEEDBYTES {
        return Err(SodiumError::sodium(
            "seed must be SODIUM_CRYPTO_KX_SEEDBYTES bytes",
        ));
    }
    let sk = ds_of(&crypto_generichash(
        &Value::String(seed),
        &Value::String(Vec::new()),
        &Value::Int(CRYPTO_KX_SECRETKEYBYTES),
    )?);
    let pk = ds_of(&crypto_scalarmult_base(&Value::String(sk.clone()))?);
    Ok(Ret::from([sk, pk].concat()))
}

pub fn crypto_kx_keypair() -> Result<Ret, SodiumError> {
    let sk = ds_of(&randombytes_buf(&Value::Int(CRYPTO_KX_SECRETKEYBYTES))?);
    let pk = ds_of(&crypto_scalarmult_base(&Value::String(sk.clone()))?);
    Ok(Ret::from([sk, pk].concat()))
}

pub fn crypto_kx_client_session_keys(
    keypair: &Value,
    serverPublicKey: &Value,
) -> Result<Ret, SodiumError> {
    let keypair = ds(keypair, 1)?;
    let serverPublicKey = ds(serverPublicKey, 2)?;
    if (keypair.len() as i64) != CRYPTO_KX_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "keypair should be SODIUM_CRYPTO_KX_KEYPAIRBYTES bytes",
        ));
    }
    if (serverPublicKey.len() as i64) != CRYPTO_KX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "public keys must be SODIUM_CRYPTO_KX_PUBLICKEYBYTES bytes",
        ));
    }
    let sk = util::substr_bytes(&keypair, 0, Some(CRYPTO_KX_SECRETKEYBYTES));
    let pk = util::substr_bytes(
        &keypair,
        CRYPTO_KX_SECRETKEYBYTES,
        Some(CRYPTO_KX_PUBLICKEYBYTES),
    );
    let mut h = Value::String(ds_of(&crypto_generichash_init(
        &Value::Null,
        &Value::Int(CRYPTO_KX_SESSIONKEYBYTES * 2),
    )?));
    let shared = ds_of(&crypto_scalarmult(
        &Value::String(sk),
        &Value::String(serverPublicKey.clone()),
    )?);
    h_update(&mut h, &shared)?;
    h_update(&mut h, &pk)?;
    h_update(&mut h, &serverPublicKey)?;
    let session_keys = ds_of(&crypto_generichash_final(
        &mut h,
        &Value::Int(CRYPTO_KX_SESSIONKEYBYTES * 2),
    )?);
    Ok(Ret::List(vec![
        Ret::from(util::substr_bytes(
            &session_keys,
            0,
            Some(CRYPTO_KX_SESSIONKEYBYTES),
        )),
        Ret::from(util::substr_bytes(
            &session_keys,
            CRYPTO_KX_SESSIONKEYBYTES,
            Some(CRYPTO_KX_SESSIONKEYBYTES),
        )),
    ]))
}

pub fn crypto_kx_server_session_keys(
    keypair: &Value,
    clientPublicKey: &Value,
) -> Result<Ret, SodiumError> {
    let keypair = ds(keypair, 1)?;
    let clientPublicKey = ds(clientPublicKey, 2)?;
    if (keypair.len() as i64) != CRYPTO_KX_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "keypair should be SODIUM_CRYPTO_KX_KEYPAIRBYTES bytes",
        ));
    }
    if (clientPublicKey.len() as i64) != CRYPTO_KX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "public keys must be SODIUM_CRYPTO_KX_PUBLICKEYBYTES bytes",
        ));
    }
    let sk = util::substr_bytes(&keypair, 0, Some(CRYPTO_KX_SECRETKEYBYTES));
    let pk = util::substr_bytes(
        &keypair,
        CRYPTO_KX_SECRETKEYBYTES,
        Some(CRYPTO_KX_PUBLICKEYBYTES),
    );
    let mut h = Value::String(ds_of(&crypto_generichash_init(
        &Value::Null,
        &Value::Int(CRYPTO_KX_SESSIONKEYBYTES * 2),
    )?));
    let shared = ds_of(&crypto_scalarmult(
        &Value::String(sk),
        &Value::String(clientPublicKey.clone()),
    )?);
    h_update(&mut h, &shared)?;
    h_update(&mut h, &clientPublicKey)?;
    h_update(&mut h, &pk)?;
    let session_keys = ds_of(&crypto_generichash_final(
        &mut h,
        &Value::Int(CRYPTO_KX_SESSIONKEYBYTES * 2),
    )?);
    Ok(Ret::List(vec![
        Ret::from(util::substr_bytes(
            &session_keys,
            CRYPTO_KX_SESSIONKEYBYTES,
            Some(CRYPTO_KX_SESSIONKEYBYTES),
        )),
        Ret::from(util::substr_bytes(
            &session_keys,
            0,
            Some(CRYPTO_KX_SESSIONKEYBYTES),
        )),
    ]))
}

pub fn crypto_pwhash(
    outlen: &Value,
    passwd: &Value,
    salt: &Value,
    opslimit: &Value,
    memlimit: &Value,
    alg: &Value,
) -> Result<Ret, SodiumError> {
    let outlen = di(outlen, 1)?;
    let passwd = ds(passwd, 2)?;
    let salt = ds(salt, 3)?;
    let opslimit = di(opslimit, 4)?;
    let memlimit = di(memlimit, 5)?;
    Err(SodiumError::sodium(
        "This is not implemented, as it is not possible to implement Argon2i with acceptable performance in pure-PHP",
    ))
}

pub fn crypto_pwhash_is_available() -> Result<Ret, SodiumError> {
    Ok(Ret::Bool(false))
}

pub fn crypto_pwhash_str(
    passwd: &Value,
    opslimit: &Value,
    memlimit: &Value,
) -> Result<Ret, SodiumError> {
    let passwd = ds(passwd, 1)?;
    let opslimit = di(opslimit, 2)?;
    let memlimit = di(memlimit, 3)?;
    Err(SodiumError::sodium(
        "This is not implemented, as it is not possible to implement Argon2i with acceptable performance in pure-PHP",
    ))
}

pub fn crypto_pwhash_str_needs_rehash(
    hash: &Value,
    opslimit: &Value,
    memlimit: &Value,
) -> Result<Ret, SodiumError> {
    let hash = ds(hash, 1)?;
    let opslimit = di(opslimit, 2)?;
    let memlimit = di(memlimit, 3)?;
    let pieces: Vec<&[u8]> = hash.split(|&b| b == b'$').collect();
    let prefix = pieces
        .iter()
        .take(4)
        .copied()
        .collect::<Vec<_>>()
        .join(&b'$');
    let ops = opslimit;
    let mem = memlimit >> 10;
    let mut encoded = CRYPTO_PWHASH_STRPREFIX.as_bytes().to_vec();
    encoded.extend_from_slice(format!("v=19$m={mem},t={ops},p=1").as_bytes());
    Ok(Ret::Bool(!util::hash_equals_bytes(&encoded, &prefix)))
}

pub fn crypto_pwhash_str_verify(passwd: &Value, hash: &Value) -> Result<Ret, SodiumError> {
    let passwd = ds(passwd, 1)?;
    let hash = ds(hash, 2)?;
    Err(SodiumError::sodium(
        "This is not implemented, as it is not possible to implement Argon2i with acceptable performance in pure-PHP",
    ))
}

pub fn crypto_pwhash_scryptsalsa208sha256(
    outlen: &Value,
    passwd: &Value,
    salt: &Value,
    opslimit: &Value,
    memlimit: &Value,
) -> Result<Ret, SodiumError> {
    let outlen = di(outlen, 1)?;
    let passwd = ds(passwd, 2)?;
    let salt = ds(salt, 3)?;
    let opslimit = di(opslimit, 4)?;
    let memlimit = di(memlimit, 5)?;
    Err(SodiumError::sodium(
        "This is not implemented, as it is not possible to implement Scrypt with acceptable performance in pure-PHP",
    ))
}

pub fn crypto_pwhash_scryptsalsa208sha256_is_available() -> Result<Ret, SodiumError> {
    Ok(Ret::Bool(false))
}

pub fn crypto_pwhash_scryptsalsa208sha256_str(
    passwd: &Value,
    opslimit: &Value,
    memlimit: &Value,
) -> Result<Ret, SodiumError> {
    let passwd = ds(passwd, 1)?;
    let opslimit = di(opslimit, 2)?;
    let memlimit = di(memlimit, 3)?;
    Err(SodiumError::sodium(
        "This is not implemented, as it is not possible to implement Scrypt with acceptable performance in pure-PHP",
    ))
}

pub fn crypto_pwhash_scryptsalsa208sha256_str_verify(
    passwd: &Value,
    hash: &Value,
) -> Result<Ret, SodiumError> {
    let passwd = ds(passwd, 1)?;
    let hash = ds(hash, 2)?;
    Err(SodiumError::sodium(
        "This is not implemented, as it is not possible to implement Scrypt with acceptable performance in pure-PHP",
    ))
}

pub fn crypto_secretbox(plaintext: &Value, nonce: &Value, key: &Value) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if (nonce.len() as i64) != CRYPTO_SECRETBOX_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_SECRETBOX_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SECRETBOX_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::secretbox(&plaintext, &nonce, &key)?))
}

pub fn crypto_secretbox_open(
    ciphertext: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if (nonce.len() as i64) != CRYPTO_SECRETBOX_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_SECRETBOX_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SECRETBOX_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::secretbox_open(
        &ciphertext,
        &nonce,
        &key,
    )?))
}

pub fn crypto_secretbox_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_SECRETBOX_KEYBYTES)?))
}

pub fn crypto_secretbox_xchacha20poly1305(
    plaintext: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let plaintext = ds(plaintext, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if (nonce.len() as i64) != CRYPTO_SECRETBOX_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_SECRETBOX_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SECRETBOX_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::secretbox_xchacha20poly1305(
        &plaintext, &nonce, &key,
    )?))
}

pub fn crypto_secretbox_xchacha20poly1305_open(
    ciphertext: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let ciphertext = ds(ciphertext, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if (nonce.len() as i64) != CRYPTO_SECRETBOX_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_SECRETBOX_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SECRETBOX_KEYBYTES long.",
        ));
    }
    if (ciphertext.len() as i64) < CRYPTO_SECRETBOX_MACBYTES {
        return Err(SodiumError::sodium(
            "Ciphertext must be at least CRYPTO_SECRETBOX_MACBYTES long",
        ));
    }
    Ok(Ret::from(crypto::secretbox_xchacha20poly1305_open(
        &ciphertext,
        &nonce,
        &key,
    )?))
}

pub fn crypto_secretstream_xchacha20poly1305_init_pull(
    header: &Value,
    key: &Value,
) -> Result<Ret, SodiumError> {
    let header = ds_raw(header)?;
    let key = ds_raw(key)?;
    if (header.len() as i64) < CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_HEADERBYTES {
        return Err(SodiumError::sodium(
            "header size should be SODIUM_CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_HEADERBYTES bytes",
        ));
    }
    Ok(Ret::from(crypto::secretstream_xchacha20poly1305_init_pull(
        &key, &header,
    )?))
}

pub fn crypto_secretstream_xchacha20poly1305_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(
        CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_KEYBYTES,
    )?))
}

pub fn crypto_shorthash(message: &Value, key: &Value) -> Result<Ret, SodiumError> {
    let message = ds(message, 1)?;
    let key = ds(key, 2)?;
    if (key.len() as i64) != CRYPTO_SHORTHASH_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SHORTHASH_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(siphash::siphash24_bytes(&message, &key)?))
}

pub fn crypto_shorthash_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_SHORTHASH_KEYBYTES)?))
}

pub fn crypto_sign(message: &Value, secretKey: &Value) -> Result<Ret, SodiumError> {
    let message = ds(message, 1)?;
    let secretKey = ds(secretKey, 2)?;
    if (secretKey.len() as i64) != CRYPTO_SIGN_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SIGN_SECRETKEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::sign(&message, &secretKey)?))
}

pub fn crypto_sign_open(signedMessage: &Value, publicKey: &Value) -> Result<Ret, SodiumError> {
    let signedMessage = ds(signedMessage, 1)?;
    let publicKey = ds(publicKey, 2)?;
    if (signedMessage.len() as i64) < CRYPTO_SIGN_BYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be at least CRYPTO_SIGN_BYTES long.",
        ));
    }
    if (publicKey.len() as i64) != CRYPTO_SIGN_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SIGN_PUBLICKEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::sign_open(&signedMessage, &publicKey)?))
}

pub fn crypto_sign_keypair() -> Result<Ret, SodiumError> {
    Ok(Ret::from(ed25519::keypair()?))
}

pub fn crypto_sign_keypair_from_secretkey_and_publickey(
    sk: &Value,
    pk: &Value,
) -> Result<Ret, SodiumError> {
    let sk = ds(sk, 1)?;
    let pk = ds(pk, 1)?;
    if (sk.len() as i64) != CRYPTO_SIGN_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "secretkey should be SODIUM_CRYPTO_SIGN_SECRETKEYBYTES bytes",
        ));
    }
    if (pk.len() as i64) != CRYPTO_SIGN_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "publickey should be SODIUM_CRYPTO_SIGN_PUBLICKEYBYTES bytes",
        ));
    }
    Ok(Ret::from([sk, pk].concat()))
}

pub fn crypto_sign_seed_keypair(seed: &Value) -> Result<Ret, SodiumError> {
    let seed = ds(seed, 1)?;
    let (public_key, secret_key) = ed25519::seed_keypair(&seed)?;
    Ok(Ret::from([secret_key, public_key].concat()))
}

pub fn crypto_sign_publickey(keypair: &Value) -> Result<Ret, SodiumError> {
    let keypair = ds(keypair, 1)?;
    if (keypair.len() as i64) != CRYPTO_SIGN_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_SIGN_KEYPAIRBYTES long.",
        ));
    }
    Ok(Ret::from(ed25519::publickey(&keypair)?))
}

pub fn crypto_sign_publickey_from_secretkey(secretKey: &Value) -> Result<Ret, SodiumError> {
    let secretKey = ds(secretKey, 1)?;
    if (secretKey.len() as i64) != CRYPTO_SIGN_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_SIGN_SECRETKEYBYTES long.",
        ));
    }
    Ok(Ret::from(ed25519::publickey_from_secretkey(&secretKey)?))
}

pub fn crypto_sign_secretkey(keypair: &Value) -> Result<Ret, SodiumError> {
    let keypair = ds(keypair, 1)?;
    if (keypair.len() as i64) != CRYPTO_SIGN_KEYPAIRBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_SIGN_KEYPAIRBYTES long.",
        ));
    }
    Ok(Ret::from(ed25519::secretkey(&keypair)?))
}

pub fn crypto_sign_detached(message: &Value, secretKey: &Value) -> Result<Ret, SodiumError> {
    let message = ds(message, 1)?;
    let secretKey = ds(secretKey, 2)?;
    if (secretKey.len() as i64) != CRYPTO_SIGN_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SIGN_SECRETKEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::sign_detached(&message, &secretKey)?))
}

pub fn crypto_sign_verify_detached(
    signature: &Value,
    message: &Value,
    publicKey: &Value,
) -> Result<Ret, SodiumError> {
    let signature = ds(signature, 1)?;
    let message = ds(message, 2)?;
    let publicKey = ds(publicKey, 3)?;
    if (signature.len() as i64) != CRYPTO_SIGN_BYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_SIGN_BYTES long.",
        ));
    }
    if (publicKey.len() as i64) != CRYPTO_SIGN_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SIGN_PUBLICKEYBYTES long.",
        ));
    }
    Ok(Ret::from(crypto::sign_verify_detached(
        &signature, &message, &publicKey,
    )?))
}

pub fn crypto_sign_ed25519_pk_to_curve25519(pk: &Value) -> Result<Ret, SodiumError> {
    let pk = ds(pk, 1)?;
    if (pk.len() as i64) < CRYPTO_SIGN_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be at least CRYPTO_SIGN_PUBLICKEYBYTES long.",
        ));
    }
    Ok(Ret::from(ed25519::pk_to_curve25519(&pk)?))
}

pub fn crypto_sign_ed25519_sk_to_curve25519(sk: &Value) -> Result<Ret, SodiumError> {
    let sk = ds(sk, 1)?;
    if (sk.len() as i64) < CRYPTO_SIGN_SEEDBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be at least CRYPTO_SIGN_SEEDBYTES long.",
        ));
    }
    let mut h = sha512_bytes(&util::substr_bytes(&sk, 0, Some(32)));
    h[0] &= 248;
    h[31] = (h[31] & 127) | 64;
    Ok(Ret::from(util::substr_bytes(&h, 0, Some(32))))
}

pub fn crypto_stream(len: &Value, nonce: &Value, key: &Value) -> Result<Ret, SodiumError> {
    let len = di(len, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if (nonce.len() as i64) != CRYPTO_STREAM_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_STREAM_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_STREAM_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(salsa20::xsalsa20_bytes(len, &nonce, &key)?))
}

pub fn crypto_stream_xor(message: &Value, nonce: &Value, key: &Value) -> Result<Ret, SodiumError> {
    let message = ds(message, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if (nonce.len() as i64) != CRYPTO_STREAM_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_STREAM_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SECRETBOX_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(salsa20::xsalsa20_xor_bytes(
        &message, &nonce, &key,
    )?))
}

pub fn crypto_stream_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_STREAM_KEYBYTES)?))
}

pub fn crypto_stream_xchacha20(
    len: &Value,
    nonce: &Value,
    key: &Value,
    dontFallback: &Value,
) -> Result<Ret, SodiumError> {
    let len = di(len, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if (nonce.len() as i64) != CRYPTO_STREAM_XCHACHA20_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_XCHACHA20_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_STREAM_XCHACHA20_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_STREAM_XCHACHA20_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(chacha20::xchacha20_stream_bytes(
        len, &nonce, &key,
    )?))
}

pub fn crypto_stream_xchacha20_xor_ic(
    message: &Value,
    nonce: &Value,
    counter: &Value,
    key: &Value,
    dontFallback: &Value,
) -> Result<Ret, SodiumError> {
    let message = ds(message, 1)?;
    let nonce = ds(nonce, 2)?;
    let counter = di(counter, 3)?;
    let key = ds(key, 4)?;
    if (nonce.len() as i64) != CRYPTO_STREAM_XCHACHA20_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_XCHACHA20_NONCEBYTES long.",
        ));
    }
    if (key.len() as i64) != CRYPTO_STREAM_XCHACHA20_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SECRETBOX_XCHACHA20_KEYBYTES long.",
        ));
    }
    let ic = util::store64_le_bytes(counter);
    Ok(Ret::from(chacha20::xchacha20_stream_xor_ic_bytes(
        &message, &nonce, &key, &ic,
    )?))
}

pub fn crypto_stream_xchacha20_keygen() -> Result<Ret, SodiumError> {
    Ok(Ret::from(random_bytes(CRYPTO_STREAM_XCHACHA20_KEYBYTES)?))
}

pub fn is_zero(str: &Value) -> Result<Ret, SodiumError> {
    let s = ds_raw(str)?;
    Ok(Ret::Bool(ed25519::compat_is_zero(&s)?))
}

pub fn library_version_major() -> Result<Ret, SodiumError> {
    Ok(Ret::Int(LIBRARY_VERSION_MAJOR))
}

pub fn library_version_minor() -> Result<Ret, SodiumError> {
    Ok(Ret::Int(LIBRARY_VERSION_MINOR))
}

pub fn polyfill_is_fast() -> Result<Ret, SodiumError> {
    Ok(Ret::Bool(true))
}

pub fn randombytes_buf(numBytes: &Value) -> Result<Ret, SodiumError> {
    let num_bytes = match numBytes {
        Value::Int(i) => *i,
        other => match other.numeric_value() {
            Some(n) => n.to_int(),
            None => {
                return Err(SodiumError::type_error(format!(
                    "Argument 1 must be an integer, {} given.",
                    php_gettype_name(other)
                )));
            }
        },
    };
    if num_bytes < 0 {
        return Err(SodiumError::sodium(
            "Number of bytes must be a positive integer",
        ));
    }
    Ok(Ret::from(random_bytes(num_bytes)?))
}

pub fn randombytes_uniform(range: &Value) -> Result<Ret, SodiumError> {
    let range = match range {
        Value::Int(i) => *i,
        other => match other.numeric_value() {
            Some(n) => n.to_int(),
            None => {
                return Err(SodiumError::type_error(format!(
                    "Argument 1 must be an integer, {} given.",
                    php_gettype_name(other)
                )));
            }
        },
    };
    Ok(Ret::Int(random_int(0, range - 1)?))
}

pub fn randombytes_random16() -> Result<Ret, SodiumError> {
    Ok(Ret::Int(random_int(0, 65535)?))
}

pub fn ristretto255_is_valid_point(p: &Value, dontFallback: &Value) -> Result<Ret, SodiumError> {
    let p = ds_raw(p)?;
    match ristretto255::ristretto255_frombytes(&p, false) {
        Ok((_, res)) => Ok(Ret::Bool(
            res == 0 && ristretto255::ristretto255_point_is_canonical(&p)? == 1,
        )),
        Err(e) if e.class == "SodiumException" && e.message == "S is not canonical" => {
            Ok(Ret::Bool(false))
        }
        Err(e) => Err(e),
    }
}

pub fn runtime_speed_test(iterations: &Value, maxTimeout: &Value) -> Result<Ret, SodiumError> {
    Ok(Ret::Bool(true))
}

pub fn version_string() -> Result<Ret, SodiumError> {
    Ok(Ret::from(VERSION_STRING.as_bytes().to_vec()))
}

pub fn use_fallback(sodium_func_name: &Value) -> Result<Ret, SodiumError> {
    Ok(Ret::Bool(false))
}

pub fn useNewSodiumAPI() -> Result<Ret, SodiumError> {
    Ok(Ret::Bool(false))
}

// ---- hand-written methods (by-reference parameters, Util wrappers, constant-time padding) ----

/// `add(&$val, $addv)`
pub fn add(val: &mut Value, addv: &Value) -> Result<Ret, SodiumError> {
    let val_len = util::strlen(val)?;
    let addv_len = util::strlen(addv)?;
    if val_len != addv_len {
        return Err(SodiumError::sodium("values must have the same length"));
    }
    let a = ds_raw(val)?;
    let b = ds_raw(addv)?;
    *val = Value::String(ed25519::compat_add(&a, &b)?);
    Ok(Ret::Null)
}

/// `sub(&$val, $addv)`
pub fn sub(val: &mut Value, addv: &Value) -> Result<Ret, SodiumError> {
    let val_len = util::strlen(val)?;
    let addv_len = util::strlen(addv)?;
    if val_len != addv_len {
        return Err(SodiumError::sodium("values must have the same length"));
    }
    let a = ds_raw(val)?;
    let b = ds_raw(addv)?;
    *val = Value::String(ed25519::compat_sub(&a, &b)?);
    Ok(Ret::Null)
}

/// `increment(&$var)`
pub fn increment(var: &mut Value) -> Result<Ret, SodiumError> {
    let bytes = ds(var, 1)?;
    *var = Value::String(ed25519::compat_increment(&bytes)?);
    Ok(Ret::Null)
}

/// `memzero(&$var)`: always throws in the pure-PHP implementation.
pub fn memzero(var: &mut Value) -> Result<Ret, SodiumError> {
    let _ = ds(var, 1)?;
    Err(SodiumError::sodium(
        "This is not implemented in sodium_compat, as it is not possible to securely wipe memory from PHP. To fix this error, make sure libsodium is installed and the PHP extension is enabled.",
    ))
}

/// `crypto_generichash_final(&$ctx, $length)`
pub fn crypto_generichash_final(ctx: &mut Value, length: &Value) -> Result<Ret, SodiumError> {
    let ctx_bytes = ds(ctx, 1)?;
    let length = di(length, 2)?;
    if length < 1 {
        return Ok(Ret::from(Vec::<u8>::new()));
    }
    let result = crypto::generichash_final(&Value::String(ctx_bytes), length)?;
    Ok(Ret::from(result))
}

/// `crypto_generichash_update(&$ctx, $message)`
pub fn crypto_generichash_update(ctx: &mut Value, message: &Value) -> Result<Ret, SodiumError> {
    let ctx_bytes = ds(ctx, 1)?;
    let message = ds(message, 2)?;
    *ctx = Value::String(crypto::generichash_update(&ctx_bytes, &message)?);
    Ok(Ret::Null)
}

fn h_update(h: &mut Value, data: &[u8]) -> Result<(), SodiumError> {
    crypto_generichash_update(h, &Value::String(data.to_vec())).map(|_| ())
}

/// `crypto_secretstream_xchacha20poly1305_init_push($key)` -> `[state, header]` (random header)
pub fn crypto_secretstream_xchacha20poly1305_init_push(key: &Value) -> Result<Ret, SodiumError> {
    let (state, header) = crypto::secretstream_xchacha20poly1305_init_push(&ds_raw(key)?)?;
    Ok(Ret::List(vec![Ret::from(state), Ret::from(header)]))
}

/// `crypto_secretstream_xchacha20poly1305_push(&$state, $msg, $aad, $tag)`
pub fn crypto_secretstream_xchacha20poly1305_push(
    state: &mut Value,
    msg: &Value,
    aad: &Value,
    tag: &Value,
) -> Result<Ret, SodiumError> {
    let mut st = ds_raw(state)?;
    let out = crypto::secretstream_xchacha20poly1305_push(
        &mut st,
        &ds_raw(msg)?,
        &ds_raw(aad)?,
        tag.to_int(),
    );
    *state = Value::String(st);
    Ok(Ret::from(out?))
}

/// `crypto_secretstream_xchacha20poly1305_pull(&$state, $msg, $aad)` -> `[message, tag]` or `false`
pub fn crypto_secretstream_xchacha20poly1305_pull(
    state: &mut Value,
    msg: &Value,
    aad: &Value,
) -> Result<Ret, SodiumError> {
    let mut st = ds_raw(state)?;
    let out = crypto::secretstream_xchacha20poly1305_pull(&mut st, &ds_raw(msg)?, &ds_raw(aad)?);
    *state = Value::String(st);
    Ok(match out? {
        None => Ret::Bool(false),
        Some((m, tag)) => Ret::List(vec![Ret::from(m), Ret::Int(tag)]),
    })
}

/// `crypto_secretstream_xchacha20poly1305_rekey(&$state)`
pub fn crypto_secretstream_xchacha20poly1305_rekey(state: &mut Value) -> Result<Ret, SodiumError> {
    ds(state, 1)?;
    let mut st = ds_raw(state)?;
    crypto::secretstream_xchacha20poly1305_rekey(&mut st)?;
    *state = Value::String(st);
    Ok(Ret::Null)
}

/// `bin2hex($string)`
pub fn bin2hex(string: &Value) -> Result<Ret, SodiumError> {
    let string = ds(string, 1)?;
    Ok(Ret::from(util::bin2hex_bytes(&string)))
}

/// `compare($left, $right)`
pub fn compare(left: &Value, right: &Value) -> Result<Ret, SodiumError> {
    let (l, r) = (ds(left, 1)?, ds(right, 2)?);
    Ok(Ret::Int(util::compare_bytes(&l, &r, None)?))
}

/// `hex2bin($string, $ignore)`
pub fn hex2bin(string: &Value, ignore: &Value) -> Result<Ret, SodiumError> {
    let (s, i) = (ds(string, 1)?, ds(ignore, 2)?);
    Ok(Ret::from(util::hex2bin_bytes(&s, &i, false)?))
}

/// `memcmp($left, $right)`
pub fn memcmp(left: &Value, right: &Value) -> Result<Ret, SodiumError> {
    let (l, r) = (ds(left, 1)?, ds(right, 2)?);
    Ok(Ret::Int(util::memcmp(
        &Value::String(l),
        &Value::String(r),
    )?))
}

/// `crypto_kx_secretkey($kp)`
pub fn crypto_kx_secretkey(kp: &Value) -> Result<Ret, SodiumError> {
    Ok(Ret::from(util::substr(
        kp,
        Some(&Value::Int(0)),
        Some(&Value::Int(CRYPTO_KX_SECRETKEYBYTES)),
    )?))
}

/// `crypto_kx_publickey($kp)`
pub fn crypto_kx_publickey(kp: &Value) -> Result<Ret, SodiumError> {
    Ok(Ret::from(util::substr(
        kp,
        Some(&Value::Int(CRYPTO_KX_SECRETKEYBYTES)),
        Some(&Value::Int(CRYPTO_KX_PUBLICKEYBYTES)),
    )?))
}

/// `crypto_scalarmult($secretKey, $publicKey)`
pub fn crypto_scalarmult(secret_key: &Value, public_key: &Value) -> Result<Ret, SodiumError> {
    let sk = ds(secret_key, 1)?;
    let pk = ds(public_key, 2)?;
    Ok(Ret::from(crypto::compat_crypto_scalarmult(&sk, &pk)?))
}

/// `crypto_scalarmult_base($secretKey)`
pub fn crypto_scalarmult_base(secret_key: &Value) -> Result<Ret, SodiumError> {
    let sk = ds(secret_key, 1)?;
    if sk.len() as i64 != CRYPTO_BOX_SECRETKEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_BOX_SECRETKEYBYTES long.",
        ));
    }
    if util::hash_equals_bytes(&sk, &[0u8; 32]) {
        return Err(SodiumError::sodium("Zero secret key is not allowed"));
    }
    Ok(Ret::from(crypto::scalarmult_base(&sk)?))
}

/// `crypto_stream_xchacha20_xor($message, $nonce, $key, $dontFallback)`
pub fn crypto_stream_xchacha20_xor(
    message: &Value,
    nonce: &Value,
    key: &Value,
    dontFallback: &Value,
) -> Result<Ret, SodiumError> {
    let _ = dontFallback;
    let message = ds(message, 1)?;
    let nonce = ds(nonce, 2)?;
    let key = ds(key, 3)?;
    if nonce.len() as i64 != CRYPTO_STREAM_XCHACHA20_NONCEBYTES {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_SECRETBOX_XCHACHA20_NONCEBYTES long.",
        ));
    }
    if key.len() as i64 != CRYPTO_STREAM_XCHACHA20_KEYBYTES {
        return Err(SodiumError::sodium(
            "Argument 3 must be CRYPTO_SECRETBOX_XCHACHA20_KEYBYTES long.",
        ));
    }
    Ok(Ret::from(chacha20::xchacha20_stream_xor_ic_bytes(
        &message, &nonce, &key, b"",
    )?))
}

macro_rules! ristretto_wrapper {
    ($name:ident, ($($arg:ident),+), $dontfallback:literal, $call:expr) => {
        #[allow(non_snake_case)]
        pub fn $name($($arg: &Value,)+ dontFallback: &Value) -> Result<Ret, SodiumError> {
            let _ = (dontFallback, $dontfallback);
            $(let $arg = ds_raw($arg)?;)+
            Ok(Ret::from($call($(&$arg),+)?))
        }
    };
}
ristretto_wrapper!(
    ristretto255_add,
    (p, q),
    true,
    ristretto255::ristretto255_add
);
ristretto_wrapper!(
    ristretto255_sub,
    (p, q),
    true,
    ristretto255::ristretto255_sub
);
ristretto_wrapper!(
    ristretto255_from_hash,
    (r),
    true,
    ristretto255::ristretto255_from_hash
);
ristretto_wrapper!(
    ristretto255_scalar_invert,
    (s),
    true,
    ristretto255::ristretto255_scalar_invert
);
ristretto_wrapper!(
    ristretto255_scalar_negate,
    (s),
    true,
    ristretto255::ristretto255_scalar_negate
);
ristretto_wrapper!(
    ristretto255_scalar_complement,
    (s),
    true,
    ristretto255::ristretto255_scalar_complement
);
ristretto_wrapper!(
    ristretto255_scalar_add,
    (x, y),
    true,
    ristretto255::ristretto255_scalar_add
);
ristretto_wrapper!(
    ristretto255_scalar_sub,
    (x, y),
    true,
    ristretto255::ristretto255_scalar_sub
);
ristretto_wrapper!(
    ristretto255_scalar_mul,
    (x, y),
    true,
    ristretto255::ristretto255_scalar_mul
);
ristretto_wrapper!(
    scalarmult_ristretto255,
    (n, p),
    true,
    ristretto255::scalarmult_ristretto255
);
ristretto_wrapper!(
    scalarmult_ristretto255_base,
    (n),
    true,
    ristretto255::scalarmult_ristretto255_base
);
ristretto_wrapper!(
    ristretto255_scalar_reduce,
    (s),
    true,
    curve25519_ge::sc_reduce
);

/// `ristretto255_random($dontFallback)`
#[allow(non_snake_case)]
pub fn ristretto255_random(dontFallback: &Value) -> Result<Ret, SodiumError> {
    let _ = dontFallback;
    Ok(Ret::from(ristretto255::ristretto255_random()?))
}

/// `ristretto255_scalar_random($dontFallback)`
#[allow(non_snake_case)]
pub fn ristretto255_scalar_random(dontFallback: &Value) -> Result<Ret, SodiumError> {
    let _ = dontFallback;
    Ok(Ret::from(ristretto255::ristretto255_scalar_random()?))
}

/// PHP string-offset write: negative offsets count from the end (out of range: no write),
/// writing past the end pads with spaces.
fn str_set(s: &mut Vec<u8>, offset: i64, byte: u8) {
    let len = s.len() as i64;
    let at = if offset < 0 { len + offset } else { offset };
    if at < 0 {
        return;
    }
    let at = at as usize;
    if at >= s.len() {
        s.resize(at + 1, b' ');
    }
    s[at] = byte;
}

/// `$s[$offset]` read followed by `Util::chrToInt(...)` (an absent offset reads as `""`).
fn str_get(s: &[u8], offset: i64) -> Result<i64, SodiumError> {
    let len = s.len() as i64;
    let at = if offset < 0 { len + offset } else { offset };
    if at < 0 || at >= len {
        return Err(SodiumError::sodium(
            "chrToInt() expects a string that is exactly 1 character long",
        ));
    }
    Ok(i64::from(s[at as usize]))
}

/// `pad($unpadded, $blockSize, $dontFallback)`: ISO/IEC 7816-4 padding, constant time.
#[allow(non_snake_case)]
pub fn pad(unpadded: &Value, blockSize: &Value, dontFallback: &Value) -> Result<Ret, SodiumError> {
    let _ = dontFallback;
    let unpadded = ds(unpadded, 1)?;
    let blockSize = di(blockSize, 2)?;
    if blockSize <= 0 {
        return Err(SodiumError::sodium("block size cannot be less than 1"));
    }
    let unpadded_len = unpadded.len() as i64;
    let mut xpadlen = blockSize - 1;
    if (blockSize & (blockSize - 1)) == 0 {
        xpadlen -= unpadded_len & (blockSize - 1);
    } else {
        xpadlen -= unpadded_len % blockSize;
    }
    let xpadded_len = unpadded_len + xpadlen;
    if xpadded_len - 1 < 0 {
        return Err(SodiumError::value_error(
            "str_repeat(): Argument #2 ($times) must be greater than or equal to 0",
        ));
    }
    let mut padded = vec![0u8; (xpadded_len - 1) as usize];
    if unpadded_len > 0 {
        let mut st: i64 = 1;
        let mut i: i64 = 0;
        let mut k: i64 = unpadded_len;
        for j in 0..=xpadded_len {
            if j >= unpadded_len {
                str_set(&mut padded, j, 0);
            } else {
                str_set(&mut padded, j, unpadded[j as usize]);
            }
            k -= st;
            st = (!((((k >> 48) | (k >> 32) | (k >> 16) | k) - 1) >> 16)) & 1;
            i += st;
        }
        let _ = i;
    }
    let mut mask: i64 = 0;
    let tail = xpadded_len;
    for i in 0..blockSize {
        let barrier_mask = ((i ^ xpadlen) - 1) >> 63;
        let cur = str_get(&padded, tail - i)?;
        str_set(
            &mut padded,
            tail - i,
            (((cur & mask) | (0x80 & barrier_mask)) & 0xff) as u8,
        );
        mask |= barrier_mask;
    }
    Ok(Ret::from(padded))
}

/// `unpad($padded, $blockSize, $dontFallback)`
#[allow(non_snake_case)]
pub fn unpad(padded: &Value, blockSize: &Value, dontFallback: &Value) -> Result<Ret, SodiumError> {
    let _ = dontFallback;
    let padded = ds(padded, 1)?;
    let blockSize = di(blockSize, 2)?;
    if blockSize <= 0 {
        return Err(SodiumError::sodium("block size cannot be less than 1"));
    }
    let padded_len = padded.len() as i64;
    if padded_len < blockSize {
        return Err(SodiumError::sodium("invalid padding"));
    }
    let tail = padded_len - 1;
    let mut acc: i64 = 0;
    let mut valid: i64 = 0;
    let mut pad_len: i64 = 0;
    let mut found: i64 = 0;
    for i in 0..blockSize {
        let c = str_get(&padded, tail - i)?;
        let mut is_barrier = (((acc - 1) & (pad_len - 1) & ((c ^ 80) - 1)) >> 7) & 1;
        is_barrier &= !found;
        found |= is_barrier;
        acc |= c;
        pad_len |= i & (1 + !is_barrier);
        valid |= is_barrier & 0xff;
    }
    let unpadded_len = padded_len - 1 - pad_len;
    if valid != 1 {
        return Err(SodiumError::sodium("invalid padding"));
    }
    Ok(Ret::from(util::substr_bytes(
        &padded,
        0,
        Some(unpadded_len),
    )))
}
