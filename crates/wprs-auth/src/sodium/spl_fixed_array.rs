//! Port of `SplFixedArray` (`wp-includes/sodium_compat/src/PHP52/SplFixedArray.php`).
//!
//! Preserves PHP array insertion order and internal array pointer semantics
//! (including `valid()`'s `next()`/`prev()` behaviour and `toArray()`'s `ksort()`).
use super::SodiumError;
use wprs_php::{Key, PhpArray, Value};

#[derive(Debug, Clone)]
pub struct SplFixedArray {
    entries: Vec<(i64, Value)>,
    cursor: Option<usize>,
    /// Tracks Zend Engine packed-array `nNumUsed` while `HT_IS_PACKED` holds
    /// (`None` once converted to a hash table).
    packed_used: Option<i64>,
    size: Value,
}

impl SplFixedArray {
    /// `new SplFixedArray( $size = 0 )`.
    pub fn new(size: Value) -> Self {
        Self {
            entries: Vec::new(),
            cursor: None,
            packed_used: Some(0),
            size,
        }
    }

    fn key_index(&self, k: i64) -> Option<usize> {
        self.entries.iter().position(|(ek, _)| *ek == k)
    }

    /// `count()`.
    pub fn count(&self) -> i64 {
        self.entries.len() as i64
    }

    /// `toArray()` — `ksort($this->internalArray); return (array) $this->internalArray;`.
    pub fn to_array(&mut self) -> PhpArray {
        if self.entries.len() > 1 {
            self.entries.sort_by_key(|(k, _)| *k);
            self.cursor = Some(0);
            self.packed_used = None;
        }
        self.internal_array()
    }

    /// `fromArray( array $array, $save_indexes = true )`.
    pub fn from_array(array: &Value, save_indexes: &Value) -> Result<Self, SodiumError> {
        let Value::Array(arr) = array else {
            return Err(SodiumError::type_error(
                "SplFixedArray::fromArray(): Argument #1 ($array) must be of type array",
            ));
        };
        let len = arr.iter().count() as i64;
        let mut out = Self::new(Value::Int(len));
        if save_indexes.to_bool() {
            for (k, v) in arr.iter() {
                let idx = match k {
                    Key::Int(i) => *i,
                    Key::String(b) => Value::String(b.clone()).to_int(),
                };
                out.offset_set(&Value::Int(idx), v.clone());
            }
        } else {
            for (i, (_, v)) in arr.iter().enumerate() {
                out.offset_set(&Value::Int(i as i64), v.clone());
            }
        }
        Ok(out)
    }

    /// `getSize()`.
    pub fn get_size(&self) -> Value {
        self.size.clone()
    }

    /// `setSize( $size )`.
    pub fn set_size(&mut self, size: Value) -> bool {
        self.size = size;
        true
    }

    /// `offsetExists( $index )`.
    pub fn offset_exists(&self, index: &Value) -> bool {
        self.key_index(index.to_int()).is_some()
    }

    /// `offsetGet( $index )`.
    pub fn offset_get(&self, index: &Value) -> Value {
        let k = index.to_int();
        match self.key_index(k) {
            Some(i) => self.entries[i].1.clone(),
            None => Value::Null,
        }
    }

    /// `offsetSet( $index, $newval )`.
    pub fn offset_set(&mut self, index: &Value, newval: Value) {
        let k = index.to_int();
        if let Some(i) = self.key_index(k) {
            self.entries[i].1 = newval;
            return;
        }
        let was_empty = self.entries.is_empty();
        self.entries.push((k, newval));
        let new_idx = self.entries.len() - 1;
        let resurrect_cursor = match self.packed_used {
            Some(used) if (0..8).contains(&k) => {
                if k >= used {
                    self.packed_used = Some(k + 1);
                    true
                } else {
                    false
                }
            }
            Some(used) => {
                // Convert packed -> hash: nInternalPointer (== used) lands on new_idx iff used == new_idx.
                self.packed_used = None;
                used == new_idx as i64
            }
            None => true,
        };
        if was_empty || (self.cursor.is_none() && resurrect_cursor) {
            self.cursor = Some(new_idx);
        }
    }

    /// `offsetUnset( $index )`.
    pub fn offset_unset(&mut self, index: &Value) {
        let k = index.to_int();
        if let Some(i) = self.key_index(k) {
            self.entries.remove(i);
            if let Some(c) = self.cursor {
                if i < c {
                    self.cursor = Some(c - 1);
                } else if i == c && c >= self.entries.len() {
                    self.cursor = None;
                }
            }
        }
    }

    /// `rewind()`.
    pub fn rewind(&mut self) {
        self.cursor = if self.entries.is_empty() {
            None
        } else {
            Some(0)
        };
    }

    /// `current()`.
    pub fn current(&self) -> Value {
        match self.cursor.and_then(|c| self.entries.get(c)) {
            Some((_, v)) => v.clone(),
            None => Value::Bool(false),
        }
    }

    /// `key()`.
    pub fn key(&self) -> Value {
        match self.cursor.and_then(|c| self.entries.get(c)) {
            Some((k, _)) => Value::Int(*k),
            None => Value::Null,
        }
    }

    /// `next()`.
    pub fn next_entry(&mut self) {
        if let Some(c) = self.cursor {
            if c + 1 < self.entries.len() {
                self.cursor = Some(c + 1);
            } else {
                self.cursor = None;
            }
        }
    }

    /// `valid()` — mirrors PHP `next($this->internalArray) !== false; prev($this->internalArray);`.
    pub fn valid(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        // PHP next()
        let next_val = match self.cursor {
            Some(c) if c + 1 < self.entries.len() => {
                self.cursor = Some(c + 1);
                self.entries[c + 1].1.clone()
            }
            _ => {
                self.cursor = None;
                Value::Bool(false)
            }
        };
        let result = !matches!(next_val, Value::Bool(false));
        // PHP prev() — only moves back if cursor is currently valid (> 0)
        if let Some(c) = self.cursor {
            if c > 0 {
                self.cursor = Some(c - 1);
            } else {
                self.cursor = None;
            }
        }
        result
    }

    /// `__sleep()`.
    pub fn sleep(&self) -> PhpArray {
        self.internal_array()
    }

    /// `__wakeup()`.
    pub fn wakeup(&mut self) {}

    /// `__serialize()`.
    pub fn serialize(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (i, (_, v)) in self.entries.iter().enumerate() {
            out.insert(Key::Int(i as i64), v.clone());
        }
        out
    }

    /// `__unserialize( array $data )`.
    pub fn unserialize(&mut self, data: &Value) -> Result<(), SodiumError> {
        let Value::Array(arr) = data else {
            return Err(SodiumError::type_error(
                "SplFixedArray::__unserialize(): Argument #1 ($data) must be of type array",
            ));
        };
        let values: Vec<Value> = arr.iter().map(|(_, v)| v.clone()).collect();
        let len = values.len();
        for (i, v) in values.into_iter().enumerate() {
            self.offset_set(&Value::Int(i as i64), v);
        }
        self.size = Value::Int(len as i64);
        Ok(())
    }

    /// Snapshot of `$this->internalArray` in insertion order.
    pub fn internal_array(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for (k, v) in &self.entries {
            out.insert(Key::Int(*k), v.clone());
        }
        out
    }
}
