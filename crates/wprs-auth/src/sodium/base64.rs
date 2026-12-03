//! Port of `ParagonIE_Sodium_Core_Base64_Original` and
//! `ParagonIE_Sodium_Core_Base64_UrlSafe`
//! (`wp-includes/sodium_compat/src/Core/Base64/{Original,UrlSafe}.php`).

use super::{SodiumError, php_debug_type, require_string};
use wprs_php::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base64Variant {
    Original,
    UrlSafe,
}

impl Base64Variant {
    /// Constant-time 6-bit decode (`decode6Bits`).
    pub fn decode_6bits(self, src: i64) -> i64 {
        let mut ret: i64 = -1;
        // [A-Z]: 0x41..=0x5a -> 0..=25
        ret += (((0x40 - src) & (src - 0x5b)) >> 8) & (src - 64);
        // [a-z]: 0x61..=0x7a -> 26..=51
        ret += (((0x60 - src) & (src - 0x7b)) >> 8) & (src - 70);
        // [0-9]: 0x30..=0x39 -> 52..=61
        ret += (((0x2f - src) & (src - 0x3a)) >> 8) & (src + 5);
        match self {
            Self::Original => {
                // '+' (0x2b) -> 62
                ret += (((0x2a - src) & (src - 0x2c)) >> 8) & 63;
                // '/' (0x2f) -> 63
                ret += (((0x2e - src) & (src - 0x30)) >> 8) & 64;
            }
            Self::UrlSafe => {
                // '-' (0x2d) -> 62
                ret += (((0x2c - src) & (src - 0x2e)) >> 8) & 63;
                // '_' (0x5f) -> 63
                ret += (((0x5e - src) & (src - 0x60)) >> 8) & 64;
            }
        }
        ret
    }

    /// Constant-time 6-bit encode (`encode6Bits`).
    pub fn encode_6bits(self, src: i64) -> u8 {
        let mut diff: i64 = 0x41;
        diff += ((25 - src) >> 8) & 6;
        diff -= ((51 - src) >> 8) & 75;
        match self {
            Self::Original => {
                diff -= ((61 - src) >> 8) & 15;
                diff += ((62 - src) >> 8) & 3;
            }
            Self::UrlSafe => {
                diff -= ((61 - src) >> 8) & 13;
                diff += ((62 - src) >> 8) & 49;
            }
        }
        (src.wrapping_add(diff) & 0xff) as u8
    }

    /// Byte-level Base64 encode (`doEncode`).
    pub fn do_encode_bytes(self, src: &[u8], pad: bool) -> Vec<u8> {
        let src_len = src.len();
        let mut dest = Vec::with_capacity(src_len.div_ceil(3) * 4);
        let mut i = 0;
        while i + 3 <= src_len {
            let b0 = i64::from(src[i]);
            let b1 = i64::from(src[i + 1]);
            let b2 = i64::from(src[i + 2]);
            dest.push(self.encode_6bits(b0 >> 2));
            dest.push(self.encode_6bits(((b0 << 4) | (b1 >> 4)) & 63));
            dest.push(self.encode_6bits(((b1 << 2) | (b2 >> 6)) & 63));
            dest.push(self.encode_6bits(b2 & 63));
            i += 3;
        }
        if i < src_len {
            let b0 = i64::from(src[i]);
            if i + 1 < src_len {
                let b1 = i64::from(src[i + 1]);
                dest.push(self.encode_6bits(b0 >> 2));
                dest.push(self.encode_6bits(((b0 << 4) | (b1 >> 4)) & 63));
                dest.push(self.encode_6bits((b1 << 2) & 63));
                if pad {
                    dest.push(b'=');
                }
            } else {
                dest.push(self.encode_6bits(b0 >> 2));
                dest.push(self.encode_6bits((b0 << 4) & 63));
                if pad {
                    dest.extend_from_slice(b"==");
                }
            }
        }
        dest
    }

    /// Byte-level Base64 decode (`decode`).
    pub fn decode_bytes(self, src: &[u8], strict_padding: bool) -> Result<Vec<u8>, SodiumError> {
        let mut src_len = src.len();
        if src_len == 0 {
            return Ok(Vec::new());
        }
        if strict_padding {
            if (src_len & 3) == 0 && src[src_len - 1] == b'=' {
                src_len -= 1;
                if src[src_len - 1] == b'=' {
                    src_len -= 1;
                }
            }
            if (src_len & 3) == 1 {
                return Err(SodiumError::range("Incorrect padding"));
            }
            if src[src_len - 1] == b'=' {
                return Err(SodiumError::range("Incorrect padding"));
            }
        } else {
            while src_len > 0 && src[src_len - 1] == b'=' {
                src_len -= 1;
            }
        }

        let mut err: i64 = 0;
        let mut dest = Vec::with_capacity((src_len / 4) * 3 + 2);
        let mut i = 0;
        while i + 4 <= src_len {
            let c0 = self.decode_6bits(i64::from(src[i]));
            let c1 = self.decode_6bits(i64::from(src[i + 1]));
            let c2 = self.decode_6bits(i64::from(src[i + 2]));
            let c3 = self.decode_6bits(i64::from(src[i + 3]));
            dest.push((((c0 << 2) | (c1 >> 4)) & 0xff) as u8);
            dest.push((((c1 << 4) | (c2 >> 2)) & 0xff) as u8);
            dest.push((((c2 << 6) | c3) & 0xff) as u8);
            err |= (c0 | c1 | c2 | c3) >> 8;
            i += 4;
        }
        if i < src_len {
            let c0 = self.decode_6bits(i64::from(src[i]));
            if i + 2 < src_len {
                let c1 = self.decode_6bits(i64::from(src[i + 1]));
                let c2 = self.decode_6bits(i64::from(src[i + 2]));
                dest.push((((c0 << 2) | (c1 >> 4)) & 0xff) as u8);
                dest.push((((c1 << 4) | (c2 >> 2)) & 0xff) as u8);
                err |= (c0 | c1 | c2) >> 8;
            } else if i + 1 < src_len {
                let c1 = self.decode_6bits(i64::from(src[i + 1]));
                dest.push((((c0 << 2) | (c1 >> 4)) & 0xff) as u8);
                err |= (c0 | c1) >> 8;
            } else if strict_padding {
                err |= 1;
            }
        }
        if err != 0 {
            return Err(SodiumError::range(
                "Base64::decode() only expects characters in the correct base64 alphabet",
            ));
        }
        Ok(dest)
    }

    /// Byte-level Base64 decode rejecting any padding (`decodeNoPadding`).
    pub fn decode_no_padding_bytes(self, src: &[u8]) -> Result<Vec<u8>, SodiumError> {
        let src_len = src.len();
        if src_len == 0 {
            return Ok(Vec::new());
        }
        if (src_len & 3) == 0 && (src[src_len - 1] == b'=' || src[src_len - 2] == b'=') {
            return Err(SodiumError::invalid_argument(
                "decodeNoPadding() doesn't tolerate padding",
            ));
        }
        self.decode_bytes(src, true)
    }

    pub fn encode(self, src: &Value) -> Result<Vec<u8>, SodiumError> {
        self.do_encode(src, None)
    }

    pub fn encode_unpadded(self, src: &Value) -> Result<Vec<u8>, SodiumError> {
        self.do_encode(src, Some(&Value::Bool(false)))
    }

    pub fn do_encode(self, src: &Value, pad: Option<&Value>) -> Result<Vec<u8>, SodiumError> {
        let bytes = require_string(src, "String expected")?;
        let pad_flag = pad.is_none_or(Value::to_bool);
        Ok(self.do_encode_bytes(bytes, pad_flag))
    }

    pub fn decode(
        self,
        src: &Value,
        strict_padding: Option<&Value>,
    ) -> Result<Vec<u8>, SodiumError> {
        let bytes = require_string(src, "String expected")?;
        let strict = strict_padding.is_some_and(Value::to_bool);
        self.decode_bytes(bytes, strict)
    }

    pub fn decode_no_padding(self, src: &Value) -> Result<Vec<u8>, SodiumError> {
        // Matches PHP `strlen($encodedString)` before calling `self::decode($encodedString, true)`.
        let coerced = match src {
            Value::String(s) => s.as_slice(),
            Value::Null | Value::Bool(false) => return Ok(Vec::new()),
            Value::Bool(true) | Value::Int(_) | Value::Float(_) => {
                // Non-empty scalar passes `strlen` then fails `Util::strlen` in `self::decode`.
                return Err(SodiumError::type_error("String expected"));
            }
            other => {
                return Err(SodiumError::type_error(format!(
                    "strlen(): Argument #1 ($string) must be of type string, {} given",
                    php_debug_type(other)
                )));
            }
        };
        self.decode_no_padding_bytes(coerced)
    }
}
