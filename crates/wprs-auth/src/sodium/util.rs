//! Port of `ParagonIE_Sodium_Core_Util` (`wp-includes/sodium_compat/src/Core/Util.php`).

use super::{SodiumError, php_debug_type, php_gettype, php_shr, require_string};
use sha2::{Digest, Sha256, Sha512};
use wprs_php::Value;

pub const U32_MAX: u32 = 0xFFFF_FFFF;

/// `ParagonIE_Sodium_Core_Util::abs($integer, $size = 0)`
pub fn abs(integer: &Value, size: Option<&Value>) -> Result<i64, SodiumError> {
    let integer = integer.to_int();
    let real_size: i64 = 63;
    let size_val = size.map_or(0, Value::to_int);
    let shift = if size_val != 0 {
        size_val.wrapping_sub(1)
    } else {
        real_size
    };
    let negative = -(php_shr(integer, shift)? & 1);
    let carry = php_shr(negative, real_size)? & 1;
    Ok((integer ^ negative).wrapping_add(carry))
}

/// Byte-level bitwise AND for equal-length byte slices.
pub fn and_bytes(a: &[u8], b: &[u8]) -> Result<Vec<u8>, SodiumError> {
    if a.len() != b.len() {
        return Err(SodiumError::sodium(
            "Both strings must be of equal length to combine with bitwise AND",
        ));
    }
    Ok(a.iter().zip(b.iter()).map(|(&x, &y)| x & y).collect())
}

/// `ParagonIE_Sodium_Core_Util::andStrings($a, $b)`
pub fn and_strings(a: &Value, b: &Value) -> Result<Vec<u8>, SodiumError> {
    let a = require_string(a, "Argument 1 must be a string")?;
    let b = require_string(b, "Argument 2 must be a string")?;
    and_bytes(a, b)
}

/// Constant-time lowercase hex encoding.
pub fn bin2hex_bytes(binary: &[u8]) -> Vec<u8> {
    let mut hex = Vec::with_capacity(binary.len() * 2);
    for &byte in binary {
        let c = i32::from(byte & 0x0f);
        let b = i32::from(byte >> 4);
        hex.push((87 + b + (((b - 10) >> 8) & !38)) as u8);
        hex.push((87 + c + (((c - 10) >> 8) & !38)) as u8);
    }
    hex
}

/// `ParagonIE_Sodium_Core_Util::bin2hex($binaryString)`
pub fn bin2hex(binary: &Value) -> Result<Vec<u8>, SodiumError> {
    let bytes = require_string(
        binary,
        format!(
            "Argument 1 must be a string, {} given.",
            php_gettype(binary)
        ),
    )?;
    Ok(bin2hex_bytes(bytes))
}

/// Constant-time uppercase hex encoding.
pub fn bin2hex_upper_bytes(binary: &[u8]) -> Vec<u8> {
    let mut hex = Vec::with_capacity(binary.len() * 2);
    for &byte in binary {
        let c = i32::from(byte & 0x0f);
        let b = i32::from(byte >> 4);
        hex.push((55 + b + (((b - 10) >> 8) & !6)) as u8);
        hex.push((55 + c + (((c - 10) >> 8) & !6)) as u8);
    }
    hex
}

/// `ParagonIE_Sodium_Core_Util::bin2hexUpper($bin_string)`
pub fn bin2hex_upper(binary: &Value) -> Result<Vec<u8>, SodiumError> {
    let bytes = require_string(binary, "String expected")?;
    Ok(bin2hex_upper_bytes(bytes))
}

/// `ParagonIE_Sodium_Core_Util::chrToInt($chr)`
pub fn chr_to_int(chr: &Value) -> Result<i64, SodiumError> {
    let bytes = require_string(
        chr,
        format!("Argument 1 must be a string, {} given.", php_gettype(chr)),
    )?;
    if bytes.len() != 1 {
        return Err(SodiumError::sodium(
            "chrToInt() expects a string that is exactly 1 character long",
        ));
    }
    Ok(i64::from(bytes[0]))
}

/// Byte-level little-endian constant-time comparison (`ParagonIE_Sodium_Core_Util::compare`).
pub fn compare_bytes(left: &[u8], right: &[u8], len: Option<usize>) -> Result<i64, SodiumError> {
    let (l_owned, r_owned);
    let (l_slice, r_slice, cmp_len) = match len {
        None => {
            let max_len = left.len().max(right.len());
            let mut l = Vec::with_capacity(max_len);
            l.extend_from_slice(left);
            l.resize(max_len, 0);
            let mut r = Vec::with_capacity(max_len);
            r.extend_from_slice(right);
            r.resize(max_len, 0);
            l_owned = l;
            r_owned = r;
            (l_owned.as_slice(), r_owned.as_slice(), max_len)
        }
        Some(n) => {
            if left.len() != right.len() {
                return Err(SodiumError::sodium(
                    "Argument #1 and argument #2 must have the same length",
                ));
            }
            (left, right, n)
        }
    };

    let mut gt: i64 = 0;
    let mut eq: i64 = 1;
    let mut i = cmp_len;
    while i != 0 {
        i -= 1;
        if i >= r_slice.len() || i >= l_slice.len() {
            return Err(SodiumError::sodium(
                "chrToInt() expects a string that is exactly 1 character long",
            ));
        }
        let r = i64::from(r_slice[i]);
        let l = i64::from(l_slice[i]);
        gt |= ((r - l) >> 8) & eq;
        eq &= ((r ^ l) - 1) >> 8;
    }
    Ok((gt + gt + eq) - 1)
}

/// `ParagonIE_Sodium_Core_Util::compare($left, $right, $len = null)`
pub fn compare(left: &Value, right: &Value, len: Option<&Value>) -> Result<i64, SodiumError> {
    let left_b = require_string(left, "String expected")?;
    let right_b = require_string(right, "String expected")?;
    let opt_len = match len {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.to_int().max(0) as usize),
    };
    compare_bytes(left_b, right_b, opt_len)
}

/// `ParagonIE_Sodium_Core_Util::declareScalarType(&$mixedVar = null, $type = 'void', $argumentIndex = 0)`
///
/// Returns the resulting value of `$mixedVar` after in-place validation/coercion.
pub fn declare_scalar_type(args: &[Value]) -> Result<Value, SodiumError> {
    if args.is_empty() {
        return Ok(Value::Null);
    }
    if args.len() == 1 {
        return Err(SodiumError::type_error(
            "Declared void, but passed a variable",
        ));
    }
    let mixed_var = &args[0];
    let real_type = php_gettype(mixed_var).to_ascii_lowercase();
    let type_str = String::from_utf8_lossy(&args[1].to_string_bytes()).to_ascii_lowercase();
    let arg_idx = args.get(2).map_or_else(
        || "0".to_owned(),
        |v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned(),
    );

    match type_str.as_str() {
        "null" => {
            if !matches!(mixed_var, Value::Null) {
                return Err(SodiumError::type_error(format!(
                    "Argument {arg_idx} must be null, {real_type} given."
                )));
            }
            Ok(Value::Null)
        }
        // Note: pinned PHP checks `in_array($type, $allow)` which is always true here,
        // so it unconditionally casts to int/bool/float.
        "integer" | "int" => Ok(Value::Int(mixed_var.to_int())),
        "boolean" | "bool" => Ok(Value::Bool(mixed_var.to_bool())),
        "string" => {
            if !matches!(mixed_var, Value::String(_)) {
                return Err(SodiumError::type_error(format!(
                    "Argument {arg_idx} must be a string, {real_type} given."
                )));
            }
            Ok(mixed_var.clone())
        }
        "decimal" | "double" | "float" => Ok(Value::Float(mixed_var.to_float())),
        "object" => {
            if !matches!(mixed_var, Value::Object { .. }) {
                return Err(SodiumError::type_error(format!(
                    "Argument {arg_idx} must be an object, {real_type} given."
                )));
            }
            Ok(mixed_var.clone())
        }
        "array" => match mixed_var {
            Value::Array(_) => Ok(mixed_var.clone()),
            Value::Object { class, .. } if class == "Wprs_Sodium_ArrayAccess" => {
                Ok(mixed_var.clone())
            }
            _ => Err(SodiumError::type_error(format!(
                "Argument {arg_idx} must be an array, {real_type} given."
            ))),
        },
        _ => Err(SodiumError::sodium(format!(
            "Unknown type ({real_type}) does not match expect type ({type_str})"
        ))),
    }
}

/// Constant-time byte slice equality.
pub fn hash_equals_bytes(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&a, &b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// `ParagonIE_Sodium_Core_Util::hashEquals($left, $right)`
pub fn hash_equals(left: &Value, right: &Value) -> Result<bool, SodiumError> {
    let left_b = require_string(
        left,
        format!("Argument 1 must be a string, {} given.", php_gettype(left)),
    )?;
    let right_b = require_string(
        right,
        format!("Argument 2 must be a string, {} given.", php_gettype(right)),
    )?;
    Ok(hash_equals_bytes(left_b, right_b))
}

/// `ParagonIE_Sodium_Core_Util::hash_update(&$hs, $data)` (protected)
///
/// Updates a SHA-256 or SHA-512 hash context with each chunk and returns the final raw digest.
pub fn hash_update_chunks(algo: &str, chunks: &[Vec<u8>]) -> Result<Vec<u8>, SodiumError> {
    match algo {
        "sha256" => {
            let mut hasher = Sha256::new();
            for chunk in chunks {
                hasher.update(chunk);
            }
            Ok(hasher.finalize().to_vec())
        }
        "sha512" => {
            let mut hasher = Sha512::new();
            for chunk in chunks {
                hasher.update(chunk);
            }
            Ok(hasher.finalize().to_vec())
        }
        other => Err(SodiumError::value_error(format!(
            "hash_init(): Argument #1 ($algo) must be a valid hashing algorithm ({other})"
        ))),
    }
}

/// Byte-level constant-time hex decoding.
pub fn hex2bin_bytes(
    hex_bytes: &[u8],
    ignore: &[u8],
    strict_padding: bool,
) -> Result<Vec<u8>, SodiumError> {
    let mut bin = Vec::with_capacity(hex_bytes.len() / 2);
    let mut c_acc: i32 = 0;
    let mut state: i32 = 0;
    // Matches PHP `if ($ignore && ...)`: empty string and "0" are falsy in PHP.
    let ignore_truthy = !ignore.is_empty() && ignore != b"0";

    for &byte in hex_bytes {
        let c = i32::from(byte);
        let c_num = c ^ 48;
        let c_num0 = (c_num - 10) >> 8;
        let c_alpha = (c & !32) - 55;
        let c_alpha0 = ((c_alpha - 10) ^ (c_alpha - 16)) >> 8;
        if (c_num0 | c_alpha0) == 0 {
            if ignore_truthy && state == 0 && ignore.contains(&byte) {
                continue;
            }
            return Err(SodiumError::range(
                "hex2bin() only expects hexadecimal characters",
            ));
        }
        let c_val = (c_num0 & c_num) | (c_alpha & c_alpha0);
        if state == 0 {
            c_acc = c_val * 16;
        } else {
            bin.push((c_acc | c_val) as u8);
        }
        state ^= 1;
    }
    if strict_padding && state != 0 {
        return Err(SodiumError::sodium(
            "Expected an even number of hexadecimal characters",
        ));
    }
    Ok(bin)
}

/// `ParagonIE_Sodium_Core_Util::hex2bin($hexString, $ignore = '', $strictPadding = false)`
pub fn hex2bin(
    hex_string: &Value,
    ignore: Option<&Value>,
    strict_padding: Option<&Value>,
) -> Result<Vec<u8>, SodiumError> {
    let hex_bytes = require_string(
        hex_string,
        format!(
            "Argument 1 must be a string, {} given.",
            php_gettype(hex_string)
        ),
    )?;
    let ignore_bytes = match ignore {
        None => &[][..],
        Some(Value::String(s)) => s.as_slice(),
        // Matches pinned PHP line 352 which formats `gettype($hexString)` instead of `$ignore`.
        Some(_) => {
            return Err(SodiumError::type_error(format!(
                "Argument 2 must be a string, {} given.",
                php_gettype(hex_string)
            )));
        }
    };
    let strict = strict_padding.is_some_and(Value::to_bool);
    hex2bin_bytes(hex_bytes, ignore_bytes, strict)
}

/// `ParagonIE_Sodium_Core_Util::intArrayToString(array $ints)`
pub fn int_array_to_string(ints: &Value) -> Result<Vec<u8>, SodiumError> {
    let arr = match ints {
        Value::Array(a) => a,
        other => {
            return Err(SodiumError::type_error(format!(
                "ParagonIE_Sodium_Core_Util::intArrayToString(): Argument #1 ($ints) must be of type array, {} given",
                php_debug_type(other)
            )));
        }
    };
    let mut out = Vec::new();
    for (key, val) in arr.iter() {
        if matches!(key, wprs_php::Key::String(_)) {
            return Err(SodiumError::argument_count(
                "pack() does not accept unknown named parameters",
            ));
        }
        out.push((val.to_int() & 0xff) as u8);
    }
    Ok(out)
}

/// `ParagonIE_Sodium_Core_Util::intToChr($int)`
pub fn int_to_chr(int_val: &Value) -> Result<Vec<u8>, SodiumError> {
    Ok(vec![(int_val.to_int() & 0xff) as u8])
}

/// `ParagonIE_Sodium_Core_Util::isMbStringOverride()` (protected)
pub fn is_mb_string_override() -> bool {
    false
}

/// Byte-level 24-bit little-endian load.
pub fn load_3_bytes(bytes: &[u8]) -> Result<i64, SodiumError> {
    if bytes.len() < 3 {
        return Err(SodiumError::range(format!(
            "String must be 3 bytes or more; {} given.",
            bytes.len()
        )));
    }
    Ok(i64::from(bytes[0]) | (i64::from(bytes[1]) << 8) | (i64::from(bytes[2]) << 16))
}

/// `ParagonIE_Sodium_Core_Util::load_3($string)`
pub fn load_3(string: &Value) -> Result<i64, SodiumError> {
    let bytes = require_string(
        string,
        format!(
            "Argument 1 must be a string, {} given.",
            php_gettype(string)
        ),
    )?;
    load_3_bytes(bytes)
}

/// Byte-level 32-bit little-endian unsigned load.
pub fn load_4_bytes(bytes: &[u8]) -> Result<i64, SodiumError> {
    if bytes.len() < 4 {
        return Err(SodiumError::range(format!(
            "String must be 4 bytes or more; {} given.",
            bytes.len()
        )));
    }
    Ok(i64::from(u32::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3],
    ])))
}

/// `ParagonIE_Sodium_Core_Util::load_4($string)`
pub fn load_4(string: &Value) -> Result<i64, SodiumError> {
    let bytes = require_string(
        string,
        format!(
            "Argument 1 must be a string, {} given.",
            php_gettype(string)
        ),
    )?;
    load_4_bytes(bytes)
}

/// Byte-level 64-bit little-endian load (matching PHP 8.3 `unpack('P', $string)`).
pub fn load64_le_bytes(bytes: &[u8]) -> Result<i64, SodiumError> {
    if bytes.len() < 4 {
        return Err(SodiumError::range(format!(
            "String must be 4 bytes or more; {} given.",
            bytes.len()
        )));
    }
    if bytes.len() < 8 {
        // On 64-bit PHP 8.3, `unpack('P', $str)` returns `false` on < 8 bytes,
        // and `(int) false[1]` evaluates to 0.
        return Ok(0);
    }
    Ok(i64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

/// `ParagonIE_Sodium_Core_Util::load64_le($string)`
pub fn load64_le(string: &Value) -> Result<i64, SodiumError> {
    let bytes = require_string(
        string,
        format!(
            "Argument 1 must be a string, {} given.",
            php_gettype(string)
        ),
    )?;
    load64_le_bytes(bytes)
}

/// `ParagonIE_Sodium_Core_Util::memcmp($left, $right)`
pub fn memcmp(left: &Value, right: &Value) -> Result<i64, SodiumError> {
    Ok(if hash_equals(left, right)? { 0 } else { -1 })
}

/// `ParagonIE_Sodium_Core_Util::mul($a, $b, $size = 0)`
pub fn mul(a: &Value, b: &Value, size: Option<&Value>) -> i64 {
    mul_ints(a.to_int(), b.to_int(), size.map_or(0, Value::to_int))
}

thread_local! {
    static FAST_MULT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `ParagonIE_Sodium_Compat::$fastMult`
pub fn fast_mult() -> bool {
    FAST_MULT.with(std::cell::Cell::get)
}

/// Set `ParagonIE_Sodium_Compat::$fastMult`; returns the previous value.
pub fn set_fast_mult(value: bool) -> bool {
    FAST_MULT.with(|c| c.replace(value))
}

/// `ParagonIE_Sodium_Core_Util::mul($a, $b, $size)` on plain integers.
///
/// Only `size + 1` low bits of `|b|` are processed, exactly as in PHP.
pub fn mul_ints(mut a: i64, b: i64, size: i64) -> i64 {
    if fast_mult() {
        // `if (ParagonIE_Sodium_Compat::$fastMult) return (int) ($a * $b);`
        return a.wrapping_mul(b);
    }
    let default_size: i64 = 63;
    let iterations = if size < 1 { default_size } else { size };

    let mut c: i64 = 0;
    let mask: i64 = -((b >> default_size) & 1);
    let mut b_pos: i64 = (b & !mask) | (mask & b.wrapping_neg());

    let mut i = iterations;
    while i >= 0 {
        c = c.wrapping_add(a & -(b_pos & 1));
        a = a.wrapping_shl(1);
        b_pos >>= 1;
        i -= 1;
    }
    (c & !mask) | (mask & c.wrapping_neg())
}

/// `ParagonIE_Sodium_Core_Util::numericTo64BitInteger($num)`
pub fn numeric_to_64bit_integer(num: &Value) -> (i64, i64) {
    let mut high: i64 = 0;
    let low: i64 = num.to_int() & 0xffff_ffff;
    let f = num.to_float();
    if f.abs() >= 1.0 {
        if f > 0.0 {
            let h = (f / 4_294_967_296.0).floor().min(4_294_967_295.0);
            high = Value::Float(h).to_int();
        } else {
            let trunc = Value::Float(f).to_int() as f64;
            let h = ((f - trunc) / 4_294_967_296.0).ceil();
            high = Value::Float(h).to_int();
        }
    }
    (high, low)
}

fn require_int_or_numeric(val: &Value) -> Result<i64, SodiumError> {
    match val {
        Value::Int(i) => Ok(*i),
        other if other.numeric_value().is_some() => Ok(other.to_int()),
        other => Err(SodiumError::type_error(format!(
            "Argument 1 must be an integer, {} given.",
            php_gettype(other)
        ))),
    }
}

/// Byte-level 24-bit big-endian store.
pub fn store_3_bytes(int: i64) -> [u8; 3] {
    let b = (int as u32).to_be_bytes();
    [b[1], b[2], b[3]]
}

/// `ParagonIE_Sodium_Core_Util::store_3($int)`
pub fn store_3(int: &Value) -> Result<Vec<u8>, SodiumError> {
    let n = require_int_or_numeric(int)?;
    Ok(store_3_bytes(n).to_vec())
}

/// Byte-level 32-bit little-endian store.
pub fn store32_le_bytes(int: i64) -> [u8; 4] {
    (int as u32).to_le_bytes()
}

/// `ParagonIE_Sodium_Core_Util::store32_le($int)`
pub fn store32_le(int: &Value) -> Result<Vec<u8>, SodiumError> {
    let n = require_int_or_numeric(int)?;
    Ok(store32_le_bytes(n).to_vec())
}

/// Byte-level 32-bit big-endian store.
pub fn store_4_bytes(int: i64) -> [u8; 4] {
    (int as u32).to_be_bytes()
}

/// `ParagonIE_Sodium_Core_Util::store_4($int)`
pub fn store_4(int: &Value) -> Result<Vec<u8>, SodiumError> {
    let n = require_int_or_numeric(int)?;
    Ok(store_4_bytes(n).to_vec())
}

/// Byte-level 64-bit little-endian store.
pub fn store64_le_bytes(int: i64) -> [u8; 8] {
    int.to_le_bytes()
}

/// `ParagonIE_Sodium_Core_Util::store64_le($int)`
pub fn store64_le(int: &Value) -> Result<Vec<u8>, SodiumError> {
    let n = require_int_or_numeric(int)?;
    Ok(store64_le_bytes(n).to_vec())
}

/// `ParagonIE_Sodium_Core_Util::stringToIntArray($string)`
pub fn string_to_int_array(string: &Value) -> Result<Vec<i64>, SodiumError> {
    let bytes = require_string(string, "String expected")?;
    Ok(bytes.iter().map(|&b| i64::from(b)).collect())
}

/// `ParagonIE_Sodium_Core_Util::strlen($str)`
pub fn strlen(str_val: &Value) -> Result<i64, SodiumError> {
    let bytes = require_string(str_val, "String expected")?;
    Ok(bytes.len() as i64)
}

/// Byte-level PHP `substr($str, $start, $length)`.
pub fn substr_bytes(bytes: &[u8], start: i64, length: Option<i64>) -> Vec<u8> {
    if length == Some(0) {
        return Vec::new();
    }
    let len = bytes.len() as i64;
    let from = if start < 0 {
        (len + start).max(0)
    } else {
        start
    };
    if from >= len {
        return Vec::new();
    }
    let to = match length {
        None => len,
        Some(l) if l < 0 => len + l,
        Some(l) => from.saturating_add(l).min(len),
    };
    if to <= from {
        return Vec::new();
    }
    bytes[from as usize..to as usize].to_vec()
}

/// `ParagonIE_Sodium_Core_Util::substr($str, $start = 0, $length = null)`
pub fn substr(
    str_val: &Value,
    start: Option<&Value>,
    length: Option<&Value>,
) -> Result<Vec<u8>, SodiumError> {
    let bytes = require_string(str_val, "String expected")?;
    let start_i = start.map_or(0, Value::to_int);
    let len_opt = match length {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.to_int()),
    };
    Ok(substr_bytes(bytes, start_i, len_opt))
}

/// `ParagonIE_Sodium_Core_Util::verify_16($a, $b)`
pub fn verify_16(a: &Value, b: &Value) -> Result<bool, SodiumError> {
    let a_b = require_string(a, "String expected")?;
    let b_b = require_string(b, "String expected")?;
    let a_sub = substr_bytes(a_b, 0, Some(16));
    let b_sub = substr_bytes(b_b, 0, Some(16));
    Ok(hash_equals_bytes(&a_sub, &b_sub))
}

/// `ParagonIE_Sodium_Core_Util::verify_32($a, $b)`
pub fn verify_32(a: &Value, b: &Value) -> Result<bool, SodiumError> {
    let a_b = require_string(a, "String expected")?;
    let b_b = require_string(b, "String expected")?;
    let a_sub = substr_bytes(a_b, 0, Some(32));
    let b_sub = substr_bytes(b_b, 0, Some(32));
    Ok(hash_equals_bytes(&a_sub, &b_sub))
}

/// Byte-level bitwise XOR matching PHP `$a ^ $b` (truncates to shorter length).
pub fn xor_bytes(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b.iter()).map(|(&x, &y)| x ^ y).collect()
}

/// `ParagonIE_Sodium_Core_Util::xorStrings($a, $b)`
pub fn xor_strings(a: &Value, b: &Value) -> Result<Vec<u8>, SodiumError> {
    let a_b = require_string(a, "Argument 1 must be a string")?;
    let b_b = require_string(b, "Argument 2 must be a string")?;
    Ok(xor_bytes(a_b, b_b))
}
