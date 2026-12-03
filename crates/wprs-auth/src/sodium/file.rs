//! Port of `ParagonIE_Sodium_File` (`wp-includes/sodium_compat/src/File.php`).
//!
//! Streaming file encryption/decryption, sealing, BLAKE2b hashing, and Ed25519
//! signing/verification matching the pinned PHP `sodium_compat` implementation
//! byte-for-byte, including exact exception types and messages.
use super::blake2b::Blake2bContext;
use super::crypto::{
    self, BOX_KEYPAIRBYTES, ONETIMEAUTH_POLY1305_KEYBYTES, SECRETBOX_XSALSA20POLY1305_ZEROBYTES,
};
use super::curve25519_ge::{
    ge_double_scalarmult_vartime, ge_frombytes_negate_vartime, ge_p3_tobytes, ge_scalarmult_base,
    ge_tobytes, sc_muladd, sc_reduce,
};
use super::ed25519::{check_s_lt_l, is_on_main_subgroup, small_order};
use super::poly1305::Poly1305State;
use super::salsa20::{hsalsa20_bytes, salsa20_bytes, salsa20_xor_bytes, salsa20_xor_ic_bytes};
use super::{SodiumError, php_gettype, util};
use sha2::{Digest, Sha512};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use wprs_php::Value;

pub const BUFFER_SIZE: usize = 8192;

const CRYPTO_BOX_NONCEBYTES: usize = 24;
const CRYPTO_BOX_PUBLICKEYBYTES: usize = 32;
const CRYPTO_SECRETBOX_NONCEBYTES: usize = 24;
const CRYPTO_SECRETBOX_KEYBYTES: usize = 32;
const CRYPTO_SECRETBOX_MACBYTES: usize = 16;
const CRYPTO_GENERICHASH_KEYBYTES_MIN: usize = 16;
const CRYPTO_GENERICHASH_KEYBYTES_MAX: usize = 64;
const CRYPTO_GENERICHASH_BYTES_MIN: i64 = 16;
const CRYPTO_GENERICHASH_BYTES_MAX: i64 = 64;
const CRYPTO_SIGN_SECRETKEYBYTES: usize = 64;
const CRYPTO_SIGN_PUBLICKEYBYTES: usize = 32;
const CRYPTO_SIGN_BYTES: usize = 64;

fn expect_string(v: &Value, arg: usize) -> Result<&[u8], SodiumError> {
    match v {
        Value::String(b) => Ok(b),
        other => Err(SodiumError::type_error(format!(
            "Argument {arg} must be a string, {} given.",
            php_gettype(other)
        ))),
    }
}

fn expect_string_double_dot(v: &Value, arg: usize) -> Result<&[u8], SodiumError> {
    match v {
        Value::String(b) => Ok(b),
        other => Err(SodiumError::type_error(format!(
            "Argument {arg} must be a string, {} given..",
            php_gettype(other)
        ))),
    }
}

fn path_from_bytes(bytes: &[u8]) -> Result<&Path, SodiumError> {
    if bytes.contains(&0) {
        return Err(SodiumError::sodium("Input file does not exist"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(Path::new(std::ffi::OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(bytes)
            .map(Path::new)
            .map_err(|_| SodiumError::sodium("Input file does not exist"))
    }
}

fn read_chunk<R: Read>(r: &mut R, max: usize) -> Result<Vec<u8>, SodiumError> {
    let mut buf = vec![0u8; max];
    let mut filled = 0;
    while filled < max {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(_) => return Err(SodiumError::sodium("Could not read input file")),
        }
    }
    buf.truncate(filled);
    Ok(buf)
}

/// `ParagonIE_Sodium_File::ftell( $resource )`.
pub fn ftell<S: Seek>(stream: &mut S) -> Result<i64, SodiumError> {
    stream
        .stream_position()
        .map(|p| p as i64)
        .map_err(|_| SodiumError::sodium("ftell() returned false"))
}

/// `ParagonIE_Sodium_File::box( $inputFile, $outputFile, $nonce, $keyPair )`.
pub fn box_file(
    input_file: &Value,
    output_file: &Value,
    nonce: &Value,
    key_pair: &Value,
) -> Result<bool, SodiumError> {
    let in_b = expect_string(input_file, 1)?;
    let out_b = expect_string(output_file, 2)?;
    let nonce_b = expect_string(nonce, 3)?;
    let kp_b = expect_string(key_pair, 4)?;
    if nonce_b.len() != CRYPTO_BOX_NONCEBYTES {
        return Err(SodiumError::type_error(
            "Argument 3 must be CRYPTO_BOX_NONCEBYTES bytes",
        ));
    }
    if kp_b.len() != BOX_KEYPAIRBYTES {
        return Err(SodiumError::type_error(
            "Argument 4 must be CRYPTO_BOX_KEYPAIRBYTES bytes",
        ));
    }
    let in_path =
        path_from_bytes(in_b).map_err(|_| SodiumError::sodium("Could not obtain the file size"))?;
    let size = std::fs::metadata(in_path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut ifp = File::open(in_path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;
    let out_path = path_from_bytes(out_b)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    let mut ofp = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(out_path)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    box_encrypt(&mut ifp, &mut ofp, size, nonce_b, kp_b)
}

/// `ParagonIE_Sodium_File::box_open( $inputFile, $outputFile, $nonce, $keypair )`.
pub fn box_open_file(
    input_file: &Value,
    output_file: &Value,
    nonce: &Value,
    keypair: &Value,
) -> Result<bool, SodiumError> {
    let in_b = expect_string(input_file, 1)?;
    let out_b = expect_string(output_file, 2)?;
    let nonce_b = expect_string(nonce, 3)?;
    let kp_b = expect_string(keypair, 4)?;
    if nonce_b.len() != CRYPTO_BOX_NONCEBYTES {
        // Matches upstream PHP typo ("Argument 4").
        return Err(SodiumError::type_error(
            "Argument 4 must be CRYPTO_BOX_NONCEBYTES bytes",
        ));
    }
    if kp_b.len() != BOX_KEYPAIRBYTES {
        return Err(SodiumError::type_error(
            "Argument 4 must be CRYPTO_BOX_KEYPAIRBYTES bytes",
        ));
    }
    let in_path = path_from_bytes(in_b)?;
    if !in_path.exists() {
        return Err(SodiumError::sodium("Input file does not exist"));
    }
    let size = std::fs::metadata(in_path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut ifp = File::open(in_path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;
    let out_path = path_from_bytes(out_b)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    let mut ofp = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(out_path)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    box_decrypt(&mut ifp, &mut ofp, size, nonce_b, kp_b)
}

/// `ParagonIE_Sodium_File::box_seal( $inputFile, $outputFile, $publicKey )`.
pub fn box_seal_file(
    input_file: &Value,
    output_file: &Value,
    public_key: &Value,
) -> Result<bool, SodiumError> {
    let in_b = expect_string(input_file, 1)?;
    let out_b = expect_string(output_file, 2)?;
    let pk_b = expect_string(public_key, 3)?;
    if pk_b.len() != CRYPTO_BOX_PUBLICKEYBYTES {
        return Err(SodiumError::type_error(
            "Argument 3 must be CRYPTO_BOX_PUBLICKEYBYTES bytes",
        ));
    }
    let in_path = path_from_bytes(in_b)?;
    if !in_path.exists() {
        return Err(SodiumError::sodium("Input file does not exist"));
    }
    let size = std::fs::metadata(in_path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut ifp = File::open(in_path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;
    let out_path = path_from_bytes(out_b)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    let mut ofp = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(out_path)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;

    let eph_kp = crypto::box_keypair()?;
    let eph_sk = crypto::box_secretkey(&eph_kp)?;
    let eph_pk = crypto::box_publickey(&eph_kp)?;
    let msg_kp = crypto::box_keypair_from_secretkey_and_publickey(&eph_sk, pk_b);

    let mut ctx = Blake2bContext::init(None, 24, None, None)?;
    ctx.update(&[eph_pk.as_slice(), pk_b].concat())?;
    let nonce = ctx.finish(24)?;

    ofp.write_all(&eph_pk)
        .map_err(|_| SodiumError::sodium("Could not write to output file"))?;

    box_encrypt(&mut ifp, &mut ofp, size, &nonce, &msg_kp)
}

/// `ParagonIE_Sodium_File::box_seal_open( $inputFile, $outputFile, $ecdhKeypair )`.
pub fn box_seal_open_file(
    input_file: &Value,
    output_file: &Value,
    ecdh_keypair: &Value,
) -> Result<bool, SodiumError> {
    let in_b = expect_string(input_file, 1)?;
    let out_b = expect_string(output_file, 2)?;
    let kp_b = expect_string(ecdh_keypair, 3)?;
    if kp_b.len() != BOX_KEYPAIRBYTES {
        return Err(SodiumError::type_error(
            "Argument 3 must be CRYPTO_BOX_KEYPAIRBYTES bytes",
        ));
    }
    let pk = crypto::box_publickey(kp_b)?;
    let sk = crypto::box_secretkey(kp_b)?;

    let in_path = path_from_bytes(in_b)?;
    if !in_path.exists() {
        return Err(SodiumError::sodium("Input file does not exist"));
    }
    let size = std::fs::metadata(in_path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut ifp = File::open(in_path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;
    let out_path = path_from_bytes(out_b)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    let mut ofp = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(out_path)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;

    let eph_pk = read_chunk(&mut ifp, CRYPTO_BOX_PUBLICKEYBYTES)?;
    if eph_pk.len() != CRYPTO_BOX_PUBLICKEYBYTES {
        return Err(SodiumError::sodium(
            "Could not read public key from sealed file",
        ));
    }
    let mut ctx = Blake2bContext::init(None, 24, None, None)?;
    ctx.update(&[eph_pk.as_slice(), &pk].concat())?;
    let nonce = ctx.finish(24)?;
    let msg_kp = crypto::box_keypair_from_secretkey_and_publickey(&sk, &eph_pk);

    box_decrypt(&mut ifp, &mut ofp, size, &nonce, &msg_kp)
}

/// `ParagonIE_Sodium_File::generichash( $filePath, $key = '', $outputLength = 32 )`.
pub fn generichash(
    file_path: &Value,
    key: &Value,
    output_length: &Value,
) -> Result<Vec<u8>, SodiumError> {
    let path_b = expect_string(file_path, 1)?;
    let key_b: &[u8] = match key {
        Value::String(b) => b,
        Value::Null => &[],
        other => {
            return Err(SodiumError::type_error(format!(
                "Argument 2 must be a string, {} given.",
                php_gettype(other)
            )));
        }
    };
    let out_len: i64 = match output_length {
        Value::Int(i) => *i,
        Value::Float(f) => *f as i64,
        Value::String(b)
            if std::str::from_utf8(b).is_ok_and(|s| s.trim().parse::<f64>().is_ok()) =>
        {
            std::str::from_utf8(b)
                .unwrap()
                .trim()
                .parse::<f64>()
                .unwrap() as i64
        }
        other => {
            return Err(SodiumError::type_error(format!(
                "Argument 3 must be an integer, {} given.",
                php_gettype(other)
            )));
        }
    };
    // PHP !empty($key): "0" is empty!
    let key_empty = key_b.is_empty() || key_b == b"0";
    if !key_empty {
        if key_b.len() < CRYPTO_GENERICHASH_KEYBYTES_MIN {
            return Err(SodiumError::type_error(
                "Argument 2 must be at least CRYPTO_GENERICHASH_KEYBYTES_MIN bytes",
            ));
        }
        if key_b.len() > CRYPTO_GENERICHASH_KEYBYTES_MAX {
            return Err(SodiumError::type_error(
                "Argument 2 must be at most CRYPTO_GENERICHASH_KEYBYTES_MAX bytes",
            ));
        }
    }
    if out_len < CRYPTO_GENERICHASH_BYTES_MIN {
        return Err(SodiumError::sodium(
            "Argument 3 must be at least CRYPTO_GENERICHASH_BYTES_MIN",
        ));
    }
    if out_len > CRYPTO_GENERICHASH_BYTES_MAX {
        // Matches upstream PHP message ("at least").
        return Err(SodiumError::sodium(
            "Argument 3 must be at least CRYPTO_GENERICHASH_BYTES_MAX",
        ));
    }
    let path = path_from_bytes(path_b).map_err(|_| SodiumError::sodium("File does not exist"))?;
    if !path.exists() {
        return Err(SodiumError::sodium("File does not exist"));
    }
    let mut size = std::fs::metadata(path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as usize;
    let mut fp = File::open(path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;
    let key_opt = if key_b.is_empty() { None } else { Some(key_b) };
    let mut ctx = Blake2bContext::init(key_opt, out_len as usize, None, None)?;
    while size > 0 {
        let block_size = size.min(64);
        let chunk = read_chunk(&mut fp, block_size)?;
        ctx.update(&chunk)?;
        size -= block_size;
    }
    ctx.finish(out_len as usize)
}

/// `ParagonIE_Sodium_File::secretbox( $inputFile, $outputFile, $nonce, $key )`.
pub fn secretbox(
    input_file: &Value,
    output_file: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<bool, SodiumError> {
    let in_b = expect_string_double_dot(input_file, 1)?;
    let out_b = expect_string(output_file, 2)?;
    let nonce_b = expect_string(nonce, 3)?;
    if nonce_b.len() != CRYPTO_SECRETBOX_NONCEBYTES {
        return Err(SodiumError::type_error(
            "Argument 3 must be CRYPTO_SECRETBOX_NONCEBYTES bytes",
        ));
    }
    let key_b = expect_string(key, 4)?;
    if key_b.len() != CRYPTO_SECRETBOX_KEYBYTES {
        return Err(SodiumError::type_error(
            "Argument 4 must be CRYPTO_SECRETBOX_KEYBYTES bytes",
        ));
    }
    let in_path = path_from_bytes(in_b)?;
    if !in_path.exists() {
        return Err(SodiumError::sodium("Input file does not exist"));
    }
    let size = std::fs::metadata(in_path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut ifp = File::open(in_path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;
    let out_path = path_from_bytes(out_b)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    let mut ofp = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(out_path)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    secretbox_encrypt(&mut ifp, &mut ofp, size, nonce_b, key_b)
}

/// `ParagonIE_Sodium_File::secretbox_open( $inputFile, $outputFile, $nonce, $key )`.
pub fn secretbox_open(
    input_file: &Value,
    output_file: &Value,
    nonce: &Value,
    key: &Value,
) -> Result<bool, SodiumError> {
    let in_b = expect_string(input_file, 1)?;
    let out_b = expect_string(output_file, 2)?;
    let nonce_b = expect_string(nonce, 3)?;
    let key_b = expect_string(key, 4)?;
    if nonce_b.len() != CRYPTO_SECRETBOX_NONCEBYTES {
        return Err(SodiumError::type_error(
            "Argument 3 must be CRYPTO_SECRETBOX_NONCEBYTES bytes",
        ));
    }
    if key_b.len() != CRYPTO_SECRETBOX_KEYBYTES {
        return Err(SodiumError::type_error(
            "Argument 4 must be CRYPTO_SECRETBOX_KEYBYTES bytes",
        ));
    }
    let in_path = path_from_bytes(in_b)?;
    if !in_path.exists() {
        return Err(SodiumError::sodium("Input file does not exist"));
    }
    let size = std::fs::metadata(in_path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut ifp = File::open(in_path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;
    let out_path = path_from_bytes(out_b)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    let mut ofp = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(out_path)
        .map_err(|_| SodiumError::sodium("Could not open output file for writing"))?;
    secretbox_decrypt(&mut ifp, &mut ofp, size, nonce_b, key_b)
}

/// `ParagonIE_Sodium_File::updateHashWithFile( $hash, $fp, $size = 0 )`.
pub fn update_hash_with_file<R: Read + Seek>(
    hash: &mut Sha512,
    fp: &mut R,
    size: i64,
) -> Result<(), SodiumError> {
    let orig_pos = ftell(fp)?;
    fp.seek(SeekFrom::Start(0))
        .map_err(|_| SodiumError::sodium("Unexpected error reading from file."))?;
    let mut i: i64 = 0;
    while i < size {
        let to_read = if (size - i) > BUFFER_SIZE as i64 {
            (size - i) as usize
        } else {
            BUFFER_SIZE
        };
        let chunk = read_chunk(fp, to_read)
            .map_err(|_| SodiumError::sodium("Unexpected error reading from file."))?;
        hash.update(&chunk);
        i += BUFFER_SIZE as i64;
    }
    let _ = fp.seek(SeekFrom::Start(orig_pos as u64));
    Ok(())
}

/// Helper for vector tests: runs `update_hash_with_file` on a fresh SHA-512 context.
pub fn sha512_with_file<R: Read + Seek>(fp: &mut R, size: i64) -> Result<Vec<u8>, SodiumError> {
    let mut hs = Sha512::new();
    update_hash_with_file(&mut hs, fp, size)?;
    Ok(hs.finalize().to_vec())
}

fn sign_impl(
    file_path: &[u8],
    secret_key: &[u8],
    check_exists: bool,
) -> Result<Vec<u8>, SodiumError> {
    let path = path_from_bytes(file_path).map_err(|_| {
        if check_exists {
            SodiumError::sodium("File does not exist")
        } else {
            SodiumError::sodium("Could not obtain the file size")
        }
    })?;
    if check_exists && !path.exists() {
        return Err(SodiumError::sodium("File does not exist"));
    }
    let size = std::fs::metadata(path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut fp = File::open(path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;

    let mut az = Sha512::digest(&secret_key[0..32]).to_vec();
    az[0] &= 248;
    az[31] = (az[31] & 63) | 64;

    let mut hs = Sha512::new();
    hs.update(&az[32..64]);
    update_hash_with_file(&mut hs, &mut fp, size)?;
    let nonce_hash = hs.finalize().to_vec();

    let pk = &secret_key[32..64];
    let mut nonce = sc_reduce(&nonce_hash)?;
    nonce.extend_from_slice(&nonce_hash[32..]);

    let sig_p3 = ge_scalarmult_base(&nonce)?;
    let sig_r = ge_p3_tobytes(&sig_p3);

    let mut hs2 = Sha512::new();
    hs2.update(sig_r);
    hs2.update(pk);
    update_hash_with_file(&mut hs2, &mut fp, size)?;
    let hram_hash = hs2.finalize().to_vec();

    let hram = sc_reduce(&hram_hash)?;
    let sig_after = sc_muladd(&hram, &az, &nonce)?;

    let mut sig = Vec::with_capacity(64);
    sig.extend_from_slice(&sig_r);
    sig.extend_from_slice(&sig_after[0..32]);
    Ok(sig)
}

/// `ParagonIE_Sodium_File::sign( $filePath, $secretKey )`.
pub fn sign(file_path: &Value, secret_key: &Value) -> Result<Vec<u8>, SodiumError> {
    let path_b = expect_string(file_path, 1)?;
    let sk_b = expect_string(secret_key, 2)?;
    if sk_b.len() != CRYPTO_SIGN_SECRETKEYBYTES {
        return Err(SodiumError::type_error(
            "Argument 2 must be CRYPTO_SIGN_SECRETKEYBYTES bytes",
        ));
    }
    sign_impl(path_b, sk_b, true)
}

/// `ParagonIE_Sodium_File::sign_core32( $filePath, $secretKey )`.
pub fn sign_core32(file_path: &[u8], secret_key: &[u8]) -> Result<Vec<u8>, SodiumError> {
    sign_impl(file_path, secret_key, false)
}

fn verify_impl(
    sig: &[u8],
    file_path: &[u8],
    public_key: &[u8],
    core32: bool,
) -> Result<bool, SodiumError> {
    if core32 {
        if check_s_lt_l(&sig[32..64])? {
            return Err(SodiumError::sodium("S < L - Invalid signature"));
        }
    } else if (sig[63] & 240) != 0 && check_s_lt_l(&sig[32..64])? {
        return Err(SodiumError::sodium("S < L - Invalid signature"));
    }
    if small_order(sig)? {
        return Err(SodiumError::sodium("Signature is on too small of an order"));
    }
    if (sig[63] & 224) != 0 {
        return Err(SodiumError::sodium("Invalid signature"));
    }
    let mut d = 0u8;
    for &b in &public_key[0..32] {
        d |= b;
    }
    if d == 0 {
        return Err(SodiumError::sodium("All zero public key"));
    }

    let path =
        path_from_bytes(file_path).map_err(|_| SodiumError::sodium("File does not exist"))?;
    if !path.exists() {
        return Err(SodiumError::sodium("File does not exist"));
    }
    let size = std::fs::metadata(path)
        .map_err(|_| SodiumError::sodium("Could not obtain the file size"))?
        .len() as i64;
    let mut fp = File::open(path)
        .map_err(|_| SodiumError::sodium("Could not open input file for reading"))?;

    if small_order(public_key)? {
        return Err(SodiumError::sodium("Public key has small order"));
    }
    let a = ge_frombytes_negate_vartime(public_key)?;
    if !is_on_main_subgroup(&a) {
        return Err(SodiumError::sodium(
            "Public key is not on a member of the main subgroup",
        ));
    }

    let mut hs = Sha512::new();
    hs.update(&sig[0..32]);
    hs.update(&public_key[0..32]);
    update_hash_with_file(&mut hs, &mut fp, size)?;
    let h_digest = hs.finalize().to_vec();

    let mut h = sc_reduce(&h_digest)?;
    h.extend_from_slice(&h_digest[32..]);

    let r = ge_double_scalarmult_vartime(&h, &a, &sig[32..])?;
    let rcheck = ge_tobytes(&r);
    util::verify_32(
        &Value::String(rcheck.to_vec()),
        &Value::String(sig[0..32].to_vec()),
    )
}

/// `ParagonIE_Sodium_File::verify( $sig, $filePath, $publicKey )`.
pub fn verify(sig: &Value, file_path: &Value, public_key: &Value) -> Result<bool, SodiumError> {
    let sig_b = expect_string(sig, 1)?;
    let path_b = expect_string(file_path, 2)?;
    let pk_b = expect_string(public_key, 3)?;
    if sig_b.len() != CRYPTO_SIGN_BYTES {
        return Err(SodiumError::type_error(
            "Argument 1 must be CRYPTO_SIGN_BYTES bytes",
        ));
    }
    if pk_b.len() != CRYPTO_SIGN_PUBLICKEYBYTES {
        return Err(SodiumError::type_error(
            "Argument 3 must be CRYPTO_SIGN_PUBLICKEYBYTES bytes",
        ));
    }
    verify_impl(sig_b, path_b, pk_b, false)
}

/// `ParagonIE_Sodium_File::verify_core32( $sig, $filePath, $publicKey )`.
pub fn verify_core32(sig: &[u8], file_path: &[u8], public_key: &[u8]) -> Result<bool, SodiumError> {
    verify_impl(sig, file_path, public_key, true)
}

/// `ParagonIE_Sodium_File::box_encrypt( $ifp, $ofp, $mlen, $nonce, $boxKeypair )`.
pub fn box_encrypt<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mlen: i64,
    nonce: &[u8],
    box_keypair: &[u8],
) -> Result<bool, SodiumError> {
    let sk = crypto::box_secretkey(box_keypair)?;
    let pk = crypto::box_publickey(box_keypair)?;
    let key = crypto::box_beforenm(&sk, &pk)?;
    secretbox_encrypt(ifp, ofp, mlen, nonce, &key)
}

/// `ParagonIE_Sodium_File::box_decrypt( $ifp, $ofp, $mlen, $nonce, $boxKeypair )`.
pub fn box_decrypt<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mlen: i64,
    nonce: &[u8],
    box_keypair: &[u8],
) -> Result<bool, SodiumError> {
    let sk = crypto::box_secretkey(box_keypair)?;
    let pk = crypto::box_publickey(box_keypair)?;
    let key = crypto::box_beforenm(&sk, &pk)?;
    secretbox_decrypt(ifp, ofp, mlen, nonce, &key)
}

/// `ParagonIE_Sodium_File::secretbox_encrypt`.
pub fn secretbox_encrypt<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mlen: i64,
    nonce: &[u8],
    key: &[u8],
) -> Result<bool, SodiumError> {
    secretbox_encrypt_inner(ifp, ofp, mlen, nonce, key, false)
}

/// `ParagonIE_Sodium_File::secretbox_encrypt_core32`.
pub fn secretbox_encrypt_core32<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mlen: i64,
    nonce: &[u8],
    key: &[u8],
) -> Result<bool, SodiumError> {
    secretbox_encrypt_inner(ifp, ofp, mlen, nonce, key, true)
}

fn secretbox_encrypt_inner<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mut mlen: i64,
    nonce: &[u8],
    key: &[u8],
    core32: bool,
) -> Result<bool, SodiumError> {
    let plaintext = read_chunk(ifp, 32)?;
    let first32 = ftell(ifp)?;

    let subkey = hsalsa20_bytes(nonce, key, None)?;
    let real_nonce = util::substr_bytes(nonce, 16, Some(8));

    let mut block0 = vec![0u8; 32];
    let max_m0 = 64 - SECRETBOX_XSALSA20POLY1305_ZEROBYTES;
    let mlen0 = mlen.min(max_m0);
    block0.extend_from_slice(&util::substr_bytes(&plaintext, 0, Some(mlen0)));
    let block0 = salsa20_xor_bytes(&block0, &real_nonce, &subkey)?;

    let poly_key = util::substr_bytes(&block0, 0, Some(ONETIMEAUTH_POLY1305_KEYBYTES));
    let mut state = Poly1305State::new(&poly_key)?;

    let start = ftell(ofp)?;
    ofp.write_all(&[0u8; CRYPTO_SECRETBOX_MACBYTES])
        .map_err(|_| SodiumError::sodium("Could not write to output file"))?;

    let c_block = util::substr_bytes(&block0, SECRETBOX_XSALSA20POLY1305_ZEROBYTES, None);
    state.update(&c_block)?;
    ofp.write_all(&c_block)
        .map_err(|_| SodiumError::sodium("Could not write to output file"))?;
    mlen -= 32;

    let mut iter: i64 = 1;
    let incr: i64 = (BUFFER_SIZE >> 6) as i64;
    let _ = ifp.seek(SeekFrom::Start(first32 as u64));

    while mlen > 0 {
        let block_size = (mlen as usize).min(BUFFER_SIZE);
        let chunk = read_chunk(ifp, block_size)?;
        let c_block = salsa20_xor_ic_bytes(&chunk, &real_nonce, iter, &subkey)?;
        let write_len = c_block.len().min(block_size);
        ofp.write_all(&c_block[..write_len])
            .map_err(|_| SodiumError::sodium("Could not write to output file"))?;
        state.update(&c_block)?;
        mlen -= block_size as i64;
        iter += incr;
    }

    let end = ftell(ofp)?;
    let _ = ofp.seek(SeekFrom::Start(start as u64));
    let tag = if core32 {
        state.finish_core32()?
    } else {
        state.finish()?
    };
    ofp.write_all(&tag[..CRYPTO_SECRETBOX_MACBYTES])
        .map_err(|_| SodiumError::sodium("Could not write to output file"))?;
    let _ = ofp.seek(SeekFrom::Start(end as u64));
    Ok(true)
}

/// `ParagonIE_Sodium_File::secretbox_decrypt`.
pub fn secretbox_decrypt<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mlen: i64,
    nonce: &[u8],
    key: &[u8],
) -> Result<bool, SodiumError> {
    secretbox_decrypt_inner(ifp, ofp, mlen, nonce, key, false)
}

/// `ParagonIE_Sodium_File::secretbox_decrypt_core32`.
pub fn secretbox_decrypt_core32<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mlen: i64,
    nonce: &[u8],
    key: &[u8],
) -> Result<bool, SodiumError> {
    secretbox_decrypt_inner(ifp, ofp, mlen, nonce, key, true)
}

fn secretbox_decrypt_inner<R: Read + Seek, W: Write + Seek>(
    ifp: &mut R,
    ofp: &mut W,
    mut mlen: i64,
    nonce: &[u8],
    key: &[u8],
    core32: bool,
) -> Result<bool, SodiumError> {
    let tag = read_chunk(ifp, 16)?;
    let subkey = hsalsa20_bytes(nonce, key, None)?;
    let real_nonce = util::substr_bytes(nonce, 16, Some(8));
    let block0 = salsa20_bytes(64, &real_nonce, &subkey)?;

    let mut state = Poly1305State::new(&util::substr_bytes(&block0, 0, Some(32)))?;
    if !onetimeauth_verify_inner(&mut state, ifp, &tag, mlen, core32)? {
        return Err(SodiumError::sodium("Invalid MAC"));
    }

    let first32 = read_chunk(ifp, 32)?;
    let first32len = first32.len() as i64;
    let xored: Vec<u8> = util::substr_bytes(&block0, 32, Some(first32len))
        .iter()
        .zip(util::substr_bytes(&first32, 0, Some(first32len)).iter())
        .map(|(a, b)| a ^ b)
        .collect();
    ofp.write_all(&xored)
        .map_err(|_| SodiumError::sodium("Could not write to output file"))?;
    mlen -= 32;

    let mut iter: i64 = 1;
    let incr: i64 = (BUFFER_SIZE >> 6) as i64;
    while mlen > 0 {
        let block_size = (mlen as usize).min(BUFFER_SIZE);
        let chunk = read_chunk(ifp, block_size)?;
        let p_block = salsa20_xor_ic_bytes(&chunk, &real_nonce, iter, &subkey)?;
        let write_len = p_block.len().min(block_size);
        ofp.write_all(&p_block[..write_len])
            .map_err(|_| SodiumError::sodium("Could not write to output file"))?;
        mlen -= block_size as i64;
        iter += incr;
    }
    Ok(true)
}

/// `ParagonIE_Sodium_File::onetimeauth_verify`.
pub fn onetimeauth_verify<R: Read + Seek>(
    state: &mut Poly1305State,
    ifp: &mut R,
    tag: &[u8],
    mlen: i64,
) -> Result<bool, SodiumError> {
    onetimeauth_verify_inner(state, ifp, tag, mlen, false)
}

/// `ParagonIE_Sodium_File::onetimeauth_verify_core32`.
pub fn onetimeauth_verify_core32<R: Read + Seek>(
    state: &mut Poly1305State,
    ifp: &mut R,
    tag: &[u8],
    mlen: i64,
) -> Result<bool, SodiumError> {
    onetimeauth_verify_inner(state, ifp, tag, mlen, true)
}

fn onetimeauth_verify_inner<R: Read + Seek>(
    state: &mut Poly1305State,
    ifp: &mut R,
    tag: &[u8],
    mut mlen: i64,
    core32: bool,
) -> Result<bool, SodiumError> {
    let pos = ftell(ifp)?;
    while mlen > 0 {
        let block_size = (mlen as usize).min(BUFFER_SIZE);
        let chunk = read_chunk(ifp, block_size)?;
        state.update(&chunk)?;
        mlen -= block_size as i64;
    }
    let finish = if core32 {
        state.finish_core32()?
    } else {
        state.finish()?
    };
    let res = util::verify_16(
        &Value::String(tag.to_vec()),
        &Value::String(finish.to_vec()),
    )?;
    let _ = ifp.seek(SeekFrom::Start(pos as u64));
    Ok(res)
}
