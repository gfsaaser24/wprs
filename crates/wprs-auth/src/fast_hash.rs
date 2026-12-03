//! functions.php::wp_fast_hash / wp_verify_fast_hash: keyed BLAKE2b
//! (sodium_crypto_generichash with the key 'wp_fast_hash_6.8+' and a
//! 30-byte digest), URL-safe unpadded base64 behind a `$generic$` prefix.
//! Legacy phpass activation keys are not ported and verify as false only
//! after the caller refuses them explicitly.
use base64::Engine as _;

const IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];
const SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];

fn compress(h: &mut [u64; 8], block: &[u8; 128], counter: u128, last: bool) {
    let mut m = [0u64; 16];
    for (i, word) in m.iter_mut().enumerate() {
        *word = u64::from_le_bytes(block[i * 8..i * 8 + 8].try_into().expect("8 bytes"));
    }
    let mut v = [0u64; 16];
    v[..8].copy_from_slice(h);
    v[8..].copy_from_slice(&IV);
    v[12] ^= counter as u64;
    v[13] ^= (counter >> 64) as u64;
    if last {
        v[14] = !v[14];
    }
    let g = |v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64| {
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
        v[d] = (v[d] ^ v[a]).rotate_right(32);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(24);
        v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
        v[d] = (v[d] ^ v[a]).rotate_right(16);
        v[c] = v[c].wrapping_add(v[d]);
        v[b] = (v[b] ^ v[c]).rotate_right(63);
    };
    for s in &SIGMA {
        g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

/// RFC 7693 BLAKE2b with an optional key (up to 64 bytes) and a digest of
/// 1 to 64 bytes.
pub fn blake2b(message: &[u8], key: &[u8], out_len: usize) -> Vec<u8> {
    assert!((1..=64).contains(&out_len) && key.len() <= 64);
    let mut h = IV;
    h[0] ^= 0x0101_0000 ^ ((key.len() as u64) << 8) ^ out_len as u64;
    let mut data = Vec::with_capacity(message.len() + 128);
    if !key.is_empty() {
        let mut block = [0u8; 128];
        block[..key.len()].copy_from_slice(key);
        data.extend_from_slice(&block);
    }
    data.extend_from_slice(message);
    let blocks = data.len().div_ceil(128).max(1);
    for i in 0..blocks {
        let mut block = [0u8; 128];
        let chunk = &data[i * 128..data.len().min(i * 128 + 128)];
        block[..chunk.len()].copy_from_slice(chunk);
        let last = i + 1 == blocks;
        let counter = if last { data.len() } else { (i + 1) * 128 } as u128;
        compress(&mut h, &block, counter, last);
    }
    h.iter()
        .flat_map(|word| word.to_le_bytes())
        .take(out_len)
        .collect()
}

/// wp_fast_hash( $message ).
pub fn wp_fast_hash(message: &[u8]) -> Vec<u8> {
    let digest = blake2b(message, b"wp_fast_hash_6.8+", 30);
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    [b"$generic$".as_slice(), encoded.as_bytes()].concat()
}

/// wp_verify_fast_hash( $message, $hash ) for `$generic$` hashes; None for
/// the legacy phpass form, which is not ported.
pub fn wp_verify_fast_hash(message: &[u8], hash: &[u8]) -> Option<bool> {
    if !hash.starts_with(b"$generic$") {
        return None;
    }
    Some(crate::cookie::constant_time_eq(
        hash,
        &wp_fast_hash(message),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    #[test]
    fn rfc7693_abc() {
        assert_eq!(
            hex(&blake2b(b"abc", b"", 64)),
            "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d1\
             7d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923"
        );
    }
    #[test]
    fn empty_and_multiblock() {
        assert_eq!(
            hex(&blake2b(b"", b"", 64)),
            "786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419\
             d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce"
        );
        // Keyed vectors (key 00..3f) from the BLAKE2 reference KAT.
        let key: Vec<u8> = (0u8..64).collect();
        assert_eq!(
            hex(&blake2b(b"", &key, 64)),
            "10ebb67700b1868efb4417987acf4690ae9d972fb7a590c2f02871799aaa4786\
             b5e996e8f0f4eb981fc214b005f42d2ff4233499391653df7aefcbc13fc51568"
        );
        let message: Vec<u8> = (0u8..255).collect();
        assert_eq!(
            hex(&blake2b(&message, &key, 64)),
            "142709d62e28fcccd0af97fad0f8465b971e82201dc51070faa0372aa43e9248\
             4be1c1e73ba10906d5d1853db6a4106e0a7bf9800d373d6dee2d46d62ef2a461"
        );
        assert_eq!(
            hex(&blake2b(&[b'x'; 128], b"", 32)),
            "164ffb7089bae6f5a62fb0795e751dc9e88eac92e1a5b2fafe93a25abf2d9c3b"
        );
    }
    #[test]
    fn fast_hash_matches_sodium() {
        assert_eq!(
            wp_fast_hash(b"abc"),
            b"$generic$YeaPr_itxnUOyFBBm16EGFnt_nzqpbL728cakJ4U".to_vec()
        );
        assert_eq!(
            wp_verify_fast_hash(b"abc", b"$generic$YeaPr_itxnUOyFBBm16EGFnt_nzqpbL728cakJ4U"),
            Some(true)
        );
    }
}
