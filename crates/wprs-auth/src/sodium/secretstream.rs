//! Port of `ParagonIE_Sodium_Core_SecretStream_State`
//! (`wp-includes/sodium_compat/src/Core/SecretStream/State.php`).

use super::{SodiumError, util};

/// Port of `ParagonIE_Sodium_Core_SecretStream_State`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretStreamState {
    pub key: Vec<u8>,
    pub counter: i64,
    pub nonce: Vec<u8>,
    pub pad: Vec<u8>,
}

fn pad_right_zeros(bytes: &[u8], len: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if out.len() < len {
        out.resize(len, 0);
    }
    out
}

impl SecretStreamState {
    /// `new ParagonIE_Sodium_Core_SecretStream_State($key, $nonce = null)`
    pub fn new(key: &[u8], nonce: Option<&[u8]>) -> Self {
        let nonce_vec = match nonce {
            None => vec![0u8; 12],
            Some(n) => pad_right_zeros(n, 12),
        };
        Self {
            key: key.to_vec(),
            counter: 1,
            nonce: nonce_vec,
            pad: vec![0u8; 4],
        }
    }

    /// `counterReset()`
    pub fn counter_reset(&mut self) -> &mut Self {
        self.counter = 1;
        self.pad = vec![0u8; 4];
        self
    }

    /// `getKey()`
    pub fn get_key(&self) -> &[u8] {
        &self.key
    }

    /// `getCounter()`
    pub fn get_counter(&self) -> [u8; 4] {
        util::store32_le_bytes(self.counter)
    }

    /// `getNonce()`
    pub fn get_nonce(&mut self) -> &[u8] {
        if self.nonce.len() != 12 {
            self.nonce = pad_right_zeros(&self.nonce, 12);
        }
        &self.nonce
    }

    /// `getCombinedNonce()`
    pub fn get_combined_nonce(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12);
        out.extend_from_slice(&self.get_counter());
        let nonce_head = util::substr_bytes(self.get_nonce(), 0, Some(8));
        out.extend_from_slice(&nonce_head);
        out
    }

    /// `incrementCounter()`
    pub fn increment_counter(&mut self) -> &mut Self {
        self.counter = self.counter.wrapping_add(1);
        self
    }

    /// `needsRekey()`
    pub fn needs_rekey(&self) -> bool {
        (self.counter & 0xffff) == 0
    }

    /// `rekey($newKeyAndNonce)`
    pub fn rekey(&mut self, new_key_and_nonce: &[u8]) -> &mut Self {
        self.key = util::substr_bytes(new_key_and_nonce, 0, Some(32));
        let tail = util::substr_bytes(new_key_and_nonce, 32, None);
        self.nonce = pad_right_zeros(&tail, 12);
        self
    }

    /// `xorNonce($str)`
    pub fn xor_nonce(&mut self, s: &[u8]) -> &mut Self {
        let head = util::substr_bytes(s, 0, Some(8));
        let padded = pad_right_zeros(&head, 12);
        let cur = self.get_nonce().to_vec();
        self.nonce = util::xor_bytes(&cur, &padded);
        self
    }

    /// `fromString($string)`
    pub fn from_bytes(s: &[u8]) -> Result<Self, SodiumError> {
        let mut state = Self::new(&util::substr_bytes(s, 0, Some(32)), None);
        state.counter = util::load_4_bytes(&util::substr_bytes(s, 32, Some(4)))?;
        state.nonce = util::substr_bytes(s, 36, Some(12));
        state.pad = util::substr_bytes(s, 48, Some(8));
        Ok(state)
    }

    /// `toString()`
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.key.len() + 4 + self.nonce.len() + self.pad.len());
        out.extend_from_slice(&self.key);
        out.extend_from_slice(&self.get_counter());
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&self.pad);
        out
    }
}
