//! `getid3_lib` (wp-includes/ID3/getid3.lib.php): the integer helpers and the
//! `iconv_fallback_*` charset converters.
//!
//! Arguments are PHP values because the pinned functions are untyped: a
//! number where a string is expected is read through `strlen()`/`substr()`
//! (so it counts as its decimal text) but indexing it (`$string[$i]`) yields
//! null, which is what the converters see.
use wprs_php::Value;

/// A thrown PHP exception: its class and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thrown {
    pub class: &'static str,
    pub message: String,
}

impl Thrown {
    pub fn new(class: &'static str, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
        }
    }
}

type R<T> = Result<T, Thrown>;

fn type_error(builtin: &str, position: usize, name: &str, expected: &str, got: &str) -> Thrown {
    Thrown {
        class: "TypeError",
        message: format!(
            "{builtin}(): Argument #{position} (${name}) must be of type {expected}, {got} given"
        ),
    }
}

/// A `string` parameter of an internal function, weakly typed.
fn string_arg(builtin: &str, name: &str, value: &Value) -> R<Vec<u8>> {
    match value {
        Value::Array(_) => Err(type_error(builtin, 1, name, "string", "array")),
        other => Ok(other.to_string_bytes()),
    }
}

/// `$string[$i]` for every `$i < strlen( $string )`: bytes of a string, null
/// (`None`) for anything else.
fn indexed(builtin: &str, value: &Value) -> R<Vec<Option<u8>>> {
    let text = string_arg(builtin, "string", value)?;
    Ok(match value {
        Value::String(s) => s.iter().copied().map(Some).collect(),
        _ => vec![None; text.len()],
    })
}

/// A PHP int or float.
#[derive(Clone, Copy, Debug)]
enum Num {
    I(i64),
    F(f64),
}

impl Num {
    fn f(self) -> f64 {
        match self {
            Num::I(i) => i as f64,
            Num::F(f) => f,
        }
    }
    fn add(self, other: Num) -> Num {
        match (self, other) {
            (Num::I(a), Num::I(b)) => a.checked_add(b).map_or(Num::F(a as f64 + b as f64), Num::I),
            _ => Num::F(self.f() + other.f()),
        }
    }
    fn sub(self, other: Num) -> Num {
        match (self, other) {
            (Num::I(a), Num::I(b)) => a.checked_sub(b).map_or(Num::F(a as f64 - b as f64), Num::I),
            _ => Num::F(self.f() - other.f()),
        }
    }
    fn mul(self, other: Num) -> Num {
        match (self, other) {
            (Num::I(a), Num::I(b)) => a.checked_mul(b).map_or(Num::F(a as f64 * b as f64), Num::I),
            _ => Num::F(self.f() * other.f()),
        }
    }
    /// `/` with a non-zero divisor: an int when both are ints and it divides.
    fn div(self, other: Num) -> Num {
        match (self, other) {
            (Num::I(a), Num::I(b)) => {
                if b == -1 && a == i64::MIN {
                    Num::F(-(a as f64))
                } else if a % b == 0 {
                    Num::I(a / b)
                } else {
                    Num::F(a as f64 / b as f64)
                }
            }
            _ => Num::F(self.f() / other.f()),
        }
    }
    fn is_zero(self) -> bool {
        self.f() == 0.0
    }
    /// The integer an operator such as `&` or `>>` converts to.
    fn lval(self) -> i64 {
        match self {
            Num::I(i) => i,
            Num::F(f) => Value::Float(f).to_int(),
        }
    }
}

/// `pow( $base, $exp )` for non-negative int arguments.
fn pow_int(base: i64, exp: usize) -> Num {
    u32::try_from(exp)
        .ok()
        .and_then(|e| base.checked_pow(e))
        .map_or_else(|| Num::F((base as f64).powf(exp as f64)), Num::I)
}

/// The number an arithmetic operator makes of a number-like argument.
fn number_arg(value: &Value) -> Num {
    match value.to_number() {
        Value::Int(i) => Num::I(i),
        Value::Float(f) => Num::F(f),
        other => Num::I(other.to_int()),
    }
}

/// `$a < $k` for an int constant `k`, as PHP compares each scalar type.
fn less_than(value: &Value, k: i64) -> bool {
    match value {
        // null and bool compare as bools: only false is below a non-zero int.
        Value::Null | Value::Bool(false) => k != 0,
        Value::Bool(true) => false,
        _ => match number_arg(value) {
            Num::I(i) => i < k,
            Num::F(f) => f < k as f64,
        },
    }
}

/// The int a bitwise operator reads from a scalar.
fn int_of(value: &Value) -> i64 {
    number_arg(value).lval()
}

/// `chr( $codepoint )`.
fn chr(codepoint: i64) -> u8 {
    codepoint.rem_euclid(256) as u8
}

/// `getid3_lib::intValueSupported( $num )`.
pub fn int_value_supported(num: &Value) -> bool {
    match num {
        Value::Null | Value::Bool(_) | Value::Array(_) => false,
        // A string that is not wholly numeric is compared with the limits
        // written out as strings.
        Value::String(bytes) if num.numeric_value().is_none() => {
            bytes.as_slice() < i64::MAX.to_string().as_bytes()
                && bytes.as_slice() > i64::MIN.to_string().as_bytes()
        }
        other => match number_arg(other) {
            Num::I(i) => i < i64::MAX && i > i64::MIN,
            Num::F(f) => f < i64::MAX as f64 && f > i64::MIN as f64,
        },
    }
}

/// `getid3_lib::trunc( $floatnumber )`.
pub fn trunc(value: &Value) -> Value {
    let f = number_arg(value).f();
    let truncated = if f >= 1.0 {
        Some(f.floor())
    } else if f <= -1.0 {
        Some(f.ceil())
    } else {
        None
    };
    match truncated {
        None => Value::Int(0),
        Some(t) if t < i64::MAX as f64 && t > i64::MIN as f64 => Value::Int(t as i64),
        Some(t) => Value::Float(t),
    }
}

/// `getid3_lib::CastAsInt( $floatnum )`.
pub fn cast_as_int(value: &Value) -> Value {
    let f = match value {
        Value::Int(i) => *i as f64,
        other => other.to_float(),
    };
    let truncated = number_arg(&trunc(&Value::Float(f))).f();
    if truncated == f && f < i64::MAX as f64 && f > i64::MIN as f64 {
        Value::Int(f as i64)
    } else {
        Value::Float(f)
    }
}

fn cast_num(num: Num) -> Value {
    cast_as_int(&match num {
        Num::I(i) => Value::Int(i),
        Num::F(f) => Value::Float(f),
    })
}

/// `getid3_lib::BigEndian2Int( $byteword, $synchsafe, $signed )`.
pub fn big_endian2int(byteword: &Value, synchsafe: &Value, signed: &Value) -> R<Value> {
    let bytes = indexed("strlen", byteword)?;
    let len = bytes.len();
    if len == 0 {
        return Ok(Value::Bool(false));
    }
    let synchsafe = synchsafe.to_bool();
    let mut intvalue = Num::I(0);
    for (i, byte) in bytes.iter().enumerate() {
        let byte = i64::from(byte.unwrap_or(0));
        let place = len - 1 - i;
        let term = if synchsafe {
            Num::I(byte & 0x7F).mul(pow_int(2, place * 7))
        } else {
            Num::I(byte).mul(pow_int(256, place))
        };
        intvalue = intvalue.add(term);
    }
    if signed.to_bool() && !synchsafe {
        if len <= 8 {
            let mask = 0x80_i64.wrapping_shl((8 * (len - 1)) as u32);
            if intvalue.lval() & mask != 0 {
                let below = Num::I(mask).sub(Num::I(1));
                intvalue = Num::I(0).sub(Num::I(intvalue.lval() & below.lval()));
            }
        } else {
            return Err(Thrown {
                class: "Exception",
                message: format!(
                    "ERROR: Cannot have signed integers larger than 64-bits ({len}) in self::BigEndian2Int()"
                ),
            });
        }
    }
    Ok(cast_num(intvalue))
}

/// `getid3_lib::LittleEndian2Int( $byteword, $signed )`.
pub fn little_endian2int(byteword: &Value, signed: &Value) -> R<Value> {
    let reversed: Vec<u8> = string_arg("strrev", "string", byteword)?
        .into_iter()
        .rev()
        .collect();
    big_endian2int(&Value::String(reversed), &Value::Bool(false), signed)
}

/// `str_pad( $string, $length, "\x00", STR_PAD_LEFT )`.
fn pad_left(mut string: Vec<u8>, length: i64) -> Vec<u8> {
    let length = usize::try_from(length).unwrap_or(0);
    if length > string.len() {
        let mut padded = vec![0; length - string.len()];
        padded.append(&mut string);
        padded
    } else {
        string
    }
}

fn pad_right(mut string: Vec<u8>, length: i64) -> Vec<u8> {
    let length = usize::try_from(length).unwrap_or(0);
    if length > string.len() {
        string.resize(length, 0);
    }
    string
}

fn less_than_zero(number: Num) -> bool {
    match number {
        Num::I(i) => i < 0,
        Num::F(f) => f < 0.0,
    }
}

/// `getid3_lib::BigEndian2String( $number, $minbytes, $synchsafe, $signed )`.
pub fn big_endian2string(
    number: &Value,
    minbytes: &Value,
    synchsafe: &Value,
    signed: &Value,
) -> R<Vec<u8>> {
    let mut number = number_arg(number);
    if less_than_zero(number) {
        return Err(Thrown {
            class: "Exception",
            message: "ERROR: self::BigEndian2String() does not support negative numbers".into(),
        });
    }
    let minbytes = minbytes.to_int();
    let (synchsafe, signed) = (synchsafe.to_bool(), signed.to_bool());
    let maskbyte: i64 = if synchsafe || signed { 0x7F } else { 0xFF };
    if signed {
        if minbytes > 8 {
            return Err(Thrown {
                class: "Exception",
                message:
                    "ERROR: Cannot have signed integers larger than 64-bits in self::BigEndian2String()"
                        .into(),
            });
        }
        let shift = 8 * (minbytes - 1);
        if shift < 0 {
            return Err(Thrown {
                class: "ArithmeticError",
                message: "Bit shift by negative number".into(),
            });
        }
        let mask = if shift >= 64 {
            0
        } else {
            0x80_i64.wrapping_shl(shift as u32)
        };
        number = Num::I(number.lval() & mask);
    }
    let mut out: Vec<u8> = Vec::new();
    while !number.is_zero() {
        let quotient = number.div(Num::I(maskbyte + 1));
        let q = quotient.f();
        let part = ((q - q.floor()) * maskbyte as f64).ceil();
        if !part.is_finite() {
            return Err(type_error("chr", 1, "codepoint", "int", "float"));
        }
        out.insert(0, chr(part as i64));
        number = Num::F(q.floor());
    }
    Ok(pad_left(out, minbytes))
}

/// `getid3_lib::LittleEndian2String( $number, $minbytes, $synchsafe )`.
pub fn little_endian2string(number: &Value, minbytes: &Value, synchsafe: &Value) -> R<Vec<u8>> {
    let (mask, shift) = if synchsafe.to_bool() {
        (127, 7)
    } else {
        (255, 8)
    };
    let mut number = match number {
        Value::Null | Value::Bool(_) => Num::I(int_of(number)),
        other => number_arg(other),
    };
    let mut out = Vec::new();
    while match number {
        Num::I(i) => i > 0,
        Num::F(f) => f > 0.0,
    } {
        let n = number.lval();
        out.push(chr(n & mask));
        number = Num::I(n >> shift);
    }
    Ok(pad_right(out, minbytes.to_int()))
}

/// `getid3_lib::iconv_fallback_int_utf8( $charval )`.
pub fn iconv_fallback_int_utf8(charval: &Value) -> Vec<u8> {
    let c = int_of(charval);
    if less_than(charval, 128) {
        vec![chr(c)]
    } else if less_than(charval, 2048) {
        vec![chr((c >> 6) | 0xC0), chr((c & 0x3F) | 0x80)]
    } else if less_than(charval, 65536) {
        vec![
            chr((c >> 12) | 0xE0),
            chr((c >> 6) | 0xC0),
            chr((c & 0x3F) | 0x80),
        ]
    } else {
        vec![
            chr((c >> 18) | 0xF0),
            chr((c >> 12) | 0xC0),
            chr((c >> 6) | 0xC0),
            chr((c & 0x3F) | 0x80),
        ]
    }
}

fn int_utf8(charval: i64) -> Vec<u8> {
    iconv_fallback_int_utf8(&Value::Int(charval))
}

/// `iconv_fallback_iso88591_utf8( $string, $bom )`.
pub fn iconv_fallback_iso88591_utf8(string: &Value, bom: &Value) -> R<Vec<u8>> {
    let mut out = if bom.to_bool() {
        vec![0xEF, 0xBB, 0xBF]
    } else {
        Vec::new()
    };
    for byte in indexed("strlen", string)? {
        out.extend(int_utf8(i64::from(byte.unwrap_or(0))));
    }
    Ok(out)
}

/// `iconv_fallback_iso88591_utf16be( $string, $bom )`.
pub fn iconv_fallback_iso88591_utf16be(string: &Value, bom: &Value) -> R<Vec<u8>> {
    let mut out = if bom.to_bool() {
        vec![0xFE, 0xFF]
    } else {
        Vec::new()
    };
    for byte in indexed("strlen", string)? {
        out.push(0);
        out.extend(byte);
    }
    Ok(out)
}

/// `iconv_fallback_iso88591_utf16le( $string, $bom )`.
pub fn iconv_fallback_iso88591_utf16le(string: &Value, bom: &Value) -> R<Vec<u8>> {
    let mut out = if bom.to_bool() {
        vec![0xFF, 0xFE]
    } else {
        Vec::new()
    };
    for byte in indexed("strlen", string)? {
        out.extend(byte);
        out.push(0);
    }
    Ok(out)
}

/// `iconv_fallback_iso88591_utf16( $string )`.
pub fn iconv_fallback_iso88591_utf16(string: &Value) -> R<Vec<u8>> {
    iconv_fallback_iso88591_utf16le(string, &Value::Bool(true))
}

/// The code points `iconv_fallback_utf8_*` read: the continuation bytes are
/// combined with `&` in the pinned source, so a multi-byte sequence is always
/// 0 and an invalid lead byte is dropped.
fn utf8_charvals(string: &Value) -> R<Vec<i64>> {
    let length = string_arg("strlen", "string", string)?.len();
    let bytes: Vec<u8> = match string {
        Value::String(s) => s.clone(),
        _ => Vec::new(),
    };
    let at = |i: usize| i64::from(bytes.get(i).copied().unwrap_or(0));
    let mut out = Vec::new();
    let mut offset = 0;
    while offset < length {
        let lead = at(offset);
        if lead | 0x07 == 0xF7 {
            out.push(
                ((lead & 0x07) << 18)
                    & ((at(offset + 1) & 0x3F) << 12)
                    & ((at(offset + 2) & 0x3F) << 6)
                    & (at(offset + 3) & 0x3F),
            );
            offset += 4;
        } else if lead | 0x0F == 0xEF {
            out.push(
                ((lead & 0x0F) << 12) & ((at(offset + 1) & 0x3F) << 6) & (at(offset + 2) & 0x3F),
            );
            offset += 3;
        } else if lead | 0x1F == 0xDF {
            out.push(((lead & 0x1F) << 6) & (at(offset + 1) & 0x3F));
            offset += 2;
        } else if lead | 0x7F == 0x7F {
            out.push(lead);
            offset += 1;
        } else {
            offset += 1;
        }
    }
    Ok(out)
}

/// `iconv_fallback_utf8_iso88591( $string )`.
pub fn iconv_fallback_utf8_iso88591(string: &Value) -> R<Vec<u8>> {
    Ok(utf8_charvals(string)?
        .into_iter()
        .map(|c| if c < 256 { c as u8 } else { b'?' })
        .collect())
}

/// `iconv_fallback_utf8_utf16be( $string, $bom )`.
pub fn iconv_fallback_utf8_utf16be(string: &Value, bom: &Value) -> R<Vec<u8>> {
    let mut out = if bom.to_bool() {
        vec![0xFE, 0xFF]
    } else {
        Vec::new()
    };
    for c in utf8_charvals(string)? {
        if c < 65536 {
            out.extend(big_endian2string(
                &Value::Int(c),
                &Value::Int(2),
                &Value::Bool(false),
                &Value::Bool(false),
            )?);
        } else {
            out.extend([0, b'?']);
        }
    }
    Ok(out)
}

/// `iconv_fallback_utf8_utf16le( $string, $bom )`.
pub fn iconv_fallback_utf8_utf16le(string: &Value, bom: &Value) -> R<Vec<u8>> {
    let mut out = if bom.to_bool() {
        vec![0xFF, 0xFE]
    } else {
        Vec::new()
    };
    for c in utf8_charvals(string)? {
        if c < 65536 {
            out.extend(little_endian2string(
                &Value::Int(c),
                &Value::Int(2),
                &Value::Bool(false),
            )?);
        } else {
            out.extend([b'?', 0]);
        }
    }
    Ok(out)
}

/// `iconv_fallback_utf8_utf16( $string )`.
pub fn iconv_fallback_utf8_utf16(string: &Value) -> R<Vec<u8>> {
    iconv_fallback_utf8_utf16le(string, &Value::Bool(true))
}

/// The 16-bit units of a UTF-16 string after an optional leading BOM; a lone
/// trailing byte is a unit of its own.
fn utf16_units(string: &Value, bom: &[u8], big: bool) -> R<Vec<i64>> {
    let mut bytes = string_arg("substr", "string", string)?;
    if bytes.starts_with(bom) {
        bytes.drain(..2);
    }
    bytes
        .chunks(2)
        .map(|pair| {
            let word = Value::String(pair.to_vec());
            let value = if big {
                big_endian2int(&word, &Value::Bool(false), &Value::Bool(false))
            } else {
                little_endian2int(&word, &Value::Bool(false))
            }?;
            Ok(value.to_int())
        })
        .collect()
}

/// `iconv_fallback_utf16be_utf8( $string )`.
pub fn iconv_fallback_utf16be_utf8(string: &Value) -> R<Vec<u8>> {
    Ok(utf16_units(string, &[0xFE, 0xFF], true)?
        .into_iter()
        .flat_map(int_utf8)
        .collect())
}

/// `iconv_fallback_utf16le_utf8( $string )`.
pub fn iconv_fallback_utf16le_utf8(string: &Value) -> R<Vec<u8>> {
    Ok(utf16_units(string, &[0xFF, 0xFE], false)?
        .into_iter()
        .flat_map(int_utf8)
        .collect())
}

fn latin1(units: Vec<i64>) -> Vec<u8> {
    units
        .into_iter()
        .map(|c| if c < 256 { c as u8 } else { b'?' })
        .collect()
}

/// `iconv_fallback_utf16be_iso88591( $string )`.
pub fn iconv_fallback_utf16be_iso88591(string: &Value) -> R<Vec<u8>> {
    Ok(latin1(utf16_units(string, &[0xFE, 0xFF], true)?))
}

/// `iconv_fallback_utf16le_iso88591( $string )`.
pub fn iconv_fallback_utf16le_iso88591(string: &Value) -> R<Vec<u8>> {
    Ok(latin1(utf16_units(string, &[0xFF, 0xFE], false)?))
}

/// `iconv_fallback_utf16_iso88591( $string )`: a string without a BOM comes
/// back as it was passed.
pub fn iconv_fallback_utf16_iso88591(string: &Value) -> R<Value> {
    let bytes = string_arg("substr", "string", string)?;
    Ok(match bytes.get(..2) {
        Some([0xFE, 0xFF]) => Value::String(iconv_fallback_utf16be_iso88591(&Value::String(
            bytes[2..].to_vec(),
        ))?),
        Some([0xFF, 0xFE]) => Value::String(iconv_fallback_utf16le_iso88591(&Value::String(
            bytes[2..].to_vec(),
        ))?),
        _ => string.clone(),
    })
}

/// `iconv_fallback_utf16_utf8( $string )`.
pub fn iconv_fallback_utf16_utf8(string: &Value) -> R<Value> {
    let bytes = string_arg("substr", "string", string)?;
    Ok(match bytes.get(..2) {
        Some([0xFE, 0xFF]) => Value::String(iconv_fallback_utf16be_utf8(&Value::String(
            bytes[2..].to_vec(),
        ))?),
        Some([0xFF, 0xFE]) => Value::String(iconv_fallback_utf16le_utf8(&Value::String(
            bytes[2..].to_vec(),
        ))?),
        _ => string.clone(),
    })
}

/// The type name PHP prints in an "Unsupported operand types" error.
fn operand_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

/// Whether a string starts with a number (after leading whitespace).
fn has_numeric_prefix(bytes: &[u8]) -> bool {
    let rest = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
        .map_or(&[][..], |i| &bytes[i..]);
    let rest = match rest.first() {
        Some(b'+' | b'-') => &rest[1..],
        _ => rest,
    };
    match rest {
        [d, ..] if d.is_ascii_digit() => true,
        [b'.', d, ..] => d.is_ascii_digit(),
        _ => false,
    }
}

/// An operand of an arithmetic operator: numbers, null and bools convert, a
/// string needs a leading number, anything else is an "Unsupported operand
/// types" TypeError.
fn operand(value: &Value, op: &str, left: &Value, right: &Value) -> R<Num> {
    let ok = match value {
        Value::Null | Value::Bool(_) | Value::Int(_) | Value::Float(_) => true,
        Value::String(bytes) => has_numeric_prefix(bytes),
        _ => false,
    };
    if ok {
        Ok(number_arg(value))
    } else {
        Err(Thrown {
            class: "TypeError",
            message: format!(
                "Unsupported operand types: {} {op} {}",
                operand_type(left),
                operand_type(right)
            ),
        })
    }
}

/// Whether a float converts to an int parameter without a TypeError.
fn fits_int(f: f64) -> bool {
    f.is_finite() && f >= i64::MIN as f64 && f < i64::MAX as f64
}

/// An `int` parameter of an internal function, weakly typed.
fn int_arg(builtin: &str, name: &str, value: &Value) -> R<i64> {
    let fail = || type_error(builtin, 1, name, "int", operand_type_name(value));
    match value {
        Value::Null => Ok(0),
        Value::Bool(b) => Ok(i64::from(*b)),
        Value::Int(i) => Ok(*i),
        Value::Float(f) => {
            if fits_int(*f) {
                Ok(f.trunc() as i64)
            } else {
                Err(fail())
            }
        }
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(i),
            Some(Value::Float(f)) if fits_int(f) => Ok(f.trunc() as i64),
            _ => Err(fail()),
        },
        _ => Err(fail()),
    }
}

/// The type name PHP prints in an argument TypeError.
fn operand_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(true) => "true",
        Value::Bool(false) => "false",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

/// `decbin( $num )`.
fn decbin(builtin_value: &Value) -> R<String> {
    Ok(format!(
        "{:b}",
        int_arg("decbin", "num", builtin_value)? as u64
    ))
}

fn pad_left_with(string: String, length: usize, fill: char) -> String {
    let have = string.chars().count();
    if have >= length {
        string
    } else {
        format!("{}{string}", fill.to_string().repeat(length - have))
    }
}

/// `getid3_lib::Bin2Dec( $binstring, $signed )`.
pub fn bin2dec(binstring: &Value, signed: &Value) -> R<Value> {
    let signed = signed.to_bool();
    if signed && matches!(binstring, Value::Array(_)) {
        return Err(type_error("substr", 1, "string", "string", "array"));
    }
    let mut signmult = 1;
    let mut text = string_arg("strlen", "string", binstring)?;
    if signed {
        let first = match binstring {
            Value::String(s) => s.first().copied(),
            _ => None,
        };
        if first == Some(b'1') {
            signmult = -1;
        }
        text.drain(..text.len().min(1));
    }
    let mut decvalue = Num::I(0);
    for i in 0..text.len() {
        let digit = text[text.len() - i - 1];
        let digit = if digit.is_ascii_digit() {
            i64::from(digit - b'0')
        } else {
            0
        };
        decvalue = decvalue.add(Num::I(digit).mul(pow_int(2, i)));
    }
    Ok(cast_num(decvalue.mul(Num::I(signmult))))
}

/// `getid3_lib::Dec2Bin( $number )`.
pub fn dec2bin(number: &Value) -> Vec<u8> {
    let numeric = match number {
        Value::Int(_) | Value::Float(_) => Some(number.clone()),
        Value::String(_) => number.numeric_value(),
        _ => None,
    };
    let Some(numeric) = numeric else {
        // trigger_error( ..., E_USER_WARNING ) and an empty string.
        return Vec::new();
    };
    let mut value = number_arg(&numeric);
    let mut zero_bytes = 0;
    while value.f() >= 256.0 {
        zero_bytes += 1;
        value = Num::F((value.f() / 256.0).floor());
    }
    let last = match value {
        Num::I(i) => i,
        Num::F(f) => Value::Float(f).to_int(),
    };
    let mut out = format!("{:b}", last as u64);
    out.push_str(&"00000000".repeat(zero_bytes));
    out.into_bytes()
}

/// `getid3_lib::Bin2String( $binstring )`.
pub fn bin2string(binstring: &Value) -> R<Vec<u8>> {
    let reversed: Vec<u8> = string_arg("strrev", "string", binstring)?
        .into_iter()
        .rev()
        .collect();
    let mut out: Vec<u8> = Vec::new();
    for chunk in reversed.chunks(8) {
        let forward: Vec<u8> = chunk.iter().rev().copied().collect();
        let value = bin2dec(&Value::String(forward), &Value::Bool(false))?;
        out.insert(0, chr(value.to_int()));
    }
    Ok(out)
}

/// `getid3_lib::BigEndian2Bin( $byteword )`.
pub fn big_endian2bin(byteword: &Value) -> R<Vec<u8>> {
    let mut out = String::new();
    for byte in indexed("strlen", byteword)? {
        out.push_str(&format!("{:08b}", byte.unwrap_or(0)));
    }
    Ok(out.into_bytes())
}

/// `getid3_lib::LittleEndian2Bin( $byteword )`.
pub fn little_endian2bin(byteword: &Value) -> R<Vec<u8>> {
    let reversed: Vec<u8> = string_arg("strrev", "string", byteword)?
        .into_iter()
        .rev()
        .collect();
    big_endian2bin(&Value::String(reversed))
}

fn value_of(num: Num) -> Value {
    match num {
        Num::I(i) => Value::Int(i),
        Num::F(f) => Value::Float(f),
    }
}

/// `getid3_lib::SafeDiv( $numerator, $denominator, $fallback )`.
pub fn safe_div(numerator: &Value, denominator: &Value, fallback: &Value) -> R<Value> {
    if !denominator.to_bool() {
        return Ok(fallback.clone());
    }
    divide(numerator, denominator)
}

/// `$numerator / $denominator`.
fn divide(numerator: &Value, denominator: &Value) -> R<Value> {
    let n = operand(numerator, "/", numerator, denominator)?;
    let d = operand(denominator, "/", numerator, denominator)?;
    if d.is_zero() {
        return Err(Thrown {
            class: "DivisionByZeroError",
            message: "Division by zero".into(),
        });
    }
    Ok(value_of(n.div(d)))
}

/// `getid3_lib::DecimalizeFraction( $fraction )`.
pub fn decimalize_fraction(fraction: &Value) -> R<Value> {
    let text = match fraction {
        Value::Array(_) => return Err(type_error("explode", 2, "string", "string", "array")),
        other => other.to_string_bytes(),
    };
    let mut parts = text.split(|b| *b == b'/');
    let numerator = Value::Int(Value::String(parts.next().unwrap_or(&[]).to_vec()).to_int());
    let denominator = parts
        .next()
        .map_or(Value::Null, |part| Value::String(part.to_vec()));
    let denominator = if denominator.to_bool() {
        denominator
    } else {
        Value::Int(1)
    };
    divide(&numerator, &denominator)
}

/// `getid3_lib::DecimalBinary2Float( $binarynumerator )`.
pub fn decimal_binary2float(binarynumerator: &Value) -> R<Value> {
    let numerator = bin2dec(binarynumerator, &Value::Bool(false))?;
    let length = string_arg("strlen", "string", binarynumerator)?.len();
    let denominator = bin2dec(
        &Value::String([b"1".to_vec(), vec![b'0'; length]].concat()),
        &Value::Bool(false),
    )?;
    divide(&numerator, &denominator)
}

fn substr(value: &Value, offset: usize, length: usize) -> R<Vec<u8>> {
    let bytes = string_arg("substr", "string", value)?;
    Ok(bytes.iter().skip(offset).take(length).copied().collect())
}

/// `BigEndian2Int( substr( $raw, $offset, $length ) )` as the operand of `+`
/// (false counts as 0).
fn raw_int(raw: &Value, offset: usize, length: usize) -> R<Num> {
    let part = Value::String(substr(raw, offset, length)?);
    let value = big_endian2int(&part, &Value::Bool(false), &Value::Bool(false))?;
    Ok(number_arg(&value))
}

fn fixed_point(whole: Num, fraction: Num, scale: i64) -> Value {
    let fraction = fraction.div(Num::I(scale)).f();
    Value::Float(whole.f() + fraction)
}

/// `getid3_lib::FixedPoint8_8( $rawdata )`.
pub fn fixed_point8_8(rawdata: &Value) -> R<Value> {
    Ok(fixed_point(
        raw_int(rawdata, 0, 1)?,
        raw_int(rawdata, 1, 1)?,
        256,
    ))
}

/// `getid3_lib::FixedPoint16_16( $rawdata )`.
pub fn fixed_point16_16(rawdata: &Value) -> R<Value> {
    Ok(fixed_point(
        raw_int(rawdata, 0, 2)?,
        raw_int(rawdata, 2, 2)?,
        65536,
    ))
}

/// `getid3_lib::FixedPoint2_30( $rawdata )`.
pub fn fixed_point2_30(rawdata: &Value) -> R<Value> {
    let binary = Value::String(big_endian2bin(rawdata)?);
    let whole = bin2dec(&Value::String(substr(&binary, 0, 2)?), &Value::Bool(false))?;
    let fraction = bin2dec(&Value::String(substr(&binary, 2, 30)?), &Value::Bool(false))?;
    Ok(fixed_point(
        number_arg(&whole),
        number_arg(&fraction),
        1 << 30,
    ))
}

/// `getid3_lib::DateMac2Unix( $macdate )`.
pub fn date_mac2unix(macdate: &Value) -> R<Value> {
    let operand_value = operand(macdate, "-", macdate, &Value::Int(2_082_844_800))?;
    Ok(cast_num(operand_value.sub(Num::I(2_082_844_800))))
}

/// `$value < 0` as PHP compares it.
fn is_negative(value: &Value) -> bool {
    match value {
        Value::Int(i) => *i < 0,
        Value::Float(f) => *f < 0.0,
        Value::String(bytes) => match value.numeric_value() {
            Some(Value::Int(i)) => i < 0,
            Some(Value::Float(f)) => f < 0.0,
            _ => bytes.as_slice() < b"0".as_slice(),
        },
        _ => false,
    }
}

/// An `int|float` parameter of an internal function.
fn number_param(builtin: &str, name: &str, value: &Value) -> R<Num> {
    match value {
        Value::Null => Ok(Num::I(0)),
        Value::Bool(b) => Ok(Num::I(i64::from(*b))),
        Value::Int(i) => Ok(Num::I(*i)),
        Value::Float(f) => Ok(Num::F(*f)),
        Value::String(_) => match value.numeric_value() {
            Some(Value::Int(i)) => Ok(Num::I(i)),
            Some(Value::Float(f)) => Ok(Num::F(f)),
            _ => Err(type_error(builtin, 1, name, "int|float", "string")),
        },
        other => Err(type_error(
            builtin,
            1,
            name,
            "int|float",
            operand_type_name(other),
        )),
    }
}

fn php_round(value: f64) -> f64 {
    wprs_php::functions::round(value, 0)
}

/// `getid3_lib::PlaytimeString( $seconds )`.
pub fn playtime_string(seconds: &Value) -> R<Vec<u8>> {
    let sign = if is_negative(seconds) { "-" } else { "" };
    let magnitude = match number_param("abs", "num", seconds)? {
        Num::I(i) => i.checked_abs().map_or(Num::F(-(i as f64)), Num::I),
        Num::F(f) => Num::F(f.abs()),
    };
    let seconds = php_round(magnitude.f());
    let to_int = |f: f64| Value::Float(f).to_int();
    let hours = to_int((seconds / 3600.0).floor());
    let minutes_left = Num::F(seconds).sub(Num::I(3600).mul(Num::I(hours)));
    let minutes = to_int((minutes_left.f() / 60.0).floor());
    let rest = Num::F(seconds)
        .sub(Num::I(3600).mul(Num::I(hours)))
        .sub(Num::I(60).mul(Num::I(minutes)));
    let secs = to_int(php_round(rest.f()));
    let mut out = String::from(sign);
    if hours != 0 {
        out.push_str(&format!("{hours}:"));
        out.push_str(&pad_left_with(minutes.to_string(), 2, '0'));
    } else {
        out.push_str(&minutes.to_string());
    }
    out.push(':');
    out.push_str(&pad_left_with(secs.to_string(), 2, '0'));
    Ok(out.into_bytes())
}

/// The key a scalar becomes in an array offset, `None` when it matches no
/// integer key of a small list.
fn small_key(value: &Value) -> Option<i64> {
    match value {
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(Value::Float(*f).to_int()),
        Value::String(bytes) => {
            let text = std::str::from_utf8(bytes).ok()?;
            let canonical = match text.strip_prefix('-') {
                Some(rest) => !rest.is_empty() && rest != "0",
                None => true,
            };
            let digits = text.strip_prefix('-').unwrap_or(text);
            let plain = !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0'));
            if canonical && plain {
                text.parse::<i64>().ok()
            } else {
                None
            }
        }
        _ => None,
    }
}

fn lookup(code: &Value, names: &[&'static str]) -> R<Vec<u8>> {
    if let Value::Array(_) = code {
        return Err(Thrown {
            class: "TypeError",
            message: "Cannot access offset of type array in isset or empty".into(),
        });
    }
    Ok(small_key(code)
        .and_then(|k| usize::try_from(k).ok())
        .and_then(|k| names.get(k))
        .map_or_else(Vec::new, |name| name.as_bytes().to_vec()))
}

/// `getid3_lib::RGADnameLookup( $namecode )`.
pub fn rgad_name_lookup(namecode: &Value) -> R<Vec<u8>> {
    lookup(
        namecode,
        &["not set", "Track Gain Adjustment", "Album Gain Adjustment"],
    )
}

/// `getid3_lib::RGADoriginatorLookup( $originatorcode )`.
pub fn rgad_originator_lookup(originatorcode: &Value) -> R<Vec<u8>> {
    lookup(
        originatorcode,
        &[
            "unspecified",
            "pre-set by artist/producer/mastering engineer",
            "set by user",
            "determined automatically",
        ],
    )
}

/// `getid3_lib::RGADadjustmentLookup( $rawadjustment, $signbit )`.
pub fn rgad_adjustment_lookup(rawadjustment: &Value, signbit: &Value) -> Value {
    let mut adjustment = rawadjustment.to_float() / 10.0;
    if signbit.loose_eq(&Value::Int(1)) {
        adjustment *= -1.0;
    }
    Value::Float(adjustment)
}

/// `getid3_lib::RGADgainString( $namecode, $originatorcode, $replaygain )`.
pub fn rgad_gain_string(
    namecode: &Value,
    originatorcode: &Value,
    replaygain: &Value,
) -> R<Vec<u8>> {
    let signbit = if is_negative(replaygain) { '1' } else { '0' };
    let scaled = operand(replaygain, "*", replaygain, &Value::Int(10))?.mul(Num::I(10));
    let stored = Value::Float(php_round(scaled.f())).to_int();
    let mut out = pad_left_with(decbin(namecode)?, 3, '0');
    out.push_str(&pad_left_with(decbin(originatorcode)?, 3, '0'));
    out.push(signbit);
    out.push_str(&pad_left_with(decbin(&Value::Int(stored))?, 9, '0'));
    Ok(out.into_bytes())
}

/// `getid3_lib::RGADamplitude2dB( $amplitude )`.
pub fn rgad_amplitude2db(amplitude: &Value) -> R<Value> {
    let number = match amplitude {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        Value::String(_) => match amplitude.numeric_value() {
            Some(n) => n.to_float(),
            None => return Err(type_error("log10", 1, "num", "float", "string")),
        },
        other => {
            return Err(type_error(
                "log10",
                1,
                "num",
                "float",
                operand_type_name(other),
            ));
        }
    };
    Ok(Value::Float(20.0 * number.log10()))
}

/// `getid3_lib::trimNullByte( $string )`.
pub fn trim_null_byte(string: &Value) -> R<Vec<u8>> {
    let bytes = string_arg("trim", "string", string)?;
    let start = bytes.iter().position(|b| *b != 0).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|b| *b != 0).map_or(start, |i| i + 1);
    Ok(bytes[start..end].to_vec())
}

fn replace_all(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if subject[i..].starts_with(search) {
            out.extend_from_slice(replace);
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

fn image_ext(subject: &[u8]) -> Vec<u8> {
    let mut text = subject.to_vec();
    for (search, replace) in [("image/", ""), ("x-", ""), ("jpeg", "jpg")] {
        text = replace_all(&text, search.as_bytes(), replace.as_bytes());
    }
    text
}

/// `getid3_lib::ImageExtFromMime( $mime_type )`.
pub fn image_ext_from_mime(mime_type: &Value) -> Value {
    match mime_type {
        Value::Array(items) => {
            let mut out = wprs_php::PhpArray::new();
            for (key, item) in items.iter() {
                out.insert(
                    key.clone(),
                    Value::String(image_ext(&item.to_string_bytes())),
                );
            }
            Value::Array(out)
        }
        other => Value::String(image_ext(&other.to_string_bytes())),
    }
}

/// `getid3_lib::BigEndian2Float( $byteword )`.
pub fn big_endian2float(byteword: &Value) -> R<Value> {
    let bitword = big_endian2bin(byteword)?;
    if bitword.is_empty() || bitword == b"0" {
        return Ok(Value::Int(0));
    }
    let negative = bitword[0] == b'1';
    let sign = |f: f64| if negative { -f } else { f };
    let slice = |start: usize, len: usize| Value::String(substr_bytes(&bitword, start, len));
    let bits = string_arg("strlen", "string", byteword)?.len() * 8;
    let (exponent_bits, fraction_bits): (i64, usize) = match bits {
        32 => (8, 23),
        64 => (11, 52),
        80 => {
            let exponent_value = bin2dec(&slice(1, 15), &Value::Bool(false))?;
            let normalized = i64::from(bitword.get(16).is_some_and(|b| *b == b'1'));
            let fraction = decimal_binary2float(&slice(17, 63))?;
            let exponent = pow_signed(2, number_arg(&exponent_value).lval() - 16383);
            let fraction = Num::I(normalized).add(number_arg(&fraction));
            return Ok(Value::Float(sign(exponent.mul(fraction).f())));
        }
        _ => return Ok(Value::Bool(false)),
    };
    let exponent_string = slice(1, exponent_bits as usize);
    let fraction_string = slice(exponent_bits as usize + 1, fraction_bits);
    let exponent = number_arg(&bin2dec(&exponent_string, &Value::Bool(false))?);
    let fraction = number_arg(&bin2dec(&fraction_string, &Value::Bool(false))?);
    let all_ones = pow_signed(2, exponent_bits).sub(Num::I(1));
    let value = if exponent.f() == all_ones.f() && fraction.f() != 0.0 {
        f64::NAN
    } else if exponent.f() == all_ones.f() {
        if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        }
    } else if exponent.f() == 0.0 && fraction.f() == 0.0 {
        if negative { -0.0 } else { 0.0 }
    } else if exponent.f() == 0.0 {
        let scale = pow_signed(2, -(pow_signed(2, exponent_bits - 1).sub(Num::I(2)).lval()));
        sign(
            scale
                .mul(number_arg(&decimal_binary2float(&fraction_string)?))
                .f(),
        )
    } else {
        let bias = pow_signed(2, exponent_bits - 1).sub(Num::I(1));
        let scale = pow_signed(2, exponent.sub(bias).lval());
        let mantissa = Num::I(1).add(number_arg(&decimal_binary2float(&fraction_string)?));
        sign(scale.mul(mantissa).f())
    };
    Ok(Value::Float(value))
}

fn substr_bytes(bytes: &[u8], start: usize, len: usize) -> Vec<u8> {
    bytes.iter().skip(start).take(len).copied().collect()
}

/// `pow( $base, $exp )` for any int exponent.
fn pow_signed(base: i64, exp: i64) -> Num {
    if exp >= 0 {
        pow_int(base, exp as usize)
    } else {
        Num::F((base as f64).powf(exp as f64))
    }
}

/// `getid3_lib::LittleEndian2Float( $byteword )`.
pub fn little_endian2float(byteword: &Value) -> R<Value> {
    let reversed: Vec<u8> = string_arg("strrev", "string", byteword)?
        .into_iter()
        .rev()
        .collect();
    big_endian2float(&Value::String(reversed))
}

fn key_value(key: &wprs_php::Key) -> Value {
    match key {
        wprs_php::Key::Int(i) => Value::Int(*i),
        wprs_php::Key::String(s) => Value::String(s.clone()),
    }
}

fn value_key(value: &Value) -> Option<wprs_php::Key> {
    match value {
        Value::Int(i) => Some(wprs_php::Key::Int(*i)),
        Value::String(s) => Some(wprs_php::Key::from_bytes(s.clone())),
        _ => None,
    }
}

/// `isset( $array[$key] )`.
fn isset(array: &wprs_php::PhpArray, key: &wprs_php::Key) -> bool {
    array.get(key).is_some_and(|v| !matches!(v, Value::Null))
}

/// `$a > $b` / `$a < $b` for numbers (the values getID3 compares here).
fn number_cmp(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        _ => a
            .to_float()
            .partial_cmp(&b.to_float())
            .unwrap_or(std::cmp::Ordering::Equal),
    }
}

fn extremum(data: &Value, returnkey: &Value, want: std::cmp::Ordering) -> Value {
    let mut value = Value::Bool(false);
    let mut key = Value::Bool(false);
    if let Value::Array(items) = data {
        for (k, v) in items.iter() {
            if matches!(v, Value::Array(_)) {
                continue;
            }
            if matches!(value, Value::Bool(false)) || number_cmp(v, &value) == want {
                value = v.clone();
                key = key_value(k);
            }
        }
    }
    if returnkey.to_bool() { key } else { value }
}

/// `getid3_lib::array_max( $arraydata, $returnkey )`.
pub fn array_max(data: &Value, returnkey: &Value) -> Value {
    extremum(data, returnkey, std::cmp::Ordering::Greater)
}

/// `getid3_lib::array_min( $arraydata, $returnkey )`.
pub fn array_min(data: &Value, returnkey: &Value) -> Value {
    extremum(data, returnkey, std::cmp::Ordering::Less)
}

/// `getid3_lib::array_merge_clobber( $array1, $array2 )`.
pub fn array_merge_clobber(array1: &Value, array2: &Value) -> Value {
    let (Value::Array(first), Value::Array(second)) = (array1, array2) else {
        return Value::Bool(false);
    };
    let mut new = first.clone();
    for (key, val) in second.iter() {
        let merged = match (val, new.get(key)) {
            (Value::Array(_), Some(existing @ Value::Array(_))) => {
                array_merge_clobber(existing, val)
            }
            _ => val.clone(),
        };
        new.insert(key.clone(), merged);
    }
    Value::Array(new)
}

/// `getid3_lib::array_merge_noclobber( $array1, $array2 )`.
pub fn array_merge_noclobber(array1: &Value, array2: &Value) -> Value {
    let (Value::Array(first), Value::Array(second)) = (array1, array2) else {
        return Value::Bool(false);
    };
    let mut new = first.clone();
    for (key, val) in second.iter() {
        match (val, new.get(key)) {
            (Value::Array(_), Some(existing @ Value::Array(_))) => {
                let merged = array_merge_noclobber(existing, val);
                new.insert(key.clone(), merged);
            }
            _ if !isset(&new, key) => new.insert(key.clone(), val.clone()),
            _ => {}
        }
    }
    Value::Array(new)
}

/// `array_flip()`: only int and string values flip; the rest are skipped.
fn flip(array: &wprs_php::PhpArray) -> wprs_php::PhpArray {
    let mut out = wprs_php::PhpArray::new();
    for (key, value) in array.iter() {
        if let Some(new_key) = value_key(value) {
            out.insert(new_key, key_value(key));
        }
    }
    out
}

/// `getid3_lib::flipped_array_merge_noclobber( $array1, $array2 )`.
pub fn flipped_array_merge_noclobber(array1: &Value, array2: &Value) -> Value {
    let (Value::Array(first), Value::Array(second)) = (array1, array2) else {
        return Value::Bool(false);
    };
    let mut new = flip(first);
    for (key, _) in flip(second).iter() {
        if !isset(&new, key) {
            let count = new.iter().count() as i64;
            new.insert(key.clone(), Value::Int(count));
        }
    }
    Value::Array(flip(&new))
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// `getid3_lib::CreateDeepArray( $ArrayPath, $Separator, $Value )`.
pub fn create_deep_array(path: &Value, separator: &Value, value: &Value) -> R<Value> {
    let path = string_arg("ltrim", "string", path)?;
    let separator = string_arg("ltrim", "characters", separator)?;
    let start = path
        .iter()
        .position(|b| !separator.contains(b))
        .unwrap_or(path.len());
    let path = &path[start..];
    let mut out = wprs_php::PhpArray::new();
    if let Some(pos) = find(path, &separator, 0) {
        let inner = create_deep_array(
            &Value::String(path[pos + 1..].to_vec()),
            &Value::String(separator),
            value,
        )?;
        out.insert(wprs_php::Key::String(path[..pos].to_vec()), inner);
    } else {
        out.insert(wprs_php::Key::String(path.to_vec()), value.clone());
    }
    Ok(Value::Array(out))
}

/// `getid3_lib::fileextension( $filename, $numextensions )`.
pub fn fileextension(filename: &Value, numextensions: &Value) -> R<Vec<u8>> {
    let name = string_arg("strstr", "haystack", filename)?;
    if !name.contains(&b'.') {
        return Ok(Vec::new());
    }
    let reversed: Vec<u8> = name.iter().rev().copied().collect();
    let mut offset = 0usize;
    for _ in 0..numextensions.to_int().max(0) {
        match find(&reversed, b".", offset + 1) {
            Some(found) => offset = found,
            None => return Ok(Vec::new()),
        }
    }
    Ok(reversed[..offset].iter().rev().copied().collect())
}

/// `getid3_lib::mb_basename( $path, $suffix )`.
pub fn mb_basename(path: &Value, suffix: &Value) -> R<Vec<u8>> {
    let path = string_arg("rtrim", "string", path)?;
    let suffix = string_arg("basename", "suffix", suffix)?;
    let end = path
        .iter()
        .rposition(|b| *b != b'/' && *b != b' ')
        .map_or(0, |p| p + 1);
    let trimmed = &path[..end];
    let last = trimmed.rsplit(|b| *b == b'/').next().unwrap_or(&[]);
    let mut name = Vec::with_capacity(last.len() + 1);
    name.push(b'X');
    name.extend_from_slice(last);
    if !suffix.is_empty() && suffix.len() < name.len() && name.ends_with(&suffix) {
        name.truncate(name.len() - suffix.len());
    }
    Ok(name[1..].to_vec())
}

/// `htmlentities( $text, $flags, $charset )` for the text getID3 feeds it here:
/// ASCII, plus the two bytes of the UTF-8 `¤`. `quotes` is `ENT_QUOTES`.
fn htmlentities_ascii(text: &[u8], quotes: bool, latin1: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'\'' if quotes => out.extend_from_slice(b"&#039;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            0xC2 if !latin1 && text.get(i + 1) == Some(&0xA4) => {
                out.extend_from_slice(b"&curren;");
                i += 1;
            }
            0xC2 if latin1 => out.extend_from_slice(b"&Acirc;"),
            0xA4 if latin1 => out.extend_from_slice(b"&curren;"),
            other => out.push(other),
        }
        i += 1;
    }
    out
}

/// `getid3_lib::PrintHexBytes( $string, $hex, $spaces, $htmlencoding )`.
pub fn print_hex_bytes(
    string: &Value,
    hex: &Value,
    spaces: &Value,
    htmlencoding: &Value,
) -> R<Vec<u8>> {
    let bytes = string_arg("strlen", "string", string)?;
    let (hex, spaces) = (hex.to_bool(), spaces.to_bool());
    let mut out = Vec::new();
    for b in &bytes {
        if hex {
            out.extend_from_slice(format!("{b:02x}").as_bytes());
        } else {
            out.push(b' ');
            if (0x20..=0x7E).contains(b) {
                out.push(*b);
            } else {
                out.extend_from_slice("\u{a4}".as_bytes());
            }
        }
        if spaces {
            out.push(b' ');
        }
    }
    if !htmlencoding.to_bool() {
        return Ok(out);
    }
    let charset = match htmlencoding {
        Value::Bool(true) => b"UTF-8".to_vec(),
        other => other.to_string_bytes(),
    };
    let latin1 = charset.eq_ignore_ascii_case(b"ISO-8859-1");
    Ok(htmlentities_ascii(&out, true, latin1))
}

/// `getid3_lib::MultiByteCharString2HTML( $string, $charset )`.
pub fn multi_byte_char_string2html(string: &Value, charset: &Value) -> R<Vec<u8>> {
    let string = string_arg("strlen", "string", string)?;
    let charset_text = string_arg("strtolower", "string", charset)?;
    let lower = charset_text.to_ascii_lowercase();
    let mut out = Vec::new();
    match lower.as_slice() {
        b"1251" | b"1252" | b"866" | b"932" | b"936" | b"950" | b"big5" | b"big5-hkscs"
        | b"cp1251" | b"cp1252" | b"cp866" | b"euc-jp" | b"eucjp" | b"gb2312" | b"ibm866"
        | b"iso-8859-1" | b"iso-8859-15" | b"iso8859-1" | b"iso8859-15" | b"koi8-r"
        | b"koi8-ru" | b"koi8r" | b"shift_jis" | b"sjis" | b"win-1251" | b"windows-1251"
        | b"windows-1252" => {
            if matches!(lower.as_slice(), b"iso-8859-1" | b"iso8859-1") {
                for b in &string {
                    match *b {
                        b'&' => out.extend_from_slice(b"&amp;"),
                        b'"' => out.extend_from_slice(b"&quot;"),
                        b'<' => out.extend_from_slice(b"&lt;"),
                        b'>' => out.extend_from_slice(b"&gt;"),
                        160..=255 => {
                            out.push(b'&');
                            out.extend_from_slice(LATIN1_ENTITIES[(*b - 160) as usize].as_bytes());
                            out.push(b';');
                        }
                        other => out.push(other),
                    }
                }
            } else {
                out = htmlentities_ascii(&string, false, false);
            }
        }
        b"utf-8" => {
            let len = string.len();
            let mut i = 0;
            while i < len {
                let b = string[i] as i64;
                let cont = |j: usize| (string[j] as i64) & 0x3F;
                let mut charval = 0i64;
                if b < 0x80 {
                    charval = b;
                } else if (b & 0xF0) >> 4 == 0x0F && i + 3 < len {
                    charval = (b & 0x07) << 18;
                    charval += cont(i + 1) << 12;
                    charval += cont(i + 2) << 6;
                    charval += cont(i + 3);
                    i += 3;
                } else if (b & 0xE0) >> 5 == 0x07 && i + 2 < len {
                    charval = (b & 0x0F) << 12;
                    charval += cont(i + 1) << 6;
                    charval += cont(i + 2);
                    i += 2;
                } else if (b & 0xC0) >> 6 == 0x03 && i + 1 < len {
                    charval = (b & 0x1F) << 6;
                    charval += cont(i + 1);
                    i += 1;
                }
                if (32..=127).contains(&charval) {
                    out.extend(htmlentities_ascii(&[charval as u8], true, false));
                } else {
                    out.extend_from_slice(format!("&#{charval};").as_bytes());
                }
                i += 1;
            }
        }
        b"utf-16le" | b"utf-16be" => {
            let little = lower.as_slice() == b"utf-16le";
            let mut i = 0;
            while i < string.len() {
                let pair = &string[i..(i + 2).min(string.len())];
                let charval = match (pair, little) {
                    ([a, b], true) => *a as i64 + ((*b as i64) << 8),
                    ([a, b], false) => ((*a as i64) << 8) + *b as i64,
                    ([a], _) => *a as i64,
                    _ => 0,
                };
                if (32..=127).contains(&charval) {
                    out.push(charval as u8);
                } else {
                    out.extend_from_slice(format!("&#{charval};").as_bytes());
                }
                i += 2;
            }
        }
        _ => {
            out.extend_from_slice(b"ERROR: Character set \"");
            out.extend_from_slice(&charset_text);
            out.extend_from_slice(b"\" not supported in MultiByteCharString2HTML()");
        }
    }
    Ok(out)
}

/// `getid3_lib::recursiveMultiByteCharString2HTML( $data, $charset )`.
pub fn recursive_multi_byte_char_string2html(data: &Value, charset: &Value) -> R<Value> {
    match data {
        Value::String(_) => Ok(Value::String(multi_byte_char_string2html(data, charset)?)),
        Value::Array(items) => {
            let mut out = wprs_php::PhpArray::new();
            for (key, value) in items.iter() {
                out.insert(
                    key.clone(),
                    recursive_multi_byte_char_string2html(value, charset)?,
                );
            }
            Ok(Value::Array(out))
        }
        other => Ok(other.clone()),
    }
}

/// `getid3_lib::Float2BinaryDecimal( $floatvalue )` for finite numbers that fit
/// an integer part.
pub fn float2binary_decimal(floatvalue: &Value) -> Vec<u8> {
    let maxbits = 128;
    let intpart = trunc(floatvalue);
    let mut floatpart = match (floatvalue, &intpart) {
        (Value::Float(f), Value::Int(i)) => (f - *i as f64).abs(),
        (Value::Float(f), Value::Float(g)) => (f - g).abs(),
        _ => 0.0,
    };
    let mut bits = Vec::new();
    while floatpart != 0.0 && bits.len() < maxbits {
        floatpart *= 2.0;
        let t = if floatpart >= 1.0 {
            floatpart.floor()
        } else {
            0.0
        };
        bits.extend_from_slice(format!("{}", t as i64).as_bytes());
        floatpart -= t;
    }
    let int_bits = match intpart {
        Value::Int(i) => format!("{:b}", i as u64),
        Value::Float(f) => format!("{:b}", f as u64),
        _ => "0".into(),
    };
    let mut out = int_bits.into_bytes();
    out.push(b'.');
    out.extend(bits);
    out
}

/// `getid3_lib::NormalizeBinaryPoint( $binarypointnumber, $maxbits )`. A string
/// without a `1` bit never terminates in PHP; here it is an explicit error.
pub fn normalize_binary_point(number: &[u8], maxbits: i64) -> R<Value> {
    let mut s = number.to_vec();
    if !s.contains(&b'.') {
        let mut t = b"0.".to_vec();
        t.extend_from_slice(&s);
        s = t;
    } else if s[0] == b'.' {
        s.insert(0, b'0');
    }
    let mut exponent = 0i64;
    let mut guard = 0;
    while s.first() != Some(&b'1') || s.get(1) != Some(&b'.') {
        guard += 1;
        if guard > 100_000 || s.is_empty() {
            return Err(Thrown {
                class: "Error",
                message: "NormalizeBinaryPoint: no 1 bit (PHP loops forever)".into(),
            });
        }
        if s.get(1) == Some(&b'.') {
            exponent -= 1;
            let mut t = s.get(2).map(|b| vec![*b]).unwrap_or_default();
            t.push(b'.');
            t.extend_from_slice(s.get(3..).unwrap_or(&[]));
            s = t;
        } else {
            let pointpos = s.iter().position(|b| *b == b'.').unwrap_or(0) as i64;
            exponent += pointpos - 1;
            s.retain(|b| *b != b'.');
            let mut t = vec![s[0], b'.'];
            t.extend_from_slice(&s[1..]);
            s = t;
        }
    }
    let want = maxbits + 2;
    if want >= 0 {
        s.truncate(want as usize);
        while (s.len() as i64) < want {
            s.push(b'0');
        }
    } else {
        let keep = (s.len() as i64 + want).max(0) as usize;
        s.truncate(keep);
    }
    let mut out = wprs_php::PhpArray::new();
    out.insert(
        wprs_php::Key::String(b"normalized".to_vec()),
        Value::String(s),
    );
    out.insert(
        wprs_php::Key::String(b"exponent".to_vec()),
        Value::Int(exponent),
    );
    Ok(Value::Array(out))
}

/// `getid3_lib::Float2String( $floatvalue, $bits )`.
pub fn float2string(floatvalue: &Value, bits: &Value) -> R<Value> {
    let width = match bits {
        Value::Bool(true) => Some(32),
        other => match other.numeric_value() {
            Some(Value::Int(n)) => Some(n),
            Some(Value::Float(f)) if f.fract() == 0.0 => Some(f as i64),
            _ => None,
        },
    };
    let (exponentbits, fractionbits) = match width {
        Some(32) => (8i64, 23i64),
        Some(64) => (11, 52),
        _ => return Ok(Value::Bool(false)),
    };
    let non_negative = match floatvalue {
        Value::Int(i) => *i >= 0,
        other => other.to_float() >= 0.0,
    };
    let signbit = if non_negative { b'0' } else { b'1' };
    let normalized = normalize_binary_point(&float2binary_decimal(floatvalue), fractionbits)?;
    let Value::Array(parts) = normalized else {
        return Ok(Value::Bool(false));
    };
    let norm = match parts.get_bytes(b"normalized") {
        Some(Value::String(s)) => s.clone(),
        _ => Vec::new(),
    };
    let exponent = match parts.get_bytes(b"exponent") {
        Some(Value::Int(n)) => *n,
        _ => 0,
    };
    let biased = (1i64 << (exponentbits - 1)) - 1 + exponent;
    let mut exp_bits = format!("{:b}", biased as u64).into_bytes();
    while (exp_bits.len() as i64) < exponentbits {
        exp_bits.insert(0, b'0');
    }
    let mut fraction = norm.get(2..).unwrap_or(&[]).to_vec();
    while (fraction.len() as i64) < fractionbits {
        fraction.push(b'0');
    }
    let mut all = vec![signbit];
    all.extend(exp_bits);
    all.extend(fraction);
    let number = bin2dec(&Value::String(all), &Value::Bool(false))?;
    let bytes = big_endian2string(
        &number,
        &Value::Int(width.unwrap_or(0) % 8),
        &Value::Bool(false),
        &Value::Bool(false),
    )?;
    Ok(Value::String(bytes))
}

/// HTML 4.01 entity names for ISO-8859-1 bytes 0xA0..=0xFF.
const LATIN1_ENTITIES: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro",
    "para", "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest",
    "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute",
    "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute",
    "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute",
    "THORN", "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil",
    "egrave", "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde",
    "ograve", "oacute", "ocirc", "otilde", "ouml", "divide", "oslash", "ugrave", "uacute", "ucirc",
    "uuml", "yacute", "thorn", "yuml",
];
