//! Port of the polyfill proxy functions in `wp-includes/sodium_compat/lib/*.php`
//! (`php72compat.php`, `sodium_compat.php` (namespace `Sodium`), `ristretto255.php`,
//! `stream-xchacha20.php`, `php84compat.php`): each one forwards its arguments to a
//! `ParagonIE_Sodium_Compat` method, sometimes adding `true` for `$dontFallback`, and the
//! `*_open`/`*_decrypt` forms turn failures into `false`.
//!
//! Generated from the PHP source; the AES-256-GCM wrappers are not ported.

#![allow(unused_variables)]

use super::SodiumError;
use super::compat::{self, Ret};
use wprs_php::Value;

fn fill(args: &[Value], defaults: &[Value]) -> Vec<Value> {
    let mut out = args.to_vec();
    while out.len() < defaults.len() {
        out.push(defaults[out.len()].clone());
    }
    out
}

/// The `ParagonIE_Sodium_Compat` method a wrapper forwards to.
pub fn target(name: &str) -> Option<&'static str> {
    TARGETS.iter().find(|(n, _)| *n == name).map(|(_, t)| *t)
}

/// Call a wrapper by its PHP name (`sodium_add`, `Sodium\\bin2hex`, ...). By-reference arguments
/// are written back into `args`.
pub fn call(name: &str, args: &mut [Value]) -> Result<Ret, SodiumError> {
    match name {
        "sodium_add" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            let r = compat::call("add", &mut t).map(|_| Ret::Null);
            args[0] = t[0].clone();
            r
        }
        "sodium_base642bin" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::String(Vec::new())]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("base642bin", &mut t)
        }
        "sodium_bin2base64" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("bin2base64", &mut t)
        }
        "sodium_bin2hex" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("bin2hex", &mut t)
        }
        "sodium_compare" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("compare", &mut t)
        }
        "sodium_crypto_aead_aes256gcm_is_available"
        | "Sodium\\crypto_aead_aes256gcm_is_available" => {
            let mut empty = Vec::new();
            compat::call("crypto_aead_aes256gcm_is_available", &mut empty)
        }
        "sodium_crypto_aead_aes256gcm_encrypt" | "Sodium\\crypto_aead_aes256gcm_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_aes256gcm_encrypt", &mut t)
        }
        "sodium_crypto_aead_aes256gcm_decrypt" | "Sodium\\crypto_aead_aes256gcm_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            match compat::call("crypto_aead_aes256gcm_decrypt", &mut t) {
                Err(_) => Ok(Ret::Bool(false)),
                ok => ok,
            }
        }
        "sodium_crypto_aead_chacha20poly1305_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            match compat::call("crypto_aead_chacha20poly1305_decrypt", &mut t) {
                Err(_) => Ok(Ret::Bool(false)),
                ok => ok,
            }
        }
        "sodium_crypto_aead_chacha20poly1305_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_chacha20poly1305_encrypt", &mut t)
        }
        "sodium_crypto_aead_chacha20poly1305_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_aead_chacha20poly1305_keygen", &mut t)
        }
        "sodium_crypto_aead_chacha20poly1305_ietf_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            match compat::call("crypto_aead_chacha20poly1305_ietf_decrypt", &mut t) {
                Err(_) => Ok(Ret::Bool(false)),
                ok => ok,
            }
        }
        "sodium_crypto_aead_chacha20poly1305_ietf_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_chacha20poly1305_ietf_encrypt", &mut t)
        }
        "sodium_crypto_aead_chacha20poly1305_ietf_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_aead_chacha20poly1305_ietf_keygen", &mut t)
        }
        "sodium_crypto_aead_xchacha20poly1305_ietf_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                Value::Bool(true),
            ];
            match compat::call("crypto_aead_xchacha20poly1305_ietf_decrypt", &mut t) {
                Err(_) => Ok(Ret::Bool(false)),
                ok => ok,
            }
        }
        "sodium_crypto_aead_xchacha20poly1305_ietf_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                Value::Bool(true),
            ];
            compat::call("crypto_aead_xchacha20poly1305_ietf_encrypt", &mut t)
        }
        "sodium_crypto_aead_xchacha20poly1305_ietf_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_aead_xchacha20poly1305_ietf_keygen", &mut t)
        }
        "sodium_crypto_auth" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_auth", &mut t)
        }
        "sodium_crypto_auth_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_auth_keygen", &mut t)
        }
        "sodium_crypto_auth_verify" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_auth_verify", &mut t)
        }
        "sodium_crypto_box" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_box", &mut t)
        }
        "sodium_crypto_box_keypair" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_box_keypair", &mut t)
        }
        "sodium_crypto_box_keypair_from_secretkey_and_publickey" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_box_keypair_from_secretkey_and_publickey", &mut t)
        }
        "sodium_crypto_box_open" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            match compat::call("crypto_box_open", &mut t) {
                Err(_) => Ok(Ret::Bool(false)),
                ok => ok,
            }
        }
        "sodium_crypto_box_publickey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_box_publickey", &mut t)
        }
        "sodium_crypto_box_publickey_from_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_box_publickey_from_secretkey", &mut t)
        }
        "sodium_crypto_box_seal" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_box_seal", &mut t)
        }
        "sodium_crypto_box_seal_open" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            match compat::call("crypto_box_seal_open", &mut t) {
                Err(e)
                    if e.class == "SodiumException"
                        && e.message != "Argument 2 must be CRYPTO_BOX_KEYPAIRBYTES long." =>
                {
                    Ok(Ret::Bool(false))
                }
                other => other,
            }
        }
        "sodium_crypto_box_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_box_secretkey", &mut t)
        }
        "sodium_crypto_box_seed_keypair" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_box_seed_keypair", &mut t)
        }
        "sodium_crypto_generichash" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Int(32)]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_generichash", &mut t)
        }
        "sodium_crypto_generichash_final" => {
            let a = fill(args, &[Value::Null, Value::Int(32)]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            let r = compat::call("crypto_generichash_final", &mut t);
            args[0] = t[0].clone();
            r
        }
        "sodium_crypto_generichash_init" => {
            let a = fill(args, &[Value::Null, Value::Int(32)]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_generichash_init", &mut t)
        }
        "sodium_crypto_generichash_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_generichash_keygen", &mut t)
        }
        "sodium_crypto_generichash_update" => {
            let a = fill(args, &[Value::Null, Value::String(Vec::new())]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            let r = compat::call("crypto_generichash_update", &mut t).map(|_| Ret::Null);
            args[0] = t[0].clone();
            r
        }
        "sodium_crypto_kdf_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_kdf_keygen", &mut t)
        }
        "sodium_crypto_kdf_derive_from_key" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_kdf_derive_from_key", &mut t)
        }
        "sodium_crypto_kx" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_kx", &mut t)
        }
        "sodium_crypto_kx_seed_keypair" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_kx_seed_keypair", &mut t)
        }
        "sodium_crypto_kx_keypair" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_kx_keypair", &mut t)
        }
        "sodium_crypto_kx_client_session_keys" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_kx_client_session_keys", &mut t)
        }
        "sodium_crypto_kx_server_session_keys" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_kx_server_session_keys", &mut t)
        }
        "sodium_crypto_kx_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_kx_secretkey", &mut t)
        }
        "sodium_crypto_kx_publickey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_kx_publickey", &mut t)
        }
        "sodium_crypto_pwhash" => {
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
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                a[4].clone(),
                a[5].clone(),
            ];
            compat::call("crypto_pwhash", &mut t)
        }
        "sodium_crypto_pwhash_str" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_pwhash_str", &mut t)
        }
        "sodium_crypto_pwhash_str_needs_rehash" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_pwhash_str_needs_rehash", &mut t)
        }
        "sodium_crypto_pwhash_str_verify" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_pwhash_str_verify", &mut t)
        }
        "sodium_crypto_pwhash_scryptsalsa208sha256" => {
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
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                a[4].clone(),
            ];
            compat::call("crypto_pwhash_scryptsalsa208sha256", &mut t)
        }
        "sodium_crypto_pwhash_scryptsalsa208sha256_str" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_pwhash_scryptsalsa208sha256_str", &mut t)
        }
        "sodium_crypto_pwhash_scryptsalsa208sha256_str_verify" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_pwhash_scryptsalsa208sha256_str_verify", &mut t)
        }
        "sodium_crypto_scalarmult" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_scalarmult", &mut t)
        }
        "sodium_crypto_scalarmult_base" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_scalarmult_base", &mut t)
        }
        "sodium_crypto_secretbox" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_secretbox", &mut t)
        }
        "sodium_crypto_secretbox_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_secretbox_keygen", &mut t)
        }
        "sodium_crypto_secretbox_open" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            match compat::call("crypto_secretbox_open", &mut t) {
                Err(_) => Ok(Ret::Bool(false)),
                ok => ok,
            }
        }
        "sodium_crypto_secretstream_xchacha20poly1305_init_push" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_secretstream_xchacha20poly1305_init_push", &mut t)
        }
        "sodium_crypto_secretstream_xchacha20poly1305_push" => {
            let a = fill(
                args,
                &[
                    Value::Null,
                    Value::Null,
                    Value::String(Vec::new()),
                    Value::Int(0),
                ],
            );
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            let r = compat::call("crypto_secretstream_xchacha20poly1305_push", &mut t);
            args[0] = t[0].clone();
            r
        }
        "sodium_crypto_secretstream_xchacha20poly1305_init_pull" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_secretstream_xchacha20poly1305_init_pull", &mut t)
        }
        "sodium_crypto_secretstream_xchacha20poly1305_pull" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::String(Vec::new())]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            let r = compat::call("crypto_secretstream_xchacha20poly1305_pull", &mut t);
            args[0] = t[0].clone();
            r
        }
        "sodium_crypto_secretstream_xchacha20poly1305_rekey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            let r = compat::call("crypto_secretstream_xchacha20poly1305_rekey", &mut t)
                .map(|_| Ret::Null);
            args[0] = t[0].clone();
            r
        }
        "sodium_crypto_secretstream_xchacha20poly1305_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_secretstream_xchacha20poly1305_keygen", &mut t)
        }
        "sodium_crypto_shorthash" => {
            let a = fill(args, &[Value::Null, Value::String(Vec::new())]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_shorthash", &mut t)
        }
        "sodium_crypto_shorthash_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_shorthash_keygen", &mut t)
        }
        "sodium_crypto_sign" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_sign", &mut t)
        }
        "sodium_crypto_sign_detached" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_sign_detached", &mut t)
        }
        "sodium_crypto_sign_keypair_from_secretkey_and_publickey" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_sign_keypair_from_secretkey_and_publickey", &mut t)
        }
        "sodium_crypto_sign_keypair" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_sign_keypair", &mut t)
        }
        "sodium_crypto_sign_open" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            match compat::call("crypto_sign_open", &mut t) {
                Err(_) => Ok(Ret::Bool(false)),
                ok => ok,
            }
        }
        "sodium_crypto_sign_publickey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_publickey", &mut t)
        }
        "sodium_crypto_sign_publickey_from_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_publickey_from_secretkey", &mut t)
        }
        "sodium_crypto_sign_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_secretkey", &mut t)
        }
        "sodium_crypto_sign_seed_keypair" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_seed_keypair", &mut t)
        }
        "sodium_crypto_sign_verify_detached" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_sign_verify_detached", &mut t)
        }
        "sodium_crypto_sign_ed25519_pk_to_curve25519" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_ed25519_pk_to_curve25519", &mut t)
        }
        "sodium_crypto_sign_ed25519_sk_to_curve25519" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_ed25519_sk_to_curve25519", &mut t)
        }
        "sodium_crypto_stream" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_stream", &mut t)
        }
        "sodium_crypto_stream_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_stream_keygen", &mut t)
        }
        "sodium_crypto_stream_xor" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_stream_xor", &mut t)
        }
        "sodium_hex2bin" => {
            let a = fill(args, &[Value::Null, Value::String(Vec::new())]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("hex2bin", &mut t)
        }
        "sodium_increment" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            let r = compat::call("increment", &mut t).map(|_| Ret::Null);
            args[0] = t[0].clone();
            r
        }
        "sodium_library_version_major" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("library_version_major", &mut t)
        }
        "sodium_library_version_minor" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("library_version_minor", &mut t)
        }
        "sodium_version_string" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("version_string", &mut t)
        }
        "sodium_memcmp" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("memcmp", &mut t)
        }
        "sodium_memzero" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            let r = compat::call("memzero", &mut t).map(|_| Ret::Null);
            args[0] = t[0].clone();
            r
        }
        "sodium_pad" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("pad", &mut t)
        }
        "sodium_unpad" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("unpad", &mut t)
        }
        "sodium_randombytes_buf" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("randombytes_buf", &mut t)
        }
        "sodium_randombytes_uniform" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("randombytes_uniform", &mut t)
        }
        "sodium_randombytes_random16" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("randombytes_random16", &mut t)
        }
        "Sodium\\bin2hex" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("bin2hex", &mut t)
        }
        "Sodium\\compare" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("compare", &mut t)
        }
        "Sodium\\crypto_aead_chacha20poly1305_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            match compat::call("crypto_aead_chacha20poly1305_decrypt", &mut t) {
                Err(e) if e.class == "TypeError" || e.class == "SodiumException" => {
                    Ok(Ret::Bool(false))
                }
                other => other,
            }
        }
        "Sodium\\crypto_aead_chacha20poly1305_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_chacha20poly1305_encrypt", &mut t)
        }
        "Sodium\\crypto_aead_chacha20poly1305_ietf_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            match compat::call("crypto_aead_chacha20poly1305_ietf_decrypt", &mut t) {
                Err(e) if e.class == "TypeError" || e.class == "SodiumException" => {
                    Ok(Ret::Bool(false))
                }
                other => other,
            }
        }
        "Sodium\\crypto_aead_chacha20poly1305_ietf_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_chacha20poly1305_ietf_encrypt", &mut t)
        }
        "Sodium\\crypto_auth" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_auth", &mut t)
        }
        "Sodium\\crypto_auth_verify" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_auth_verify", &mut t)
        }
        "Sodium\\crypto_box" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_box", &mut t)
        }
        "Sodium\\crypto_box_keypair" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_box_keypair", &mut t)
        }
        "Sodium\\crypto_box_keypair_from_secretkey_and_publickey" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_box_keypair_from_secretkey_and_publickey", &mut t)
        }
        "Sodium\\crypto_box_open" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            match compat::call("crypto_box_open", &mut t) {
                Err(e) if e.class == "TypeError" || e.class == "SodiumException" => {
                    Ok(Ret::Bool(false))
                }
                other => other,
            }
        }
        "Sodium\\crypto_box_publickey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_box_publickey", &mut t)
        }
        "Sodium\\crypto_box_publickey_from_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_box_publickey_from_secretkey", &mut t)
        }
        "Sodium\\crypto_box_seal" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_box_seal", &mut t)
        }
        "Sodium\\crypto_box_seal_open" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            match compat::call("crypto_box_seal_open", &mut t) {
                Err(e) if e.class == "TypeError" || e.class == "SodiumException" => {
                    Ok(Ret::Bool(false))
                }
                other => other,
            }
        }
        "Sodium\\crypto_box_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_box_secretkey", &mut t)
        }
        "Sodium\\crypto_generichash" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Int(32)]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_generichash", &mut t)
        }
        "Sodium\\crypto_generichash_final" => {
            let a = fill(args, &[Value::Null, Value::Int(32)]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            let r = compat::call("crypto_generichash_final", &mut t);
            args[0] = t[0].clone();
            r
        }
        "Sodium\\crypto_generichash_init" => {
            let a = fill(args, &[Value::Null, Value::Int(32)]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_generichash_init", &mut t)
        }
        "Sodium\\crypto_generichash_update" => {
            let a = fill(args, &[Value::Null, Value::String(Vec::new())]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            let r = compat::call("crypto_generichash_update", &mut t).map(|_| Ret::Null);
            args[0] = t[0].clone();
            r
        }
        "Sodium\\crypto_kx" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                Value::Bool(true),
            ];
            compat::call("crypto_kx", &mut t)
        }
        "Sodium\\crypto_pwhash" => {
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
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                a[4].clone(),
            ];
            compat::call("crypto_pwhash", &mut t)
        }
        "Sodium\\crypto_pwhash_str" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_pwhash_str", &mut t)
        }
        "Sodium\\crypto_pwhash_str_verify" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_pwhash_str_verify", &mut t)
        }
        "Sodium\\crypto_pwhash_scryptsalsa208sha256" => {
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
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                a[4].clone(),
            ];
            compat::call("crypto_pwhash_scryptsalsa208sha256", &mut t)
        }
        "Sodium\\crypto_pwhash_scryptsalsa208sha256_str" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_pwhash_scryptsalsa208sha256_str", &mut t)
        }
        "Sodium\\crypto_pwhash_scryptsalsa208sha256_str_verify" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_pwhash_scryptsalsa208sha256_str_verify", &mut t)
        }
        "Sodium\\crypto_scalarmult" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_scalarmult", &mut t)
        }
        "Sodium\\crypto_scalarmult_base" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_scalarmult_base", &mut t)
        }
        "Sodium\\crypto_secretbox" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_secretbox", &mut t)
        }
        "Sodium\\crypto_secretbox_open" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            match compat::call("crypto_secretbox_open", &mut t) {
                Err(e) if e.class == "TypeError" || e.class == "SodiumException" => {
                    Ok(Ret::Bool(false))
                }
                other => other,
            }
        }
        "Sodium\\crypto_shorthash" => {
            let a = fill(args, &[Value::Null, Value::String(Vec::new())]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_shorthash", &mut t)
        }
        "Sodium\\crypto_sign" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_sign", &mut t)
        }
        "Sodium\\crypto_sign_detached" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("crypto_sign_detached", &mut t)
        }
        "Sodium\\crypto_sign_keypair" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_sign_keypair", &mut t)
        }
        "Sodium\\crypto_sign_open" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            match compat::call("crypto_sign_open", &mut t) {
                Err(e) if e.class == "TypeError" || e.class == "SodiumException" => {
                    Ok(Ret::Bool(false))
                }
                other => other,
            }
        }
        "Sodium\\crypto_sign_publickey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_publickey", &mut t)
        }
        "Sodium\\crypto_sign_publickey_from_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_publickey_from_secretkey", &mut t)
        }
        "Sodium\\crypto_sign_secretkey" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_secretkey", &mut t)
        }
        "Sodium\\crypto_sign_seed_keypair" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_seed_keypair", &mut t)
        }
        "Sodium\\crypto_sign_verify_detached" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_sign_verify_detached", &mut t)
        }
        "Sodium\\crypto_sign_ed25519_pk_to_curve25519" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_ed25519_pk_to_curve25519", &mut t)
        }
        "Sodium\\crypto_sign_ed25519_sk_to_curve25519" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("crypto_sign_ed25519_sk_to_curve25519", &mut t)
        }
        "Sodium\\crypto_stream" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_stream", &mut t)
        }
        "Sodium\\crypto_stream_xor" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone()];
            compat::call("crypto_stream_xor", &mut t)
        }
        "Sodium\\hex2bin" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("hex2bin", &mut t)
        }
        "Sodium\\memcmp" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone()];
            compat::call("memcmp", &mut t)
        }
        "Sodium\\memzero" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            let r = compat::call("memzero", &mut t).map(|_| Ret::Null);
            args[0] = t[0].clone();
            r
        }
        "Sodium\\randombytes_buf" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("randombytes_buf", &mut t)
        }
        "Sodium\\randombytes_uniform" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone()];
            compat::call("randombytes_uniform", &mut t)
        }
        "Sodium\\randombytes_random16" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("randombytes_random16", &mut t)
        }
        "sodium_crypto_core_ristretto255_add" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("ristretto255_add", &mut t)
        }
        "sodium_crypto_core_ristretto255_from_hash" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone(), Value::Bool(true)];
            compat::call("ristretto255_from_hash", &mut t)
        }
        "sodium_crypto_core_ristretto255_is_valid_point" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone(), Value::Bool(true)];
            compat::call("ristretto255_is_valid_point", &mut t)
        }
        "sodium_crypto_core_ristretto255_random" => {
            let a = fill(args, &[]);
            let mut t = vec![Value::Bool(true)];
            compat::call("ristretto255_random", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_add" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("ristretto255_scalar_add", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_complement" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone(), Value::Bool(true)];
            compat::call("ristretto255_scalar_complement", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_invert" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone(), Value::Bool(true)];
            compat::call("ristretto255_scalar_invert", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_mul" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("ristretto255_scalar_mul", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_negate" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone(), Value::Bool(true)];
            compat::call("ristretto255_scalar_negate", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_random" => {
            let a = fill(args, &[]);
            let mut t = vec![Value::Bool(true)];
            compat::call("ristretto255_scalar_random", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_reduce" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone(), Value::Bool(true)];
            compat::call("ristretto255_scalar_reduce", &mut t)
        }
        "sodium_crypto_core_ristretto255_scalar_sub" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("ristretto255_scalar_sub", &mut t)
        }
        "sodium_crypto_core_ristretto255_sub" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("ristretto255_sub", &mut t)
        }
        "sodium_crypto_scalarmult_ristretto255" => {
            let a = fill(args, &[Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), Value::Bool(true)];
            compat::call("scalarmult_ristretto255", &mut t)
        }
        "sodium_crypto_scalarmult_ristretto255_base" => {
            let a = fill(args, &[Value::Null]);
            let mut t = vec![a[0].clone(), Value::Bool(true)];
            compat::call("scalarmult_ristretto255_base", &mut t)
        }
        "sodium_crypto_stream_xchacha20" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), Value::Bool(true)];
            compat::call("crypto_stream_xchacha20", &mut t)
        }
        "sodium_crypto_stream_xchacha20_keygen" => {
            let a = fill(args, &[]);
            let mut t = vec![];
            compat::call("crypto_stream_xchacha20_keygen", &mut t)
        }
        "sodium_crypto_stream_xchacha20_xor" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), Value::Bool(true)];
            compat::call("crypto_stream_xchacha20_xor", &mut t)
        }
        "sodium_crypto_stream_xchacha20_xor_ic" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![
                a[0].clone(),
                a[1].clone(),
                a[2].clone(),
                a[3].clone(),
                Value::Bool(true),
            ];
            compat::call("crypto_stream_xchacha20_xor_ic", &mut t)
        }
        "sodium_crypto_aead_aegis128l_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_aegis128l_decrypt", &mut t)
        }
        "sodium_crypto_aead_aegis128l_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_aegis128l_encrypt", &mut t)
        }
        "sodium_crypto_aead_aegis256_decrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_aegis256_decrypt", &mut t)
        }
        "sodium_crypto_aead_aegis256_encrypt" => {
            let a = fill(args, &[Value::Null, Value::Null, Value::Null, Value::Null]);
            let mut t = vec![a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone()];
            compat::call("crypto_aead_aegis256_encrypt", &mut t)
        }
        other => Err(SodiumError::runtime(format!(
            "unknown polyfill function: {other}"
        ))),
    }
}

const TARGETS: &[(&str, &str)] = &[
    ("sodium_add", "add"),
    ("sodium_base642bin", "base642bin"),
    ("sodium_bin2base64", "bin2base64"),
    ("sodium_bin2hex", "bin2hex"),
    ("sodium_compare", "compare"),
    (
        "sodium_crypto_aead_chacha20poly1305_decrypt",
        "crypto_aead_chacha20poly1305_decrypt",
    ),
    (
        "sodium_crypto_aead_chacha20poly1305_encrypt",
        "crypto_aead_chacha20poly1305_encrypt",
    ),
    (
        "sodium_crypto_aead_chacha20poly1305_keygen",
        "crypto_aead_chacha20poly1305_keygen",
    ),
    (
        "sodium_crypto_aead_chacha20poly1305_ietf_decrypt",
        "crypto_aead_chacha20poly1305_ietf_decrypt",
    ),
    (
        "sodium_crypto_aead_chacha20poly1305_ietf_encrypt",
        "crypto_aead_chacha20poly1305_ietf_encrypt",
    ),
    (
        "sodium_crypto_aead_chacha20poly1305_ietf_keygen",
        "crypto_aead_chacha20poly1305_ietf_keygen",
    ),
    (
        "sodium_crypto_aead_xchacha20poly1305_ietf_decrypt",
        "crypto_aead_xchacha20poly1305_ietf_decrypt",
    ),
    (
        "sodium_crypto_aead_xchacha20poly1305_ietf_encrypt",
        "crypto_aead_xchacha20poly1305_ietf_encrypt",
    ),
    (
        "sodium_crypto_aead_xchacha20poly1305_ietf_keygen",
        "crypto_aead_xchacha20poly1305_ietf_keygen",
    ),
    ("sodium_crypto_auth", "crypto_auth"),
    ("sodium_crypto_auth_keygen", "crypto_auth_keygen"),
    ("sodium_crypto_auth_verify", "crypto_auth_verify"),
    ("sodium_crypto_box", "crypto_box"),
    ("sodium_crypto_box_keypair", "crypto_box_keypair"),
    (
        "sodium_crypto_box_keypair_from_secretkey_and_publickey",
        "crypto_box_keypair_from_secretkey_and_publickey",
    ),
    ("sodium_crypto_box_open", "crypto_box_open"),
    ("sodium_crypto_box_publickey", "crypto_box_publickey"),
    (
        "sodium_crypto_box_publickey_from_secretkey",
        "crypto_box_publickey_from_secretkey",
    ),
    ("sodium_crypto_box_seal", "crypto_box_seal"),
    ("sodium_crypto_box_seal_open", "crypto_box_seal_open"),
    ("sodium_crypto_box_secretkey", "crypto_box_secretkey"),
    ("sodium_crypto_box_seed_keypair", "crypto_box_seed_keypair"),
    ("sodium_crypto_generichash", "crypto_generichash"),
    (
        "sodium_crypto_generichash_final",
        "crypto_generichash_final",
    ),
    ("sodium_crypto_generichash_init", "crypto_generichash_init"),
    (
        "sodium_crypto_generichash_keygen",
        "crypto_generichash_keygen",
    ),
    (
        "sodium_crypto_generichash_update",
        "crypto_generichash_update",
    ),
    ("sodium_crypto_kdf_keygen", "crypto_kdf_keygen"),
    (
        "sodium_crypto_kdf_derive_from_key",
        "crypto_kdf_derive_from_key",
    ),
    ("sodium_crypto_kx", "crypto_kx"),
    ("sodium_crypto_kx_seed_keypair", "crypto_kx_seed_keypair"),
    ("sodium_crypto_kx_keypair", "crypto_kx_keypair"),
    (
        "sodium_crypto_kx_client_session_keys",
        "crypto_kx_client_session_keys",
    ),
    (
        "sodium_crypto_kx_server_session_keys",
        "crypto_kx_server_session_keys",
    ),
    ("sodium_crypto_kx_secretkey", "crypto_kx_secretkey"),
    ("sodium_crypto_kx_publickey", "crypto_kx_publickey"),
    ("sodium_crypto_pwhash", "crypto_pwhash"),
    ("sodium_crypto_pwhash_str", "crypto_pwhash_str"),
    (
        "sodium_crypto_pwhash_str_needs_rehash",
        "crypto_pwhash_str_needs_rehash",
    ),
    (
        "sodium_crypto_pwhash_str_verify",
        "crypto_pwhash_str_verify",
    ),
    (
        "sodium_crypto_pwhash_scryptsalsa208sha256",
        "crypto_pwhash_scryptsalsa208sha256",
    ),
    (
        "sodium_crypto_pwhash_scryptsalsa208sha256_str",
        "crypto_pwhash_scryptsalsa208sha256_str",
    ),
    (
        "sodium_crypto_pwhash_scryptsalsa208sha256_str_verify",
        "crypto_pwhash_scryptsalsa208sha256_str_verify",
    ),
    ("sodium_crypto_scalarmult", "crypto_scalarmult"),
    ("sodium_crypto_scalarmult_base", "crypto_scalarmult_base"),
    ("sodium_crypto_secretbox", "crypto_secretbox"),
    ("sodium_crypto_secretbox_keygen", "crypto_secretbox_keygen"),
    ("sodium_crypto_secretbox_open", "crypto_secretbox_open"),
    (
        "sodium_crypto_secretstream_xchacha20poly1305_init_push",
        "crypto_secretstream_xchacha20poly1305_init_push",
    ),
    (
        "sodium_crypto_secretstream_xchacha20poly1305_push",
        "crypto_secretstream_xchacha20poly1305_push",
    ),
    (
        "sodium_crypto_secretstream_xchacha20poly1305_init_pull",
        "crypto_secretstream_xchacha20poly1305_init_pull",
    ),
    (
        "sodium_crypto_secretstream_xchacha20poly1305_pull",
        "crypto_secretstream_xchacha20poly1305_pull",
    ),
    (
        "sodium_crypto_secretstream_xchacha20poly1305_rekey",
        "crypto_secretstream_xchacha20poly1305_rekey",
    ),
    (
        "sodium_crypto_secretstream_xchacha20poly1305_keygen",
        "crypto_secretstream_xchacha20poly1305_keygen",
    ),
    ("sodium_crypto_shorthash", "crypto_shorthash"),
    ("sodium_crypto_shorthash_keygen", "crypto_shorthash_keygen"),
    ("sodium_crypto_sign", "crypto_sign"),
    ("sodium_crypto_sign_detached", "crypto_sign_detached"),
    (
        "sodium_crypto_sign_keypair_from_secretkey_and_publickey",
        "crypto_sign_keypair_from_secretkey_and_publickey",
    ),
    ("sodium_crypto_sign_keypair", "crypto_sign_keypair"),
    ("sodium_crypto_sign_open", "crypto_sign_open"),
    ("sodium_crypto_sign_publickey", "crypto_sign_publickey"),
    (
        "sodium_crypto_sign_publickey_from_secretkey",
        "crypto_sign_publickey_from_secretkey",
    ),
    ("sodium_crypto_sign_secretkey", "crypto_sign_secretkey"),
    (
        "sodium_crypto_sign_seed_keypair",
        "crypto_sign_seed_keypair",
    ),
    (
        "sodium_crypto_sign_verify_detached",
        "crypto_sign_verify_detached",
    ),
    (
        "sodium_crypto_sign_ed25519_pk_to_curve25519",
        "crypto_sign_ed25519_pk_to_curve25519",
    ),
    (
        "sodium_crypto_sign_ed25519_sk_to_curve25519",
        "crypto_sign_ed25519_sk_to_curve25519",
    ),
    ("sodium_crypto_stream", "crypto_stream"),
    ("sodium_crypto_stream_keygen", "crypto_stream_keygen"),
    ("sodium_crypto_stream_xor", "crypto_stream_xor"),
    ("sodium_hex2bin", "hex2bin"),
    ("sodium_increment", "increment"),
    ("sodium_library_version_major", "library_version_major"),
    ("sodium_library_version_minor", "library_version_minor"),
    ("sodium_version_string", "version_string"),
    ("sodium_memcmp", "memcmp"),
    ("sodium_memzero", "memzero"),
    ("sodium_pad", "pad"),
    ("sodium_unpad", "unpad"),
    ("sodium_randombytes_buf", "randombytes_buf"),
    ("sodium_randombytes_uniform", "randombytes_uniform"),
    ("sodium_randombytes_random16", "randombytes_random16"),
    ("Sodium\\bin2hex", "bin2hex"),
    ("Sodium\\compare", "compare"),
    (
        "Sodium\\crypto_aead_chacha20poly1305_decrypt",
        "crypto_aead_chacha20poly1305_decrypt",
    ),
    (
        "Sodium\\crypto_aead_chacha20poly1305_encrypt",
        "crypto_aead_chacha20poly1305_encrypt",
    ),
    (
        "Sodium\\crypto_aead_chacha20poly1305_ietf_decrypt",
        "crypto_aead_chacha20poly1305_ietf_decrypt",
    ),
    (
        "Sodium\\crypto_aead_chacha20poly1305_ietf_encrypt",
        "crypto_aead_chacha20poly1305_ietf_encrypt",
    ),
    ("Sodium\\crypto_auth", "crypto_auth"),
    ("Sodium\\crypto_auth_verify", "crypto_auth_verify"),
    ("Sodium\\crypto_box", "crypto_box"),
    ("Sodium\\crypto_box_keypair", "crypto_box_keypair"),
    (
        "Sodium\\crypto_box_keypair_from_secretkey_and_publickey",
        "crypto_box_keypair_from_secretkey_and_publickey",
    ),
    ("Sodium\\crypto_box_open", "crypto_box_open"),
    ("Sodium\\crypto_box_publickey", "crypto_box_publickey"),
    (
        "Sodium\\crypto_box_publickey_from_secretkey",
        "crypto_box_publickey_from_secretkey",
    ),
    ("Sodium\\crypto_box_seal", "crypto_box_seal"),
    ("Sodium\\crypto_box_seal_open", "crypto_box_seal_open"),
    ("Sodium\\crypto_box_secretkey", "crypto_box_secretkey"),
    ("Sodium\\crypto_generichash", "crypto_generichash"),
    (
        "Sodium\\crypto_generichash_final",
        "crypto_generichash_final",
    ),
    ("Sodium\\crypto_generichash_init", "crypto_generichash_init"),
    (
        "Sodium\\crypto_generichash_update",
        "crypto_generichash_update",
    ),
    ("Sodium\\crypto_kx", "crypto_kx"),
    ("Sodium\\crypto_pwhash", "crypto_pwhash"),
    ("Sodium\\crypto_pwhash_str", "crypto_pwhash_str"),
    (
        "Sodium\\crypto_pwhash_str_verify",
        "crypto_pwhash_str_verify",
    ),
    (
        "Sodium\\crypto_pwhash_scryptsalsa208sha256",
        "crypto_pwhash_scryptsalsa208sha256",
    ),
    (
        "Sodium\\crypto_pwhash_scryptsalsa208sha256_str",
        "crypto_pwhash_scryptsalsa208sha256_str",
    ),
    (
        "Sodium\\crypto_pwhash_scryptsalsa208sha256_str_verify",
        "crypto_pwhash_scryptsalsa208sha256_str_verify",
    ),
    ("Sodium\\crypto_scalarmult", "crypto_scalarmult"),
    ("Sodium\\crypto_scalarmult_base", "crypto_scalarmult_base"),
    ("Sodium\\crypto_secretbox", "crypto_secretbox"),
    ("Sodium\\crypto_secretbox_open", "crypto_secretbox_open"),
    ("Sodium\\crypto_shorthash", "crypto_shorthash"),
    ("Sodium\\crypto_sign", "crypto_sign"),
    ("Sodium\\crypto_sign_detached", "crypto_sign_detached"),
    ("Sodium\\crypto_sign_keypair", "crypto_sign_keypair"),
    ("Sodium\\crypto_sign_open", "crypto_sign_open"),
    ("Sodium\\crypto_sign_publickey", "crypto_sign_publickey"),
    (
        "Sodium\\crypto_sign_publickey_from_secretkey",
        "crypto_sign_publickey_from_secretkey",
    ),
    ("Sodium\\crypto_sign_secretkey", "crypto_sign_secretkey"),
    (
        "Sodium\\crypto_sign_seed_keypair",
        "crypto_sign_seed_keypair",
    ),
    (
        "Sodium\\crypto_sign_verify_detached",
        "crypto_sign_verify_detached",
    ),
    (
        "Sodium\\crypto_sign_ed25519_pk_to_curve25519",
        "crypto_sign_ed25519_pk_to_curve25519",
    ),
    (
        "Sodium\\crypto_sign_ed25519_sk_to_curve25519",
        "crypto_sign_ed25519_sk_to_curve25519",
    ),
    ("Sodium\\crypto_stream", "crypto_stream"),
    ("Sodium\\crypto_stream_xor", "crypto_stream_xor"),
    ("Sodium\\hex2bin", "hex2bin"),
    ("Sodium\\memcmp", "memcmp"),
    ("Sodium\\memzero", "memzero"),
    ("Sodium\\randombytes_buf", "randombytes_buf"),
    ("Sodium\\randombytes_uniform", "randombytes_uniform"),
    ("Sodium\\randombytes_random16", "randombytes_random16"),
    ("sodium_crypto_core_ristretto255_add", "ristretto255_add"),
    (
        "sodium_crypto_core_ristretto255_from_hash",
        "ristretto255_from_hash",
    ),
    (
        "sodium_crypto_core_ristretto255_is_valid_point",
        "ristretto255_is_valid_point",
    ),
    (
        "sodium_crypto_core_ristretto255_random",
        "ristretto255_random",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_add",
        "ristretto255_scalar_add",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_complement",
        "ristretto255_scalar_complement",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_invert",
        "ristretto255_scalar_invert",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_mul",
        "ristretto255_scalar_mul",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_negate",
        "ristretto255_scalar_negate",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_random",
        "ristretto255_scalar_random",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_reduce",
        "ristretto255_scalar_reduce",
    ),
    (
        "sodium_crypto_core_ristretto255_scalar_sub",
        "ristretto255_scalar_sub",
    ),
    ("sodium_crypto_core_ristretto255_sub", "ristretto255_sub"),
    (
        "sodium_crypto_scalarmult_ristretto255",
        "scalarmult_ristretto255",
    ),
    (
        "sodium_crypto_scalarmult_ristretto255_base",
        "scalarmult_ristretto255_base",
    ),
    ("sodium_crypto_stream_xchacha20", "crypto_stream_xchacha20"),
    (
        "sodium_crypto_stream_xchacha20_keygen",
        "crypto_stream_xchacha20_keygen",
    ),
    (
        "sodium_crypto_stream_xchacha20_xor",
        "crypto_stream_xchacha20_xor",
    ),
    (
        "sodium_crypto_stream_xchacha20_xor_ic",
        "crypto_stream_xchacha20_xor_ic",
    ),
    (
        "sodium_crypto_aead_aegis128l_decrypt",
        "crypto_aead_aegis128l_decrypt",
    ),
    (
        "sodium_crypto_aead_aegis128l_encrypt",
        "crypto_aead_aegis128l_encrypt",
    ),
    (
        "sodium_crypto_aead_aegis256_decrypt",
        "crypto_aead_aegis256_decrypt",
    ),
    (
        "sodium_crypto_aead_aegis256_encrypt",
        "crypto_aead_aegis256_encrypt",
    ),
    (
        "sodium_crypto_aead_aes256gcm_is_available",
        "crypto_aead_aes256gcm_is_available",
    ),
    (
        "sodium_crypto_aead_aes256gcm_encrypt",
        "crypto_aead_aes256gcm_encrypt",
    ),
    (
        "sodium_crypto_aead_aes256gcm_decrypt",
        "crypto_aead_aes256gcm_decrypt",
    ),
    (
        "Sodium\\crypto_aead_aes256gcm_is_available",
        "crypto_aead_aes256gcm_is_available",
    ),
    (
        "Sodium\\crypto_aead_aes256gcm_encrypt",
        "crypto_aead_aes256gcm_encrypt",
    ),
    (
        "Sodium\\crypto_aead_aes256gcm_decrypt",
        "crypto_aead_aes256gcm_decrypt",
    ),
];
