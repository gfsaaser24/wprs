//! `WpOrg\Requests\Utility\CaseInsensitiveDictionary` and
//! `WpOrg\Requests\Response\Headers` (which appends values and joins them with
//! commas when read).
use super::{Thrown, invalid_argument, zend_type};
use wprs_php::{Key, PhpArray, Value};

const DICTIONARY: &str = "WpOrg\\Requests\\Utility\\CaseInsensitiveDictionary";
const HEADERS: &str = "WpOrg\\Requests\\Response\\Headers";

#[derive(Clone, Debug)]
pub struct Dictionary {
    pub data: PhpArray,
    headers: bool,
}

fn exception(message: &str) -> Thrown {
    Thrown {
        class: "WpOrg\\Requests\\Exception",
        message: message.to_owned(),
    }
}

/// An array offset as PHP resolves it, after `strtolower()` for strings.
fn key_of(offset: &Value) -> Key {
    match offset {
        Value::String(s) => Key::from_bytes(s.to_ascii_lowercase()),
        Value::Int(i) => Key::Int(*i),
        Value::Bool(b) => Key::Int(i64::from(*b)),
        Value::Float(f) => Key::Int(*f as i64),
        _ => Key::from_bytes(Vec::new()),
    }
}

/// `implode( ',', $values )` over scalar members.
fn implode(values: &PhpArray) -> Vec<u8> {
    let parts: Vec<Vec<u8>> = values
        .iter()
        .map(|(_, v)| match v {
            Value::Array(_) => b"Array".to_vec(),
            other => other.to_string_bytes(),
        })
        .collect();
    parts.join(&b',')
}

impl Dictionary {
    /// `new CaseInsensitiveDictionary( $data )` (or `Headers`).
    pub fn new(headers: bool, data: &Value) -> Result<Self, Thrown> {
        let Value::Array(items) = data else {
            return Err(Thrown {
                class: "TypeError",
                message: format!(
                    "{DICTIONARY}::__construct(): Argument #1 ($data) must be of type array, {} given",
                    zend_type(data)
                ),
            });
        };
        let mut dictionary = Self {
            data: PhpArray::new(),
            headers,
        };
        for (key, value) in items.iter() {
            let offset = match key {
                Key::Int(i) => Value::Int(*i),
                Key::String(s) => Value::String(s.clone()),
            };
            dictionary.offset_set(&offset, value)?;
        }
        Ok(dictionary)
    }

    /// `offsetExists( $offset )`.
    pub fn offset_exists(&self, offset: &Value) -> bool {
        !matches!(self.data.get(&key_of(offset)), None | Some(Value::Null))
    }

    /// `offsetGet( $offset )`.
    pub fn offset_get(&self, offset: &Value) -> Result<Value, Thrown> {
        if self.headers {
            // isset( $offset, $this->data[$offset] ): a null offset is never set.
            if matches!(offset, Value::Null) {
                return Ok(Value::Null);
            }
            return match self.data.get(&key_of(offset)) {
                None | Some(Value::Null) => Ok(Value::Null),
                Some(value) => self.flatten(&value.clone()),
            };
        }
        Ok(match self.data.get(&key_of(offset)) {
            None | Some(Value::Null) => Value::Null,
            Some(value) => value.clone(),
        })
    }

    /// `offsetSet( $offset, $value )`.
    pub fn offset_set(&mut self, offset: &Value, value: &Value) -> Result<(), Thrown> {
        if matches!(offset, Value::Null) {
            return Err(exception("Object is a dictionary, not a list"));
        }
        let key = key_of(offset);
        if self.headers {
            let mut list = match self.data.get(&key) {
                Some(Value::Array(list)) => list.clone(),
                _ => PhpArray::new(),
            };
            let next = list.iter().count() as i64;
            list.insert(Key::Int(next), value.clone());
            self.data.insert(key, Value::Array(list));
        } else {
            self.data.insert(key, value.clone());
        }
        Ok(())
    }

    /// `offsetUnset( $offset )`.
    pub fn offset_unset(&mut self, offset: &Value) {
        self.data.remove(&key_of(offset));
    }

    /// `getAll()`.
    pub fn get_all(&self) -> Value {
        Value::Array(self.data.clone())
    }

    /// `getValues( $offset )` (Headers).
    pub fn get_values(&self, offset: &Value) -> Result<Value, Thrown> {
        if !matches!(offset, Value::String(_) | Value::Int(_)) {
            return Err(invalid_argument(
                HEADERS,
                "getValues",
                1,
                "$offset",
                "string|int",
                offset,
            ));
        }
        Ok(self
            .data
            .get(&key_of(offset))
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// `flatten( $value )` (Headers).
    pub fn flatten(&self, value: &Value) -> Result<Value, Thrown> {
        match value {
            Value::String(_) => Ok(value.clone()),
            Value::Array(values) => Ok(Value::String(implode(values))),
            other => Err(invalid_argument(
                HEADERS,
                "flatten",
                1,
                "$value",
                "string|array",
                other,
            )),
        }
    }

    /// `getIterator()` read to the end: key and value pairs (Headers values are
    /// flattened by their `FilteredIterator`).
    pub fn iterate(&self) -> Result<Vec<(Key, Value)>, Thrown> {
        self.data
            .iter()
            .map(|(k, v)| {
                let value = if self.headers {
                    self.flatten(v)?
                } else {
                    v.clone()
                };
                Ok((k.clone(), value))
            })
            .collect()
    }
}

/// `WpOrg\Requests\Utility\FilteredIterator`: an array iterator that maps
/// every value through a callback. Callables are the builtin string functions
/// `strtoupper`, `strrev` and `trim`, or a `Wprs_Rq_Cb` object (which returns null).
#[derive(Clone, Debug)]
pub struct FilteredIterator {
    data: PhpArray,
    callback: Option<Value>,
}

fn builtin_callable(value: &Value) -> bool {
    match value {
        Value::String(s) => matches!(s.as_slice(), b"strtoupper" | b"strrev" | b"trim"),
        Value::Object { class, .. } => class == "Wprs_Rq_Cb",
        _ => false,
    }
}

impl FilteredIterator {
    /// `new FilteredIterator( $data, $callback )`.
    pub fn new(data: &Value, callback: &Value) -> Result<Self, Thrown> {
        let iterable = matches!(data, Value::Array(_));
        if matches!(data, Value::Object { .. }) || !iterable {
            return Err(invalid_argument(
                "WpOrg\\Requests\\Utility\\FilteredIterator",
                "__construct",
                1,
                "$data",
                "iterable",
                data,
            ));
        }
        let Value::Array(data) = data else {
            unreachable!()
        };
        Ok(Self {
            data: data.clone(),
            callback: builtin_callable(callback).then(|| callback.clone()),
        })
    }

    /// `__wakeup()`.
    pub fn wakeup(&mut self) {
        self.callback = None;
    }

    /// Reading the iterator to its end: `current()` for every element.
    pub fn collect(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (k, v) in self.data.iter() {
            let value = match &self.callback {
                None => v.clone(),
                Some(Value::String(f)) => {
                    let bytes = v.to_string_bytes();
                    match f.as_slice() {
                        b"strtoupper" => Value::String(bytes.to_ascii_uppercase()),
                        b"strrev" => Value::String(bytes.into_iter().rev().collect()),
                        _ => Value::String(wprs_php::functions::trim_default(&bytes).to_vec()),
                    }
                }
                Some(_) => Value::Null,
            };
            out.insert(k.clone(), value);
        }
        out
    }
}
