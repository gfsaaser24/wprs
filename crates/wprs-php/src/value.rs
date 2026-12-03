//! PHP values use byte strings and insertion-ordered arrays. No request globals.

use indexmap::{Equivalent, IndexMap};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};

const FX_K: u64 = 0x517c_c1b7_2722_0a95;

#[derive(Clone, Copy, Debug, Default)]
pub struct FastBuildHasher;

pub struct FastHasher(u64);

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(FX_K);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let chunk: [u8; 8] = bytes[..8].try_into().expect("8 bytes");
            self.add(u64::from_ne_bytes(chunk));
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            let chunk: [u8; 4] = bytes[..4].try_into().expect("4 bytes");
            self.add(u64::from(u32::from_ne_bytes(chunk)));
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            let chunk: [u8; 2] = bytes[..2].try_into().expect("2 bytes");
            self.add(u64::from(u16::from_ne_bytes(chunk)));
            bytes = &bytes[2..];
        }
        if let Some(&b) = bytes.first() {
            self.add(u64::from(b));
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }

    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.add(i as u64);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
}

impl BuildHasher for FastBuildHasher {
    type Hasher = FastHasher;

    #[inline]
    fn build_hasher(&self) -> FastHasher {
        static SEED: OnceLock<u64> = OnceLock::new();
        let seed = *SEED.get_or_init(|| RandomState::new().hash_one(FX_K));
        FastHasher(seed)
    }
}

type FastIndexMap = IndexMap<Key, Value, FastBuildHasher>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Int(i64),
    String(Vec<u8>),
}

impl Hash for Key {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::Int(n) => {
                state.write_u8(0);
                state.write_i64(*n);
            }
            Self::String(bytes) => {
                state.write_u8(1);
                state.write_usize(bytes.len());
                state.write(bytes);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyRef<'a> {
    Int(i64),
    String(&'a [u8]),
}

impl Hash for KeyRef<'_> {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::Int(n) => {
                state.write_u8(0);
                state.write_i64(*n);
            }
            Self::String(bytes) => {
                state.write_u8(1);
                state.write_usize(bytes.len());
                state.write(bytes);
            }
        }
    }
}

impl Equivalent<Key> for KeyRef<'_> {
    #[inline]
    fn equivalent(&self, key: &Key) -> bool {
        match (self, key) {
            (Self::Int(a), Key::Int(b)) => a == b,
            (Self::String(a), Key::String(b)) => *a == b.as_slice(),
            _ => false,
        }
    }
}

#[inline]
fn parse_canonical_i64(bytes: &[u8]) -> Option<i64> {
    let first = *bytes.first()?;
    if first == b'0' {
        return (bytes.len() == 1).then_some(0);
    }
    let digits = if first == b'-' {
        let rest = &bytes[1..];
        if !matches!(rest.first(), Some(b'1'..=b'9')) {
            return None;
        }
        rest
    } else if matches!(first, b'1'..=b'9') {
        bytes
    } else {
        return None;
    };
    if digits.len() > 19 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    // All bytes are valid ASCII ('-' + digits), so from_utf8 always succeeds.
    std::str::from_utf8(bytes).ok()?.parse::<i64>().ok()
}

impl<'a> KeyRef<'a> {
    #[inline]
    fn from_bytes(bytes: &'a [u8]) -> Self {
        match parse_canonical_i64(bytes) {
            Some(integer) => Self::Int(integer),
            None => Self::String(bytes),
        }
    }
}

impl Key {
    /// PHP array-key conversion: only canonical signed decimal integer strings
    /// within the host's 64-bit integer range become integer keys.
    #[inline]
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        match parse_canonical_i64(&bytes) {
            Some(integer) => Self::Int(integer),
            None => Self::String(bytes),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PhpArray {
    entries: Option<Arc<FastIndexMap>>,
}

impl PartialEq for PhpArray {
    fn eq(&self, other: &Self) -> bool {
        match (&self.entries, &other.entries) {
            (None, None) => true,
            (None, Some(right)) => right.is_empty(),
            (Some(left), None) => left.is_empty(),
            (Some(left), Some(right)) => {
                left.len() == right.len()
                    && left
                        .iter()
                        .zip(right.iter())
                        .all(|(left, right)| left == right)
            }
        }
    }
}

impl PhpArray {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        if capacity == 0 {
            Self::default()
        } else {
            Self {
                entries: Some(Arc::new(IndexMap::with_capacity_and_hasher(
                    capacity,
                    FastBuildHasher,
                ))),
            }
        }
    }

    pub fn insert(&mut self, key: Key, value: Value) {
        let key = match key {
            Key::String(bytes) => Key::from_bytes(bytes),
            key => key,
        };
        Arc::make_mut(
            self.entries
                .get_or_insert_with(|| Arc::new(IndexMap::with_hasher(FastBuildHasher))),
        )
        .insert(key, value);
    }

    #[inline]
    pub fn get(&self, key: &Key) -> Option<&Value> {
        self.entries.as_deref()?.get(key)
    }

    #[inline]
    pub fn get_bytes(&self, bytes: &[u8]) -> Option<&Value> {
        self.entries.as_deref()?.get(&KeyRef::from_bytes(bytes))
    }

    pub fn get_mut(&mut self, key: &Key) -> Option<&mut Value> {
        if !self.entries.as_deref()?.contains_key(key) {
            return None;
        }
        Arc::make_mut(self.entries.as_mut()?).get_mut(key)
    }

    pub fn get_mut_bytes(&mut self, bytes: &[u8]) -> Option<&mut Value> {
        let key_ref = KeyRef::from_bytes(bytes);
        let idx = self.entries.as_deref()?.get_index_of(&key_ref)?;
        Arc::make_mut(self.entries.as_mut()?)
            .get_index_mut(idx)
            .map(|(_, v)| v)
    }

    pub fn remove(&mut self, key: &Key) -> Option<Value> {
        if !self.entries.as_deref()?.contains_key(key) {
            return None;
        }
        Arc::make_mut(self.entries.as_mut()?).shift_remove(key)
    }

    pub fn remove_bytes(&mut self, bytes: &[u8]) -> Option<Value> {
        let key_ref = KeyRef::from_bytes(bytes);
        if !self.entries.as_deref()?.contains_key(&key_ref) {
            return None;
        }
        Arc::make_mut(self.entries.as_mut()?).shift_remove(&key_ref)
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.as_deref().map_or(0, IndexMap::len)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.as_deref().is_none_or(IndexMap::is_empty)
    }

    /// O(1) identity check: returns true when both arrays share the exact same
    /// backing Arc or are both empty.
    #[inline]
    pub fn same_arc(&self, other: &Self) -> bool {
        match (&self.entries, &other.entries) {
            (None, None) => true,
            (None, Some(r)) => r.is_empty(),
            (Some(l), None) => l.is_empty(),
            (Some(l), Some(r)) => Arc::ptr_eq(l, r) || (l.is_empty() && r.is_empty()),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Key, &Value)> {
        self.entries
            .as_deref()
            .into_iter()
            .flat_map(|entries| entries.iter())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(Vec<u8>),
    Array(PhpArray),
    /// Objects are plain data here; class names never trigger constructors.
    Object {
        class: String,
        properties: PhpArray,
    },
}

impl Value {
    /// JSON test transport with PHP json_decode(..., true) semantics. JSON objects
    /// become associative PHP arrays, not PHP class instances.
    pub fn from_json(value: serde_json::Value) -> Self {
        stacker::maybe_grow(64 * 1024, 2 * 1024 * 1024, || Self::from_json_inner(value))
    }

    fn from_json_inner(value: serde_json::Value) -> Self {
        match value {
            serde_json::Value::Null => Self::Null,
            serde_json::Value::Bool(value) => Self::Bool(value),
            serde_json::Value::Number(value) => match value.as_i64() {
                Some(value) => Self::Int(value),
                None => Self::Float(
                    value
                        .as_f64()
                        .unwrap_or_else(|| value.to_string().parse().expect("valid JSON number")),
                ),
            },
            serde_json::Value::String(value) => Self::String(value.into_bytes()),
            serde_json::Value::Array(values) => {
                let mut array = PhpArray::with_capacity(values.len());
                for (index, value) in values.into_iter().enumerate() {
                    array.insert(Key::Int(index as i64), Self::from_json(value));
                }
                Self::Array(array)
            }
            serde_json::Value::Object(values) => {
                let mut array = PhpArray::with_capacity(values.len());
                for (key, value) in values {
                    array.insert(Key::from_bytes(key.into_bytes()), Self::from_json(value));
                }
                Self::Array(array)
            }
        }
    }

    /// O(1) identity check for fast unchanged detection (e.g. after filters):
    /// returns true when `self` and `other` are guaranteed equal without
    /// traversing nested arrays or objects.
    #[inline]
    pub fn same_arc(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => a.to_bits() == b.to_bits() && !a.is_nan(),
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a.same_arc(b),
            (
                Self::Object {
                    class: c1,
                    properties: p1,
                },
                Self::Object {
                    class: c2,
                    properties: p2,
                },
            ) => c1 == c2 && p1.same_arc(p2),
            _ => false,
        }
    }

    /// PHP boolean conversion, exercised through WordPress wp_validate_boolean
    /// (wp-includes/functions.php) and its oracle-generated vectors.
    pub fn to_bool(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(value) => *value,
            Self::Int(value) => *value != 0,
            Self::Float(value) => *value != 0.0,
            Self::String(value) => !value.is_empty() && value != b"0",
            Self::Array(value) => !value.is_empty(),
            Self::Object { .. } => true,
        }
    }

    /// PHP is_numeric / numeric arithmetic conversion, exercised by
    /// wp-includes/class-wp-object-cache.php::incr and decr oracle vectors.
    /// Unlike integer casts, a numeric string must be numeric in its entirety.
    pub fn numeric_value(&self) -> Option<Self> {
        match self {
            Self::Int(_) | Self::Float(_) => Some(self.clone()),
            Self::String(bytes) => {
                let (start, end) = numeric_prefix(bytes)?;
                if !bytes[end..].iter().all(|b| b" \t\n\r\x0b\x0c".contains(b)) {
                    return None;
                }
                let numeric = std::str::from_utf8(&bytes[start..end]).ok()?;
                numeric
                    .parse::<i64>()
                    .map(Self::Int)
                    .ok()
                    .or_else(|| numeric.parse::<f64>().map(Self::Float).ok())
            }
            _ => None,
        }
    }

    /// PHP 8 loose equality (`==`), exercised by WP_List_Util::filter()
    /// through the wp_filter_object_list and wp_list_filter golden suites.
    pub fn loose_eq(&self, other: &Self) -> bool {
        use Value::*;
        match (self, other) {
            (Null, String(s)) | (String(s), Null) => s.is_empty(),
            (Bool(_) | Null, _) | (_, Bool(_) | Null) => self.to_bool() == other.to_bool(),
            (Int(a), Int(b)) => a == b,
            (Int(_) | Float(_), Int(_) | Float(_)) => self.to_float() == other.to_float(),
            (Int(_) | Float(_), String(s)) | (String(s), Int(_) | Float(_)) => {
                let number = if matches!(self, String(_)) {
                    other
                } else {
                    self
                };
                match String(s.clone()).numeric_value() {
                    Some(Int(a)) if matches!(number, Int(_)) => Int(a) == *number,
                    Some(numeric) => numeric.to_float() == number.to_float(),
                    None => {
                        let text = match number {
                            Float(f) => crate::storage::php_float_string(*f).into_bytes(),
                            _ => number.to_int().to_string().into_bytes(),
                        };
                        text == *s
                    }
                }
            }
            (String(a), String(b)) => {
                match (
                    String(a.clone()).numeric_value(),
                    String(b.clone()).numeric_value(),
                ) {
                    (Some(Int(x)), Some(Int(y))) => x == y,
                    (Some(x), Some(y)) => x.to_float() == y.to_float(),
                    _ => a == b,
                }
            }
            (Array(a), Array(b)) => {
                a.iter().count() == b.iter().count()
                    && a.iter()
                        .all(|(k, v)| b.get(k).is_some_and(|w| v.loose_eq(w)))
            }
            _ => false,
        }
    }

    /// PHP integer conversion, exercised through WordPress absint
    /// (wp-includes/load.php), including numeric prefixes and overflow.
    pub fn to_int(&self) -> i64 {
        match self {
            Self::Null => 0,
            Self::Bool(value) => i64::from(*value),
            Self::Int(value) => *value,
            Self::Float(value) => float_to_int(*value),
            Self::String(value) => numeric_string_to_int(value),
            Self::Array(value) => i64::from(!value.is_empty()),
            Self::Object { .. } => 1,
        }
    }

    /// PHP `(float)` conversion: a string's leading numeric prefix
    /// (strtod, correctly rounded), 0 when it has none.
    pub fn to_float(&self) -> f64 {
        match self {
            Self::Null => 0.0,
            Self::Bool(value) => f64::from(u8::from(*value)),
            Self::Int(value) => *value as f64,
            Self::Float(value) => *value,
            Self::String(value) => numeric_prefix(value).map_or(0.0, |(start, end)| {
                std::str::from_utf8(&value[start..end])
                    .ok()
                    .and_then(|n| n.parse::<f64>().ok())
                    .unwrap_or(0.0)
            }),
            Self::Array(value) => f64::from(u8::from(!value.is_empty())),
            Self::Object { .. } => 1.0,
        }
    }
    /// PHP `(string)` conversion for scalar values.
    pub fn to_string_bytes(&self) -> Vec<u8> {
        match self {
            Self::Null => Vec::new(),
            Self::Bool(true) => b"1".to_vec(),
            Self::Bool(false) => Vec::new(),
            Self::Int(i) => i.to_string().into_bytes(),
            Self::Float(f) => crate::storage::php_float_string(*f).into_bytes(),
            Self::String(s) => s.clone(),
            Self::Array(_) => b"Array".to_vec(),
            Self::Object { .. } => Vec::new(),
        }
    }
}

impl Value {
    /// The operand an arithmetic operator sees: ints and floats as they are,
    /// null and bools as ints, a string's leading numeric prefix as an int
    /// (a float when it has a fraction or exponent, or overflows), 0 without one.
    pub fn to_number(&self) -> Value {
        match self {
            Self::Int(_) | Self::Float(_) => self.clone(),
            Self::String(bytes) => match numeric_prefix(bytes) {
                Some((start, end)) => {
                    let text =
                        std::str::from_utf8(&bytes[start..end]).expect("numeric prefix is ASCII");
                    match text.parse::<i64>() {
                        Ok(n) if !text.contains(['.', 'e', 'E']) => Self::Int(n),
                        _ => Self::Float(self.to_float()),
                    }
                }
                None => Self::Int(0),
            },
            other => Self::Int(other.to_int()),
        }
    }
}

fn float_to_int(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    // PHP's float cast wraps at the integer width. Rust's native cast saturates.
    const MODULUS: f64 = 18_446_744_073_709_551_616.0;
    const SIGN: f64 = 9_223_372_036_854_775_808.0;
    let value = value.trunc() % MODULUS;
    if value >= SIGN {
        (value - MODULUS) as i64
    } else if value < -SIGN {
        (value + MODULUS) as i64
    } else {
        value as i64
    }
}

fn numeric_prefix(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut start = 0;
    while bytes
        .get(start)
        .is_some_and(|b| b" \t\n\r\x0b\x0c".contains(b))
    {
        start += 1;
    }
    let mut end = start;
    if matches!(bytes.get(end), Some(b'+' | b'-')) {
        end += 1;
    }
    let mut digits = 0;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
        digits += 1;
    }
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut exponent_end = end + 1;
        if matches!(bytes.get(exponent_end), Some(b'+' | b'-')) {
            exponent_end += 1;
        }
        let exponent_start = exponent_end;
        while bytes.get(exponent_end).is_some_and(u8::is_ascii_digit) {
            exponent_end += 1;
        }
        if exponent_end > exponent_start {
            end = exponent_end;
        }
    }
    Some((start, end))
}

fn numeric_string_to_int(bytes: &[u8]) -> i64 {
    let Some((start, end)) = numeric_prefix(bytes) else {
        return 0;
    };
    let numeric = std::str::from_utf8(&bytes[start..end]).expect("numeric prefix is ASCII");
    if let Ok(value) = numeric.parse::<i64>() {
        value
    } else {
        // Finite numeric strings saturate; nonfinite numeric strings cast to
        // zero, like nonfinite direct floats. Finite direct floats wrap instead.
        numeric
            .parse::<f64>()
            .map(|v| if v.is_finite() { v as i64 } else { 0 })
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_on_write_isolates_mutations_and_preserves_sharing_on_misses() {
        let mut original = PhpArray::new();
        original.insert(Key::from_bytes(b"a".to_vec()), Value::Int(1));
        original.insert(Key::from_bytes(b"b".to_vec()), Value::Int(2));

        let mut copy = original.clone();
        assert!(Arc::ptr_eq(
            original.entries.as_ref().unwrap(),
            copy.entries.as_ref().unwrap()
        ));

        // Missing-key get_mut/remove must not detach the shared map.
        assert!(
            copy.get_mut(&Key::from_bytes(b"missing".to_vec()))
                .is_none()
        );
        assert!(copy.remove(&Key::from_bytes(b"missing".to_vec())).is_none());
        assert!(Arc::ptr_eq(
            original.entries.as_ref().unwrap(),
            copy.entries.as_ref().unwrap()
        ));

        // Mutating copy detaches and leaves original untouched.
        if let Some(slot) = copy.get_mut(&Key::from_bytes(b"a".to_vec())) {
            *slot = Value::Int(99);
        }
        assert_eq!(
            original.get(&Key::from_bytes(b"a".to_vec())),
            Some(&Value::Int(1))
        );
        assert_eq!(
            copy.get(&Key::from_bytes(b"a".to_vec())),
            Some(&Value::Int(99))
        );

        // Removing all entries makes it equal to a freshly constructed empty array.
        let mut emptied = PhpArray::new();
        emptied.insert(Key::Int(0), Value::Bool(true));
        emptied.remove(&Key::Int(0));
        assert!(emptied.is_empty());
        assert_eq!(emptied, PhpArray::new());
        assert_eq!(PhpArray::new(), emptied);

        // NaN entries still follow IEEE PartialEq semantics even when sharing storage.
        let mut nan_arr = PhpArray::new();
        nan_arr.insert(Key::Int(0), Value::Float(f64::NAN));
        let nan_clone = nan_arr.clone();
        assert_ne!(nan_arr, nan_clone);
    }
}
