//! Port of `ParagonIE_Sodium_Crypto` (`wp-includes/sodium_compat/src/Crypto.php`).
//!
//! The by-reference `&$state` parameters of the secretstream functions become `&mut Vec<u8>`.

use super::blake2b::Blake2bContext;
use super::chacha20::{
    hchacha20_bytes, ietf_stream_bytes, ietf_stream_xor_ic_bytes, stream_bytes, stream_xor_ic_bytes,
};
use super::poly1305::{Poly1305State, onetimeauth_verify_bytes};
use super::salsa20::{hsalsa20_bytes, salsa20_bytes, salsa20_xor_bytes, salsa20_xor_ic_bytes};
use super::secretstream::SecretStreamState;
use super::x25519::{crypto_scalarmult_curve25519_ref10, crypto_scalarmult_curve25519_ref10_base};
use super::{SodiumError, ed25519, util};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha512};
use wprs_php::Value;

pub const AEAD_CHACHA20POLY1305_ABYTES: i64 = 16;
pub const AEAD_CHACHA20POLY1305_IETF_ABYTES: i64 = 16;
pub const SECRETBOX_XSALSA20POLY1305_MACBYTES: i64 = 16;
pub const SECRETBOX_XSALSA20POLY1305_ZEROBYTES: i64 = 32;
pub const SECRETBOX_XCHACHA20POLY1305_MACBYTES: i64 = 16;
pub const SECRETBOX_XCHACHA20POLY1305_ZEROBYTES: i64 = 32;
pub const ONETIMEAUTH_POLY1305_KEYBYTES: i64 = 32;
pub const BOX_KEYPAIRBYTES: usize = 64;
pub const BOX_SECRETKEYBYTES: usize = 32;
pub const SECRETSTREAM_TAG_REKEY: i64 = 2;
pub const SECRETSTREAM_ABYTES: i64 = 17;
const BLAKE2B_KEYBYTES: usize = 64;

fn sub(bytes: &[u8], start: i64, len: i64) -> Vec<u8> {
    util::substr_bytes(bytes, start, Some(len))
}

fn tail(bytes: &[u8], start: i64) -> Vec<u8> {
    util::substr_bytes(bytes, start, None)
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn zeros(n: i64) -> Vec<u8> {
    vec![0u8; n.max(0) as usize]
}

fn verify16(a: &[u8], b: &[u8]) -> Result<bool, SodiumError> {
    util::verify_16(&Value::String(a.to_vec()), &Value::String(b.to_vec()))
}

fn le64(v: i64) -> [u8; 8] {
    util::store64_le_bytes(v)
}

fn sha512(data: &[u8]) -> Vec<u8> {
    Sha512::digest(data).to_vec()
}

use std::cell::Cell;

thread_local! {
    static CORE32_MODE: Cell<bool> = const { Cell::new(false) };
}

fn is_core32() -> bool {
    CORE32_MODE.with(Cell::get)
}

/// Run `f` with `ParagonIE_Sodium_Crypto32` semantics (Core32 Poly1305, HChaCha20, BLAKE2b, Ed25519, X25519).
pub fn with_core32<T>(f: impl FnOnce() -> T) -> T {
    struct Guard(bool);
    impl Drop for Guard {
        fn drop(&mut self) {
            CORE32_MODE.with(|c| c.set(self.0));
        }
    }
    let prev = CORE32_MODE.with(|c| c.replace(true));
    let _g = Guard(prev);
    f()
}

fn map_salsa32_err(mut e: SodiumError) -> SodiumError {
    if is_core32() {
        e.message = e.message.replace(
            "String must be 4 bytes or more; ",
            "String must be 4 bytes; ",
        );
    }
    e
}

fn hchacha20_compat(input: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if is_core32() {
        super::core32_ciphers::hchacha20(input, key, None)
    } else {
        hchacha20_bytes(input, key, None).map(|a| a.to_vec())
    }
}

fn onetimeauth_verify_compat(mac: &[u8], msg: &[u8], key: &[u8]) -> Result<bool, SodiumError> {
    if is_core32() {
        super::core32_ciphers::onetimeauth_verify(mac, msg, key)
    } else {
        onetimeauth_verify_bytes(mac, msg, key)
    }
}

fn check_blake2b_ctx_32(ctx: &[u8]) -> Result<(), SodiumError> {
    if is_core32() {
        for off in [0usize, 8, 16, 24, 32, 40, 48, 56, 72, 64, 88, 80] {
            let piece = if off >= ctx.len() {
                &[][..]
            } else {
                &ctx[off..(off + 8).min(ctx.len())]
            };
            super::core32::Int64::from_reverse_string(piece)?;
        }
    }
    Ok(())
}

fn finish(state: &mut Poly1305State) -> Result<Vec<u8>, SodiumError> {
    if is_core32() {
        Ok(state.finish_core32()?.to_vec())
    } else {
        Ok(state.finish()?.to_vec())
    }
}

// ---------------------------------------------------------------- AEAD

/// `aead_chacha20poly1305_decrypt($message, $ad, $nonce, $key)`
pub fn aead_chacha20poly1305_decrypt(
    message: &[u8],
    ad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let len = message.len() as i64;
    let clen = len - AEAD_CHACHA20POLY1305_ABYTES;
    let adlen = ad.len() as i64;
    let mac = sub(message, clen, AEAD_CHACHA20POLY1305_ABYTES);
    let ciphertext = sub(message, 0, clen);
    let block0 = stream_bytes(32, nonce, key)?;
    let mut state = Poly1305State::new(&block0)?;
    state.update(ad)?;
    state.update(&le64(adlen))?;
    state.update(&ciphertext)?;
    state.update(&le64(clen))?;
    let computed_mac = finish(&mut state)?;
    if !verify16(&computed_mac, &mac)? {
        return Err(SodiumError::sodium("Invalid MAC"));
    }
    stream_xor_ic_bytes(&ciphertext, nonce, key, &le64(1))
}

/// `aead_chacha20poly1305_encrypt($message, $ad, $nonce, $key)`
pub fn aead_chacha20poly1305_encrypt(
    message: &[u8],
    ad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let len = message.len() as i64;
    let adlen = ad.len() as i64;
    let block0 = stream_bytes(32, nonce, key)?;
    let mut state = Poly1305State::new(&block0)?;
    let ciphertext = stream_xor_ic_bytes(message, nonce, key, &le64(1))?;
    state.update(ad)?;
    state.update(&le64(adlen))?;
    state.update(&ciphertext)?;
    state.update(&le64(len))?;
    let mut out = ciphertext;
    out.extend_from_slice(&finish(&mut state)?);
    Ok(out)
}

fn pad16(len: i64) -> Vec<u8> {
    zeros((0x10 - len) & 0xf)
}

/// `aead_chacha20poly1305_ietf_decrypt($message, $ad, $nonce, $key)`
pub fn aead_chacha20poly1305_ietf_decrypt(
    message: &[u8],
    ad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let adlen = ad.len() as i64;
    let len = message.len() as i64;
    let clen = len - AEAD_CHACHA20POLY1305_IETF_ABYTES;
    let block0 = ietf_stream_bytes(32, nonce, key)?;
    let mac = sub(
        message,
        len - AEAD_CHACHA20POLY1305_IETF_ABYTES,
        AEAD_CHACHA20POLY1305_IETF_ABYTES,
    );
    let ciphertext = sub(message, 0, len - AEAD_CHACHA20POLY1305_IETF_ABYTES);
    let mut state = Poly1305State::new(&block0)?;
    state.update(ad)?;
    state.update(&pad16(adlen))?;
    state.update(&ciphertext)?;
    state.update(&pad16(clen))?;
    state.update(&le64(adlen))?;
    state.update(&le64(clen))?;
    let computed_mac = finish(&mut state)?;
    if !verify16(&computed_mac, &mac)? {
        return Err(SodiumError::sodium("Invalid MAC"));
    }
    ietf_stream_xor_ic_bytes(&ciphertext, nonce, key, &le64(1))
}

/// `aead_chacha20poly1305_ietf_encrypt($message, $ad, $nonce, $key)`
pub fn aead_chacha20poly1305_ietf_encrypt(
    message: &[u8],
    ad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let len = message.len() as i64;
    let adlen = ad.len() as i64;
    let block0 = ietf_stream_bytes(32, nonce, key)?;
    let mut state = Poly1305State::new(&block0)?;
    let ciphertext = ietf_stream_xor_ic_bytes(message, nonce, key, &le64(1))?;
    state.update(ad)?;
    state.update(&pad16(adlen))?;
    state.update(&ciphertext)?;
    state.update(&pad16(len))?;
    state.update(&le64(adlen))?;
    state.update(&le64(len))?;
    let mut out = ciphertext;
    out.extend_from_slice(&finish(&mut state)?);
    Ok(out)
}

fn xchacha_subkey(nonce: &[u8], key: &[u8]) -> Result<(Vec<u8>, Vec<u8>), SodiumError> {
    let subkey = hchacha20_compat(&sub(nonce, 0, 16), key)?;
    let nonce_last = cat(&[&[0u8; 4], &sub(nonce, 16, 8)]);
    Ok((subkey, nonce_last))
}

/// `aead_xchacha20poly1305_ietf_decrypt($message, $ad, $nonce, $key)`
pub fn aead_xchacha20poly1305_ietf_decrypt(
    message: &[u8],
    ad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let (subkey, nonce_last) = xchacha_subkey(nonce, key)?;
    aead_chacha20poly1305_ietf_decrypt(message, ad, &nonce_last, &subkey)
}

/// `aead_xchacha20poly1305_ietf_encrypt($message, $ad, $nonce, $key)`
pub fn aead_xchacha20poly1305_ietf_encrypt(
    message: &[u8],
    ad: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let (subkey, nonce_last) = xchacha_subkey(nonce, key)?;
    aead_chacha20poly1305_ietf_encrypt(message, ad, &nonce_last, &subkey)
}

// ---------------------------------------------------------------- auth

/// `auth($message, $key)`: HMAC-SHA-512 truncated to 32 bytes.
pub fn auth(message: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(key)
        .map_err(|e| SodiumError::runtime(e.to_string()))?;
    mac.update(message);
    Ok(sub(&mac.finalize().into_bytes(), 0, 32))
}

/// `auth_verify($mac, $message, $key)`
pub fn auth_verify(mac: &[u8], message: &[u8], key: &[u8]) -> Result<bool, SodiumError> {
    Ok(util::hash_equals_bytes(mac, &auth(message, key)?))
}

// ---------------------------------------------------------------- box

/// `box($plaintext, $nonce, $keypair)`
pub fn box_(plaintext: &[u8], nonce: &[u8], keypair: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let key = box_beforenm(&box_secretkey(keypair)?, &box_publickey(keypair)?)?;
    secretbox(plaintext, nonce, &key)
}

/// `box_seal($message, $publicKey)`: random ephemeral key, so output is not reproducible.
pub fn box_seal(message: &[u8], public_key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let ephemeral_keypair = box_keypair()?;
    let ephemeral_sk = box_secretkey(&ephemeral_keypair)?;
    let ephemeral_pk = box_publickey(&ephemeral_keypair)?;
    let nonce = generichash(&cat(&[&ephemeral_pk, public_key]), b"", 24)?;
    let keypair = box_keypair_from_secretkey_and_publickey(&ephemeral_sk, public_key);
    let ciphertext = box_(message, &nonce, &keypair)?;
    Ok(cat(&[&ephemeral_pk, &ciphertext]))
}

/// `box_seal_open($message, $keypair)`
pub fn box_seal_open(message: &[u8], keypair: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let ephemeral_pk = sub(message, 0, 32);
    let ciphertext = tail(message, 32);
    let secret_key = box_secretkey(keypair)?;
    let public_key = box_publickey(keypair)?;
    let nonce = generichash(&cat(&[&ephemeral_pk, &public_key]), b"", 24)?;
    let keypair = box_keypair_from_secretkey_and_publickey(&secret_key, &ephemeral_pk);
    box_open(&ciphertext, &nonce, &keypair)
}

/// `box_beforenm($sk, $pk)`
pub fn box_beforenm(sk: &[u8], pk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let shared = scalarmult(sk, pk)?;
    Ok(hsalsa20_bytes(&[0u8; 16], &shared, None)?.to_vec())
}

/// `box_keypair()`: random secret key and its public key.
pub fn box_keypair() -> Result<Vec<u8>, SodiumError> {
    let mut s_key = [0u8; 32];
    getrandom::fill(&mut s_key).map_err(|e| SodiumError::runtime(e.to_string()))?;
    let p_key = scalarmult_base(&s_key)?;
    Ok(cat(&[&s_key, &p_key]))
}

/// `box_seed_keypair($seed)`
pub fn box_seed_keypair(seed: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let s_key = sub(&sha512(seed), 0, 32);
    let p_key = scalarmult_base(&s_key)?;
    Ok(cat(&[&s_key, &p_key]))
}

/// `box_keypair_from_secretkey_and_publickey($sKey, $pKey)`
pub fn box_keypair_from_secretkey_and_publickey(s_key: &[u8], p_key: &[u8]) -> Vec<u8> {
    cat(&[&sub(s_key, 0, 32), &sub(p_key, 0, 32)])
}

/// `box_secretkey($keypair)`
pub fn box_secretkey(keypair: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if keypair.len() != 64 {
        return Err(SodiumError::range(
            "Must be ParagonIE_Sodium_Compat::CRYPTO_BOX_KEYPAIRBYTES bytes long.",
        ));
    }
    Ok(sub(keypair, 0, 32))
}

/// `box_publickey($keypair)`
pub fn box_publickey(keypair: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if keypair.len() != BOX_KEYPAIRBYTES {
        return Err(SodiumError::range(
            "Must be ParagonIE_Sodium_Compat::CRYPTO_BOX_KEYPAIRBYTES bytes long.",
        ));
    }
    Ok(sub(keypair, 32, 32))
}

/// `box_publickey_from_secretkey($sKey)`
pub fn box_publickey_from_secretkey(s_key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if s_key.len() != BOX_SECRETKEYBYTES {
        return Err(SodiumError::range(
            "Must be ParagonIE_Sodium_Compat::CRYPTO_BOX_SECRETKEYBYTES bytes long.",
        ));
    }
    scalarmult_base(s_key)
}

/// `box_open($ciphertext, $nonce, $keypair)`
pub fn box_open(ciphertext: &[u8], nonce: &[u8], keypair: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let key = box_beforenm(&box_secretkey(keypair)?, &box_publickey(keypair)?)?;
    secretbox_open(ciphertext, nonce, &key)
}

// ---------------------------------------------------------------- generichash

/// PHP `empty($s)` for a string: `""` and `"0"` are empty.
fn php_empty(s: &[u8]) -> bool {
    s.is_empty() || s == b"0"
}

fn blake_key(key: &[u8]) -> Result<Option<&[u8]>, SodiumError> {
    if php_empty(key) {
        return Ok(None);
    }
    if key.len() > BLAKE2B_KEYBYTES {
        return Err(SodiumError::range("Invalid key size"));
    }
    Ok(Some(key))
}

fn out_len_error() -> SodiumError {
    SodiumError::value_error(
        "SplFixedArray::__construct(): Argument #1 ($size) must be greater than or equal to 0",
    )
}

fn index_error() -> SodiumError {
    SodiumError::runtime("Index invalid or out of range")
}

/// Finish a context into `outlen` bytes the way `SplFixedArray($outlen)` + `finish()` do:
/// a negative size is a `ValueError`; sizes outside `1..=64` fail with a `RuntimeException`.
fn finish_context(ctx: &mut Blake2bContext, outlen: i64) -> Result<Vec<u8>, SodiumError> {
    if outlen < 0 {
        return Err(out_len_error());
    }
    if outlen == 0 || outlen > 64 {
        return Err(index_error());
    }
    ctx.finish(outlen as usize)
}

/// `generichash($message, $key, $outlen)`
pub fn generichash(message: &[u8], key: &[u8], outlen: i64) -> Result<Vec<u8>, SodiumError> {
    let k = blake_key(key)?;
    if outlen > 64 {
        return Err(SodiumError::sodium("Invalid output size"));
    }
    let mut ctx = Blake2bContext::init(k, outlen.max(0) as usize, None, None)?;
    ctx.update(message)?;
    finish_context(&mut ctx, outlen)
}

/// `generichash_final($ctx, $outlen)`
pub fn generichash_final(ctx: &Value, outlen: i64) -> Result<Vec<u8>, SodiumError> {
    let Value::String(ctx) = ctx else {
        return Err(SodiumError::type_error("Context must be a string"));
    };
    if outlen < 0 {
        return Err(out_len_error());
    }
    check_blake2b_ctx_32(ctx)?;
    let mut context = Blake2bContext::from_bytes(ctx)?;
    finish_context(&mut context, outlen)
}

/// `generichash_init($key, $outputLength)`
pub fn generichash_init(key: &[u8], output_length: i64) -> Result<Vec<u8>, SodiumError> {
    let k = blake_key(key)?;
    if output_length > 64 {
        return Err(SodiumError::sodium("Invalid output size"));
    }
    Ok(Blake2bContext::init_signed(k, output_length, None, None)?.to_bytes())
}

/// `generichash_init_salt_personal($key, $outputLength, $salt, $personal)`
pub fn generichash_init_salt_personal(
    key: &[u8],
    output_length: i64,
    salt: &[u8],
    personal: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let k = blake_key(key)?;
    // `$p` is only built when `$salt` is non-empty (the PHP tests `$salt` twice).
    let (s, p) = if php_empty(salt) {
        (None, None)
    } else {
        (Some(salt), Some(personal))
    };
    if output_length > 64 {
        return Err(SodiumError::sodium("Invalid output size"));
    }
    // BLAKE2b::init reads exactly 16 salt/personal bytes through an SplFixedArray.
    if s.is_some_and(|v| v.len() < 16) || p.is_some_and(|v| v.len() < 16) {
        return Err(index_error());
    }
    Ok(Blake2bContext::init_signed(k, output_length, s, p)?.to_bytes())
}

/// `generichash_update($ctx, $message)`
pub fn generichash_update(ctx: &[u8], message: &[u8]) -> Result<Vec<u8>, SodiumError> {
    check_blake2b_ctx_32(ctx)?;
    let mut context = Blake2bContext::from_bytes(ctx)?;
    context.update(message)?;
    Ok(context.to_bytes())
}

// ---------------------------------------------------------------- scalarmult / kx

/// `keyExchange($my_sk, $their_pk, $client_pk, $server_pk)`
///
/// Goes through `Compat::crypto_scalarmult` and `Compat::crypto_generichash`, whose input
/// validation is reproduced here.
pub fn key_exchange(
    my_sk: &[u8],
    their_pk: &[u8],
    client_pk: &[u8],
    server_pk: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let shared = if is_core32() {
        let q = super::core32_curve::x25519_ref10(my_sk, their_pk)?;
        scalarmult_throw_if_zero(&q)?;
        q.to_vec()
    } else {
        compat_crypto_scalarmult(my_sk, their_pk)?
    };
    generichash(&cat(&[&shared, client_pk, server_pk]), b"", 32)
}

/// `ParagonIE_Sodium_Compat::crypto_scalarmult($secretKey, $publicKey)` (pure-PHP path).
pub fn compat_crypto_scalarmult(
    secret_key: &[u8],
    public_key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    if secret_key.len() != 32 {
        return Err(SodiumError::sodium(
            "Argument 1 must be CRYPTO_BOX_SECRETKEYBYTES long.",
        ));
    }
    if public_key.len() != 32 {
        return Err(SodiumError::sodium(
            "Argument 2 must be CRYPTO_BOX_PUBLICKEYBYTES long.",
        ));
    }
    if util::hash_equals_bytes(secret_key, &[0u8; 32]) {
        return Err(SodiumError::sodium("Zero secret key is not allowed"));
    }
    if util::hash_equals_bytes(public_key, &[0u8; 32]) {
        return Err(SodiumError::sodium("Zero public key is not allowed"));
    }
    scalarmult(secret_key, public_key)
}

/// `scalarmult($sKey, $pKey)`
pub fn scalarmult(s_key: &[u8], p_key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let q = crypto_scalarmult_curve25519_ref10(s_key, p_key)?;
    scalarmult_throw_if_zero(&q)?;
    Ok(q)
}

/// `scalarmult_base($secret)`
pub fn scalarmult_base(secret: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let q = crypto_scalarmult_curve25519_ref10_base(secret)?;
    scalarmult_throw_if_zero(&q)?;
    Ok(q)
}

/// `scalarmult_throw_if_zero($q)` (protected)
pub fn scalarmult_throw_if_zero(q: &[u8]) -> Result<(), SodiumError> {
    let mut d = 0i64;
    for i in 0..BOX_SECRETKEYBYTES {
        let b = q.get(i).ok_or_else(|| {
            SodiumError::sodium("chrToInt() expects a string that is exactly 1 character long")
        })?;
        d |= i64::from(*b);
    }
    if -(1 & ((d - 1) >> 8)) != 0 {
        return Err(SodiumError::sodium("Zero public key is not allowed"));
    }
    Ok(())
}

// ---------------------------------------------------------------- secretbox

/// `secretbox($plaintext, $nonce, $key)` (XSalsa20-Poly1305)
pub fn secretbox(plaintext: &[u8], nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if is_core32() && key.len() != 32 {
        return Err(SodiumError::range("Key must be 32 bytes long"));
    }
    let subkey = hsalsa20_bytes(nonce, key, None).map_err(map_salsa32_err)?;
    let mut block0 = zeros(32);
    let mlen = plaintext.len() as i64;
    let mlen0 = mlen.min(64 - SECRETBOX_XSALSA20POLY1305_ZEROBYTES);
    block0.extend_from_slice(&sub(plaintext, 0, mlen0));
    let block0 =
        salsa20_xor_bytes(&block0, &sub(nonce, 16, 8), &subkey).map_err(map_salsa32_err)?;
    let mut c = tail(&block0, SECRETBOX_XSALSA20POLY1305_ZEROBYTES);
    if mlen > mlen0 {
        c.extend_from_slice(
            &salsa20_xor_ic_bytes(
                &tail(plaintext, SECRETBOX_XSALSA20POLY1305_ZEROBYTES),
                &sub(nonce, 16, 8),
                1,
                &subkey,
            )
            .map_err(map_salsa32_err)?,
        );
    }
    let mut state = Poly1305State::new(&sub(&block0, 0, ONETIMEAUTH_POLY1305_KEYBYTES))?;
    state.update(&c)?;
    let mut out = finish(&mut state)?;
    out.extend_from_slice(&c);
    Ok(out)
}

/// `secretbox_open($ciphertext, $nonce, $key)`
pub fn secretbox_open(ciphertext: &[u8], nonce: &[u8], key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    let mac = sub(ciphertext, 0, SECRETBOX_XSALSA20POLY1305_MACBYTES);
    let c = tail(ciphertext, SECRETBOX_XSALSA20POLY1305_MACBYTES);
    let clen = c.len() as i64;
    let subkey = hsalsa20_bytes(nonce, key, None)?;
    let block0 = salsa20_bytes(64, &sub(nonce, 16, 8), &subkey)?;
    if !onetimeauth_verify_compat(&mac, &c, &sub(&block0, 0, 32))? {
        return Err(SodiumError::sodium("Invalid MAC"));
    }
    let mut m = util::xor_bytes(
        &tail(&block0, SECRETBOX_XSALSA20POLY1305_ZEROBYTES),
        &sub(&c, 0, SECRETBOX_XSALSA20POLY1305_ZEROBYTES),
    );
    if clen > SECRETBOX_XSALSA20POLY1305_ZEROBYTES {
        m.extend_from_slice(&salsa20_xor_ic_bytes(
            &tail(&c, SECRETBOX_XSALSA20POLY1305_ZEROBYTES),
            &sub(nonce, 16, 8),
            1,
            &subkey,
        )?);
    }
    Ok(m)
}

/// `secretbox_xchacha20poly1305($plaintext, $nonce, $key)`
pub fn secretbox_xchacha20poly1305(
    plaintext: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let subkey = hchacha20_compat(&sub(nonce, 0, 16), key)?;
    let nonce_last = sub(nonce, 16, 8);
    let mut block0 = zeros(32);
    let mlen = plaintext.len() as i64;
    let mlen0 = mlen.min(64 - SECRETBOX_XCHACHA20POLY1305_ZEROBYTES);
    block0.extend_from_slice(&sub(plaintext, 0, mlen0));
    let block0 = stream_xor_ic_bytes(&block0, &nonce_last, &subkey, b"")?;
    let mut c = tail(&block0, SECRETBOX_XCHACHA20POLY1305_ZEROBYTES);
    if mlen > mlen0 {
        c.extend_from_slice(&stream_xor_ic_bytes(
            &tail(plaintext, SECRETBOX_XCHACHA20POLY1305_ZEROBYTES),
            &nonce_last,
            &subkey,
            &le64(1),
        )?);
    }
    let mut state = Poly1305State::new(&sub(&block0, 0, ONETIMEAUTH_POLY1305_KEYBYTES))?;
    state.update(&c)?;
    let mut out = finish(&mut state)?;
    out.extend_from_slice(&c);
    Ok(out)
}

/// `secretbox_xchacha20poly1305_open($ciphertext, $nonce, $key)`
pub fn secretbox_xchacha20poly1305_open(
    ciphertext: &[u8],
    nonce: &[u8],
    key: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let mac = sub(ciphertext, 0, SECRETBOX_XCHACHA20POLY1305_MACBYTES);
    let c = tail(ciphertext, SECRETBOX_XCHACHA20POLY1305_MACBYTES);
    let clen = c.len() as i64;
    let subkey = hchacha20_compat(&sub(nonce, 0, 16), key)?;
    let block0 = stream_bytes(64, &sub(nonce, 16, 8), &subkey)?;
    if !onetimeauth_verify_compat(&mac, &c, &sub(&block0, 0, 32))? {
        return Err(SodiumError::sodium("Invalid MAC"));
    }
    let mut m = util::xor_bytes(
        &tail(&block0, SECRETBOX_XCHACHA20POLY1305_ZEROBYTES),
        &sub(&c, 0, SECRETBOX_XCHACHA20POLY1305_ZEROBYTES),
    );
    if clen > SECRETBOX_XCHACHA20POLY1305_ZEROBYTES {
        m.extend_from_slice(&stream_xor_ic_bytes(
            &tail(&c, SECRETBOX_XCHACHA20POLY1305_ZEROBYTES),
            &sub(nonce, 16, 8),
            &subkey,
            &le64(1),
        )?);
    }
    Ok(m)
}

// ---------------------------------------------------------------- secretstream

/// `secretstream_xchacha20poly1305_init_push($key)` -> `(state, header)`; random header.
pub fn secretstream_xchacha20poly1305_init_push(
    key: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), SodiumError> {
    let mut out = [0u8; 24];
    getrandom::fill(&mut out).map_err(|e| SodiumError::runtime(e.to_string()))?;
    let subkey = hchacha20_compat(&out[0..16], key)?;
    let mut state = SecretStreamState::new(&subkey, Some(&cat(&[&out[16..24], &[0u8; 4]])));
    state.counter_reset();
    Ok((state.to_bytes(), out.to_vec()))
}

/// `secretstream_xchacha20poly1305_init_pull($key, $header)`
pub fn secretstream_xchacha20poly1305_init_pull(
    key: &[u8],
    header: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let subkey = hchacha20_compat(&sub(header, 0, 16), key)?;
    let mut state = SecretStreamState::new(&subkey, Some(&tail(header, 16)));
    state.counter_reset();
    Ok(state.to_bytes())
}

/// `secretstream_xchacha20poly1305_push(&$state, $msg, $aad, $tag)`
pub fn secretstream_xchacha20poly1305_push(
    state: &mut Vec<u8>,
    msg: &[u8],
    aad: &[u8],
    tag: i64,
) -> Result<Vec<u8>, SodiumError> {
    let mut st = SecretStreamState::from_bytes(state)?;
    let msglen = msg.len() as i64;
    let aadlen = aad.len() as i64;
    if ((msglen + 63) >> 6) > 0xffff_fffe {
        return Err(SodiumError::sodium(
            "message cannot be larger than SODIUM_CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_MESSAGEBYTES_MAX bytes",
        ));
    }
    let mut auth = Poly1305State::new(&ietf_stream_bytes(
        32,
        &st.get_combined_nonce(),
        st.get_key(),
    )?)?;
    auth.update(aad)?;
    auth.update(&pad16(aadlen))?;
    let first = cat(&[&[(tag & 0xff) as u8], &[0u8; 63]]);
    let block = ietf_stream_xor_ic_bytes(&first, &st.get_combined_nonce(), st.get_key(), &le64(1))?;
    auth.update(&block)?;
    let mut out = vec![block[0]];
    let cipher = ietf_stream_xor_ic_bytes(msg, &st.get_combined_nonce(), st.get_key(), &le64(2))?;
    auth.update(&cipher)?;
    out.extend_from_slice(&cipher);
    auth.update(&zeros((0x10 - 64 + msglen) & 0xf))?;
    auth.update(&le64(aadlen))?;
    auth.update(&le64(64 + msglen))?;
    let mac = finish(&mut auth)?;
    out.extend_from_slice(&mac);
    st.xor_nonce(&mac);
    st.increment_counter();
    *state = st.to_bytes();
    let rekey = (tag & SECRETSTREAM_TAG_REKEY) != 0;
    if rekey || st.needs_rekey() {
        secretstream_xchacha20poly1305_rekey(state)?;
    }
    Ok(out)
}

/// `secretstream_xchacha20poly1305_pull(&$state, $cipher, $aad)` -> `Some((message, tag))`,
/// or `None` when the MAC does not verify (PHP returns `false`).
pub fn secretstream_xchacha20poly1305_pull(
    state: &mut Vec<u8>,
    cipher: &[u8],
    aad: &[u8],
) -> Result<Option<(Vec<u8>, i64)>, SodiumError> {
    let mut st = SecretStreamState::from_bytes(state)?;
    let cipherlen = cipher.len() as i64;
    let msglen = cipherlen - SECRETSTREAM_ABYTES;
    let aadlen = aad.len() as i64;
    if ((msglen + 63) >> 6) > 0xffff_fffe {
        return Err(SodiumError::sodium(
            "message cannot be larger than SODIUM_CRYPTO_SECRETSTREAM_XCHACHA20POLY1305_MESSAGEBYTES_MAX bytes",
        ));
    }
    let mut auth = Poly1305State::new(&ietf_stream_bytes(
        32,
        &st.get_combined_nonce(),
        st.get_key(),
    )?)?;
    auth.update(aad)?;
    auth.update(&pad16(aadlen))?;
    // `$cipher[0]` of an empty string reads as "" and the later `$block[0] = ""` is an Error.
    let first_byte = cipher.first().copied();
    let first = cat(&[&first_byte.map(|b| vec![b]).unwrap_or_default(), &[0u8; 63]]);
    let mut block =
        ietf_stream_xor_ic_bytes(&first, &st.get_combined_nonce(), st.get_key(), &le64(1))?;
    let tag = i64::from(*block.first().ok_or_else(|| {
        SodiumError::sodium("chrToInt() expects a string that is exactly 1 character long")
    })?);
    let Some(first_byte) = first_byte else {
        return Err(SodiumError {
            class: "Error",
            message: "Cannot assign an empty string to a string offset".to_string(),
        });
    };
    block[0] = first_byte;
    auth.update(&block)?;
    auth.update(&sub(cipher, 1, msglen))?;
    auth.update(&zeros((0x10 - 64 + msglen) & 0xf))?;
    auth.update(&le64(aadlen))?;
    auth.update(&le64(64 + msglen))?;
    let mac = finish(&mut auth)?;
    let stored = sub(cipher, msglen + 1, 16);
    if !util::hash_equals_bytes(&mac, &stored) {
        return Ok(None);
    }
    let out = ietf_stream_xor_ic_bytes(
        &sub(cipher, 1, msglen),
        &st.get_combined_nonce(),
        st.get_key(),
        &le64(2),
    )?;
    st.xor_nonce(&mac);
    st.increment_counter();
    *state = st.to_bytes();
    let rekey = (tag & SECRETSTREAM_TAG_REKEY) != 0;
    if rekey || st.needs_rekey() {
        secretstream_xchacha20poly1305_rekey(state)?;
    }
    Ok(Some((out, tag)))
}

/// `secretstream_xchacha20poly1305_rekey(&$state)`
pub fn secretstream_xchacha20poly1305_rekey(state: &mut Vec<u8>) -> Result<(), SodiumError> {
    let mut st = SecretStreamState::from_bytes(state)?;
    let mut new_key_and_inonce = st.get_key().to_vec();
    new_key_and_inonce.extend_from_slice(&sub(st.get_nonce(), 0, 8));
    let rekeyed = ietf_stream_xor_ic_bytes(
        &new_key_and_inonce,
        &st.get_combined_nonce(),
        st.get_key(),
        &le64(0),
    )?;
    st.rekey(&rekeyed);
    st.counter_reset();
    *state = st.to_bytes();
    Ok(())
}

// ---------------------------------------------------------------- sign

/// `sign_detached($message, $sk)`
pub fn sign_detached(message: &[u8], sk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if is_core32() {
        super::core32_curve::ed25519_sign_detached(message, sk)
    } else {
        ed25519::sign_detached(message, sk)
    }
}

/// `sign($message, $sk)`
pub fn sign(message: &[u8], sk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if is_core32() {
        super::core32_curve::ed25519_sign(message, sk)
    } else {
        ed25519::sign(message, sk)
    }
}

/// `sign_open($signedMessage, $pk)`
pub fn sign_open(signed_message: &[u8], pk: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if is_core32() {
        super::core32_curve::ed25519_sign_open(signed_message, pk)
    } else {
        ed25519::sign_open(signed_message, pk)
    }
}

/// `sign_verify_detached($signature, $message, $pk)`
pub fn sign_verify_detached(
    signature: &[u8],
    message: &[u8],
    pk: &[u8],
) -> Result<bool, SodiumError> {
    if is_core32() {
        super::core32_curve::ed25519_verify_detached(signature, message, pk)
    } else {
        ed25519::verify_detached(signature, message, pk)
    }
}
