//! Port of `ParagonIE_Sodium_Core_AEGIS128L`, `AEGIS256`, `AEGIS_State128L` and
//! `AEGIS_State256` (`wp-includes/sodium_compat/src/Core/AEGIS*.php` and
//! `src/Core/AEGIS/State{128L,256}.php`).
//!
//! State words are kept as byte strings of whatever length PHP would hold: a
//! `^` between strings of different lengths truncates to the shorter one, and
//! `andStrings` insists on equal lengths, so malformed keys and nonces surface
//! exactly as they do in PHP.

use super::{SodiumError, aes, util};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether `SODIUM_COMPAT_AEGIS_C0`/`C1` are defined yet.
///
/// In PHP only `AEGIS128L.php` and `AEGIS256.php` define them: `State128L.php`
/// and `State256.php` begin with `if (class_exists(self, false)) return;`, which
/// is always true because PHP hoists a parentless class declaration, so the
/// `define()` calls after it never run. The State classes therefore throw
/// `Error: Undefined constant "SODIUM_COMPAT_AEGIS_C1"` until a core class has
/// been autoloaded (the first static call on `AEGIS128L` or `AEGIS256`).
static CONSTANTS_DEFINED: AtomicBool = AtomicBool::new(false);

/// Autoloading `ParagonIE_Sodium_Core_AEGIS128L` or `AEGIS256` defines the constants.
pub fn load_core() {
    CONSTANTS_DEFINED.store(true, Ordering::SeqCst);
}

fn require_constants() -> Result<(), SodiumError> {
    if CONSTANTS_DEFINED.load(Ordering::SeqCst) {
        Ok(())
    } else {
        Err(SodiumError {
            class: "Error",
            message: "Undefined constant \"SODIUM_COMPAT_AEGIS_C1\"".to_string(),
        })
    }
}

/// `SODIUM_COMPAT_AEGIS_C0`
pub const C0: [u8; 16] = [
    0x00, 0x01, 0x01, 0x02, 0x03, 0x05, 0x08, 0x0d, 0x15, 0x22, 0x37, 0x59, 0x90, 0xe9, 0x79, 0x62,
];
/// `SODIUM_COMPAT_AEGIS_C1`
pub const C1: [u8; 16] = [
    0xdb, 0x3d, 0x18, 0x55, 0x6d, 0xc2, 0x2f, 0xf1, 0x20, 0x11, 0x31, 0x42, 0x73, 0xb5, 0x28, 0xdd,
];

/// PHP `str_pad($s, $len, "\0", STR_PAD_RIGHT)`.
fn pad_right(bytes: &[u8], len: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if out.len() < len {
        out.resize(len, 0);
    }
    out
}

fn sub(bytes: &[u8], start: i64, len: i64) -> Vec<u8> {
    util::substr_bytes(bytes, start, Some(len))
}

fn xor3(a: &[u8], b: &[u8], c: &[u8]) -> Vec<u8> {
    util::xor_bytes(&util::xor_bytes(a, b), c)
}

/// Port of `ParagonIE_Sodium_Core_AEGIS_State128L`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aegis128LState {
    pub state: Vec<Vec<u8>>,
}

impl Default for Aegis128LState {
    fn default() -> Self {
        Self::new()
    }
}

impl Aegis128LState {
    /// `new ParagonIE_Sodium_Core_AEGIS_State128L()`
    pub fn new() -> Self {
        Self {
            state: vec![Vec::new(); 8],
        }
    }

    /// `getState()`
    pub fn get_state(&self) -> Vec<Vec<u8>> {
        self.state.clone()
    }

    /// `initForUnitTests(array $input)` (the first eight values, in order).
    pub fn init_for_unit_tests(input: &[Vec<u8>]) -> Result<Self, SodiumError> {
        if input.len() < 8 {
            return Err(SodiumError::sodium("invalid input"));
        }
        let mut state = Self::new();
        for (slot, value) in state.state.iter_mut().zip(input) {
            slot.clone_from(value);
        }
        Ok(state)
    }

    /// `init($key, $nonce)`
    pub fn init(key: &[u8], nonce: &[u8]) -> Result<Self, SodiumError> {
        require_constants()?;
        let mut state = Self::new();
        let k_n = util::xor_bytes(key, nonce);
        state.state[0] = k_n.clone();
        state.state[1] = C1.to_vec();
        state.state[2] = C0.to_vec();
        state.state[3] = C1.to_vec();
        state.state[4] = k_n;
        state.state[5] = util::xor_bytes(key, &C0);
        state.state[6] = util::xor_bytes(key, &C1);
        state.state[7] = util::xor_bytes(key, &C0);
        for _ in 0..10 {
            state.update(nonce, key)?;
        }
        Ok(state)
    }

    /// `absorb($ai)`
    pub fn absorb(&mut self, ai: &[u8]) -> Result<&mut Self, SodiumError> {
        if ai.len() != 32 {
            return Err(SodiumError::sodium("Input must be two AES blocks in size"));
        }
        let t0 = sub(ai, 0, 16);
        let t1 = sub(ai, 16, 16);
        self.update(&t0, &t1)
    }

    fn keystream(&self) -> Result<(Vec<u8>, Vec<u8>), SodiumError> {
        let s = &self.state;
        // z0 = S6 ^ S1 ^ (S2 & S3)
        let z0 = xor3(&s[6], &s[1], &util::and_bytes(&s[2], &s[3])?);
        // z1 = S2 ^ S5 ^ (S6 & S7)
        let z1 = xor3(&s[2], &s[5], &util::and_bytes(&s[6], &s[7])?);
        Ok((z0, z1))
    }

    /// `dec($ci)`
    pub fn dec(&mut self, ci: &[u8]) -> Result<Vec<u8>, SodiumError> {
        if ci.len() != 32 {
            return Err(SodiumError::sodium("Input must be two AES blocks in size"));
        }
        let (z0, z1) = self.keystream()?;
        let t0 = sub(ci, 0, 16);
        let t1 = sub(ci, 16, 16);
        let out0 = util::xor_bytes(&t0, &z0);
        let out1 = util::xor_bytes(&t1, &z1);
        self.update(&out0, &out1)?;
        let mut out = out0;
        out.extend_from_slice(&out1);
        Ok(out)
    }

    /// `decPartial($cn)`
    pub fn dec_partial(&mut self, cn: &[u8]) -> Result<Vec<u8>, SodiumError> {
        let len = cn.len();
        let (z0, z1) = self.keystream()?;
        let cn = pad_right(cn, 32);
        let t0 = sub(&cn, 0, 16);
        let t1 = sub(&cn, 16, 16);
        let mut out = util::xor_bytes(&t0, &z0);
        out.extend_from_slice(&util::xor_bytes(&t1, &z1));
        let xn = sub(&out, 0, len as i64);
        let padded = pad_right(&xn, 32);
        let v0 = sub(&padded, 0, 16);
        let v1 = sub(&padded, 16, 16);
        self.update(&v0, &v1)?;
        Ok(xn)
    }

    /// `enc($xi)`
    pub fn enc(&mut self, xi: &[u8]) -> Result<Vec<u8>, SodiumError> {
        if xi.len() != 32 {
            return Err(SodiumError::sodium("Input must be two AES blocks in size"));
        }
        let (z0, z1) = self.keystream()?;
        let t0 = sub(xi, 0, 16);
        let t1 = sub(xi, 16, 16);
        let mut out = util::xor_bytes(&t0, &z0);
        out.extend_from_slice(&util::xor_bytes(&t1, &z1));
        self.update(&t0, &t1)?;
        Ok(out)
    }

    /// `finalize($ad_len_bits, $msg_len_bits)`
    pub fn finalize(
        &mut self,
        ad_len_bits: i64,
        msg_len_bits: i64,
    ) -> Result<Vec<u8>, SodiumError> {
        let mut encoded = util::store64_le_bytes(ad_len_bits).to_vec();
        encoded.extend_from_slice(&util::store64_le_bytes(msg_len_bits));
        let t = util::xor_bytes(&self.state[2], &encoded);
        for _ in 0..7 {
            self.update(&t, &t)?;
        }
        let s = &self.state;
        let mut tag = xor3(&s[0], &s[1], &util::xor_bytes(&s[2], &s[3]));
        tag.extend_from_slice(&xor3(&s[4], &s[5], &util::xor_bytes(&s[6], &s[7])));
        Ok(tag)
    }

    /// `update($m0, $m1)`
    pub fn update(&mut self, m0: &[u8], m1: &[u8]) -> Result<&mut Self, SodiumError> {
        let s = &self.state;
        let (s0, s1) = aes::double_round(&s[7], &util::xor_bytes(&s[0], m0), &s[0], &s[1])?;
        let (s2, s3) = aes::double_round(&s[1], &s[2], &s[2], &s[3])?;
        let (s4, s5) = aes::double_round(&s[3], &util::xor_bytes(&s[4], m1), &s[4], &s[5])?;
        let (s6, s7) = aes::double_round(&s[5], &s[6], &s[6], &s[7])?;
        for (slot, new) in self.state.iter_mut().zip([s0, s1, s2, s3, s4, s5, s6, s7]) {
            *slot = new.to_vec();
        }
        Ok(self)
    }
}

/// Port of `ParagonIE_Sodium_Core_AEGIS_State256`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aegis256State {
    pub state: Vec<Vec<u8>>,
}

impl Default for Aegis256State {
    fn default() -> Self {
        Self::new()
    }
}

impl Aegis256State {
    /// `new ParagonIE_Sodium_Core_AEGIS_State256()`
    pub fn new() -> Self {
        Self {
            state: vec![Vec::new(); 6],
        }
    }

    /// `getState()`
    pub fn get_state(&self) -> Vec<Vec<u8>> {
        self.state.clone()
    }

    /// `initForUnitTests(array $input)` (the first six values, in order).
    pub fn init_for_unit_tests(input: &[Vec<u8>]) -> Result<Self, SodiumError> {
        if input.len() < 6 {
            return Err(SodiumError::sodium("invalid input"));
        }
        let mut state = Self::new();
        for (slot, value) in state.state.iter_mut().zip(input) {
            slot.clone_from(value);
        }
        Ok(state)
    }

    /// `init($key, $nonce)`
    pub fn init(key: &[u8], nonce: &[u8]) -> Result<Self, SodiumError> {
        require_constants()?;
        let mut state = Self::new();
        let k0 = sub(key, 0, 16);
        let k1 = sub(key, 16, 16);
        let n0 = sub(nonce, 0, 16);
        let n1 = sub(nonce, 16, 16);
        let k0_n0 = util::xor_bytes(&k0, &n0);
        let k1_n1 = util::xor_bytes(&k1, &n1);
        state.state[0] = k0_n0.clone();
        state.state[1] = k1_n1.clone();
        state.state[2] = C1.to_vec();
        state.state[3] = C0.to_vec();
        state.state[4] = util::xor_bytes(&k0, &C0);
        state.state[5] = util::xor_bytes(&k1, &C1);
        for _ in 0..4 {
            state.update(&k0)?;
            state.update(&k1)?;
            state.update(&k0_n0)?;
            state.update(&k1_n1)?;
        }
        Ok(state)
    }

    /// `absorb($ai)`
    pub fn absorb(&mut self, ai: &[u8]) -> Result<&mut Self, SodiumError> {
        if ai.len() != 16 {
            return Err(SodiumError::sodium("Input must be an AES block in size"));
        }
        self.update(ai)
    }

    fn keystream(&self) -> Result<Vec<u8>, SodiumError> {
        let s = &self.state;
        let z = xor3(&s[1], &s[4], &s[5]);
        Ok(util::xor_bytes(&z, &util::and_bytes(&s[2], &s[3])?))
    }

    /// `dec($ci)`
    pub fn dec(&mut self, ci: &[u8]) -> Result<Vec<u8>, SodiumError> {
        if ci.len() != 16 {
            return Err(SodiumError::sodium("Input must be an AES block in size"));
        }
        let z = self.keystream()?;
        let xi = util::xor_bytes(ci, &z);
        self.update(&xi)?;
        Ok(xi)
    }

    /// `decPartial($cn)`
    pub fn dec_partial(&mut self, cn: &[u8]) -> Result<Vec<u8>, SodiumError> {
        let len = cn.len();
        let z = self.keystream()?;
        let t = pad_right(cn, 16);
        let out = util::xor_bytes(&t, &z);
        let xn = sub(&out, 0, len as i64);
        let v = pad_right(&xn, 16);
        self.update(&v)?;
        Ok(xn)
    }

    /// `enc($xi)`
    pub fn enc(&mut self, xi: &[u8]) -> Result<Vec<u8>, SodiumError> {
        if xi.len() != 16 {
            return Err(SodiumError::sodium("Input must be an AES block in size"));
        }
        let z = self.keystream()?;
        self.update(xi)?;
        Ok(util::xor_bytes(xi, &z))
    }

    /// `finalize($ad_len_bits, $msg_len_bits)`
    pub fn finalize(
        &mut self,
        ad_len_bits: i64,
        msg_len_bits: i64,
    ) -> Result<Vec<u8>, SodiumError> {
        let mut encoded = util::store64_le_bytes(ad_len_bits).to_vec();
        encoded.extend_from_slice(&util::store64_le_bytes(msg_len_bits));
        let t = util::xor_bytes(&self.state[3], &encoded);
        for _ in 0..7 {
            self.update(&t)?;
        }
        let s = &self.state;
        let mut tag = xor3(&s[0], &s[1], &s[2]);
        tag.extend_from_slice(&xor3(&s[3], &s[4], &s[5]));
        Ok(tag)
    }

    /// `update($m)`
    pub fn update(&mut self, m: &[u8]) -> Result<&mut Self, SodiumError> {
        let s = &self.state;
        let (s0, s1) = aes::double_round(&s[5], &util::xor_bytes(&s[0], m), &s[0], &s[1])?;
        let (s2, s3) = aes::double_round(&s[1], &s[2], &s[2], &s[3])?;
        let (s4, s5) = aes::double_round(&s[3], &s[4], &s[4], &s[5])?;
        for (slot, new) in self.state.iter_mut().zip([s0, s1, s2, s3, s4, s5]) {
            *slot = new.to_vec();
        }
        Ok(self)
    }
}

/// `ParagonIE_Sodium_Core_AEGIS128L::init($key, $nonce)`
pub fn init_128l(key: &[u8], nonce: &[u8]) -> Result<Aegis128LState, SodiumError> {
    load_core();
    Aegis128LState::init(key, nonce)
}

/// `ParagonIE_Sodium_Core_AEGIS256::init($key, $nonce)`
pub fn init_256(key: &[u8], nonce: &[u8]) -> Result<Aegis256State, SodiumError> {
    load_core();
    Aegis256State::init(key, nonce)
}

/// `ParagonIE_Sodium_Core_AEGIS128L::encrypt($msg, $ad, $key, $nonce)` -> `[ct, tag]`
pub fn encrypt_128l(
    msg: &[u8],
    ad: &[u8],
    key: &[u8],
    nonce: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), SodiumError> {
    let mut state = init_128l(key, nonce)?;
    for i in 0..(ad.len() + 31) >> 5 {
        let ai = pad_right(&sub(ad, (i << 5) as i64, 32), 32);
        state.absorb(&ai)?;
    }
    let mut ct = Vec::new();
    for i in 0..(msg.len() + 31) >> 5 {
        let xi = pad_right(&sub(msg, (i << 5) as i64, 32), 32);
        ct.extend_from_slice(&state.enc(&xi)?);
    }
    let tag = state.finalize((ad.len() as i64) << 3, (msg.len() as i64) << 3)?;
    Ok((sub(&ct, 0, msg.len() as i64), tag))
}

/// `ParagonIE_Sodium_Core_AEGIS128L::decrypt($ct, $tag, $ad, $key, $nonce)`
pub fn decrypt_128l(
    ct: &[u8],
    tag: &[u8],
    ad: &[u8],
    key: &[u8],
    nonce: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let mut state = init_128l(key, nonce)?;
    for i in 0..(ad.len() + 31) >> 5 {
        let ai = pad_right(&sub(ad, (i << 5) as i64, 32), 32);
        state.absorb(&ai)?;
    }
    let mut msg = Vec::new();
    let cn = ct.len() & 31;
    let ct_blocks = ct.len() >> 5;
    for i in 0..ct_blocks {
        msg.extend_from_slice(&state.dec(&sub(ct, (i << 5) as i64, 32))?);
    }
    if cn != 0 {
        let start = (ct_blocks << 5) as i64;
        msg.extend_from_slice(&state.dec_partial(&sub(ct, start, cn as i64))?);
    }
    let expected = state.finalize((ad.len() as i64) << 3, (msg.len() as i64) << 3)?;
    if !util::hash_equals_bytes(&expected, tag) {
        return Err(SodiumError::sodium("verification failed"));
    }
    Ok(msg)
}

/// `ParagonIE_Sodium_Core_AEGIS256::encrypt($msg, $ad, $key, $nonce)` -> `[ct, tag]`
pub fn encrypt_256(
    msg: &[u8],
    ad: &[u8],
    key: &[u8],
    nonce: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), SodiumError> {
    let mut state = init_256(key, nonce)?;
    for i in 0..(ad.len() + 15) >> 4 {
        let ai = pad_right(&sub(ad, (i << 4) as i64, 16), 16);
        state.absorb(&ai)?;
    }
    let mut ct = Vec::new();
    for i in 0..(msg.len() + 15) >> 4 {
        let xi = pad_right(&sub(msg, (i << 4) as i64, 16), 16);
        ct.extend_from_slice(&state.enc(&xi)?);
    }
    let tag = state.finalize((ad.len() as i64) << 3, (msg.len() as i64) << 3)?;
    Ok((sub(&ct, 0, msg.len() as i64), tag))
}

/// `ParagonIE_Sodium_Core_AEGIS256::decrypt($ct, $tag, $ad, $key, $nonce)`
pub fn decrypt_256(
    ct: &[u8],
    tag: &[u8],
    ad: &[u8],
    key: &[u8],
    nonce: &[u8],
) -> Result<Vec<u8>, SodiumError> {
    let mut state = init_256(key, nonce)?;
    for i in 0..(ad.len() + 15) >> 4 {
        let ai = pad_right(&sub(ad, (i << 4) as i64, 16), 16);
        state.absorb(&ai)?;
    }
    let mut msg = Vec::new();
    let cn = ct.len() & 15;
    let ct_blocks = ct.len() >> 4;
    for i in 0..ct_blocks {
        msg.extend_from_slice(&state.dec(&sub(ct, (i << 4) as i64, 16))?);
    }
    if cn != 0 {
        let start = (ct_blocks << 4) as i64;
        msg.extend_from_slice(&state.dec_partial(&sub(ct, start, cn as i64))?);
    }
    let expected = state.finalize((ad.len() as i64) << 3, (msg.len() as i64) << 3)?;
    if !util::hash_equals_bytes(&expected, tag) {
        return Err(SodiumError::sodium("verification failed"));
    }
    Ok(msg)
}
