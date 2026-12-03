//! The helper classes of getID3's FLV module (module.audio-video.flv.php):
//! `AMFStream`, `AMFReader` and `AVCSequenceParameterSetReader`.
use crate::getid3_lib::{self as lib, Thrown};
use wprs_php::{Key, PhpArray, Value};

type R<T> = Result<T, Thrown>;

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// `ord( substr( $bytes, $pos, 1 ) )`.
fn ord_at(bytes: &[u8], pos: i64) -> i64 {
    let index = if pos < 0 {
        (bytes.len() as i64 + pos).max(0)
    } else {
        pos
    };
    bytes.get(index as usize).copied().map_or(0, i64::from)
}

/// `AMFStream`.
#[derive(Debug, Clone)]
pub struct AmfStream {
    pub bytes: Vec<u8>,
    pub pos: i64,
}

impl AmfStream {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes, pos: 0 }
    }

    pub fn read_byte(&mut self) -> i64 {
        let v = ord_at(&self.bytes, self.pos);
        self.pos += 1;
        v
    }

    pub fn read_int(&mut self) -> i64 {
        let hi = self.read_byte() << 8;
        hi + self.read_byte()
    }

    pub fn read_long(&mut self) -> i64 {
        let a = self.read_byte() << 24;
        let b = self.read_byte() << 16;
        let c = self.read_byte() << 8;
        a + b + c + self.read_byte()
    }

    pub fn read(&mut self, length: i64) -> Vec<u8> {
        let start = self.pos.clamp(0, self.bytes.len() as i64) as usize;
        let val = if length < 0 {
            let end = (self.bytes.len() as i64 + length).max(start as i64) as usize;
            self.bytes[start..end].to_vec()
        } else {
            self.bytes[start..(start + length as usize).min(self.bytes.len())].to_vec()
        };
        self.pos += length;
        val
    }

    pub fn read_double(&mut self) -> R<Value> {
        let raw = self.read(8);
        lib::big_endian2float(&Value::String(raw))
    }

    pub fn read_utf(&mut self) -> Vec<u8> {
        let length = self.read_int();
        self.read(length)
    }

    pub fn read_long_utf(&mut self) -> Vec<u8> {
        let length = self.read_long();
        self.read(length)
    }

    fn peek<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let pos = self.pos;
        let v = f(self);
        self.pos = pos;
        v
    }

    pub fn peek_byte(&mut self) -> i64 {
        self.peek(Self::read_byte)
    }
    pub fn peek_int(&mut self) -> i64 {
        self.peek(Self::read_int)
    }
    pub fn peek_long(&mut self) -> i64 {
        self.peek(Self::read_long)
    }
    pub fn peek_double(&mut self) -> R<Value> {
        self.peek(Self::read_double)
    }
    pub fn peek_utf(&mut self) -> Vec<u8> {
        self.peek(Self::read_utf)
    }
    pub fn peek_long_utf(&mut self) -> Vec<u8> {
        self.peek(Self::read_long_utf)
    }

    pub fn properties(&self) -> PhpArray {
        let mut out = PhpArray::new();
        out.insert(key("bytes"), Value::String(self.bytes.clone()));
        out.insert(key("pos"), Value::Int(self.pos));
        out
    }
}

/// `AMFReader`.
#[derive(Debug, Clone)]
pub struct AmfReader {
    pub stream: AmfStream,
}

impl AmfReader {
    pub fn new(stream: AmfStream) -> Self {
        Self { stream }
    }

    pub fn read_data(&mut self) -> R<Value> {
        let kind = self.stream.read_byte();
        Ok(match kind {
            0 => self.read_double()?,
            1 => self.read_boolean(),
            2 => self.read_string(),
            3 => self.read_object()?,
            6 => Value::Null,
            8 => self.read_mixed_array()?,
            10 => self.read_array()?,
            11 => self.read_date()?,
            13 => self.read_long_string(),
            15 => self.read_xml(),
            16 => self.read_typed_object()?,
            _ => Value::String(b"(unknown or unsupported data type)".to_vec()),
        })
    }

    pub fn read_double(&mut self) -> R<Value> {
        self.stream.read_double()
    }

    pub fn read_boolean(&mut self) -> Value {
        Value::Bool(self.stream.read_byte() == 1)
    }

    pub fn read_string(&mut self) -> Value {
        Value::String(self.stream.read_utf())
    }

    fn truthy(bytes: &[u8]) -> bool {
        !bytes.is_empty() && bytes != b"0"
    }

    fn trailing_marker(&mut self, last_key: &[u8]) {
        let empty = Value::String(last_key.to_vec()).loose_eq(&Value::String(Vec::new()));
        if empty && self.stream.peek_byte() == 0x09 {
            self.stream.read_byte();
        }
    }

    pub fn read_object(&mut self) -> R<Value> {
        let mut data = PhpArray::new();
        let last;
        loop {
            let k = self.stream.read_utf();
            if !Self::truthy(&k) {
                last = k;
                break;
            }
            let v = self.read_data()?;
            data.insert(Key::from_bytes(k), v);
        }
        self.trailing_marker(&last);
        Ok(Value::Array(data))
    }

    pub fn read_mixed_array(&mut self) -> R<Value> {
        let _highest = self.stream.read_long();
        let mut data = PhpArray::new();
        let last;
        loop {
            let k = self.stream.read_utf();
            if !Self::truthy(&k) {
                last = k;
                break;
            }
            let key_value = Value::String(k.clone());
            let k = if key_value.numeric_value().is_some() {
                Key::Int(key_value.to_int())
            } else {
                Key::from_bytes(k)
            };
            let v = self.read_data()?;
            data.insert(k, v);
        }
        self.trailing_marker(&last);
        Ok(Value::Array(data))
    }

    pub fn read_array(&mut self) -> R<Value> {
        let length = self.stream.read_long();
        let mut data = PhpArray::new();
        let mut i = 0;
        while i < length {
            let v = self.read_data()?;
            let next = data
                .iter()
                .filter_map(|(k, _)| match k {
                    Key::Int(n) => Some(*n),
                    Key::String(_) => None,
                })
                .max()
                .map_or(0, |m| m + 1);
            data.insert(Key::Int(next), v);
            i += 1;
        }
        Ok(Value::Array(data))
    }

    pub fn read_date(&mut self) -> R<Value> {
        let timestamp = self.stream.read_double()?;
        let _timezone = self.stream.read_int();
        Ok(timestamp)
    }

    pub fn read_long_string(&mut self) -> Value {
        Value::String(self.stream.read_long_utf())
    }

    pub fn read_xml(&mut self) -> Value {
        Value::String(self.stream.read_long_utf())
    }

    pub fn read_typed_object(&mut self) -> R<Value> {
        let _class_name = self.stream.read_utf();
        self.read_object()
    }
}

/// `AVCSequenceParameterSetReader`.
#[derive(Debug, Clone)]
pub struct AvcReader {
    pub sps: Vec<u8>,
    pub current_bytes: i64,
    pub current_bits: i64,
    pub width: Value,
    pub height: Value,
}

impl AvcReader {
    pub fn new(sps: Vec<u8>) -> Self {
        Self {
            sps,
            current_bytes: 0,
            current_bits: 0,
            width: Value::Null,
            height: Value::Null,
        }
    }

    pub fn skip_bits(&mut self, bits: i64) {
        let new_bits = self.current_bits + bits;
        self.current_bytes += (new_bits as f64 / 8.0).floor() as i64;
        self.current_bits = new_bits % 8;
    }

    pub fn get_bit(&mut self) -> i64 {
        let byte = ord_at(&self.sps, self.current_bytes);
        let shift = 7 - self.current_bits;
        let result = (if (0..64).contains(&shift) {
            byte >> shift
        } else {
            0
        }) & 1;
        self.skip_bits(1);
        result
    }

    pub fn get_bits(&mut self, bits: i64) -> i64 {
        let mut result = 0i64;
        for _ in 0..bits {
            result = (result << 1) + self.get_bit();
        }
        result
    }

    pub fn exp_golomb_ue(&mut self) -> i64 {
        let mut significant = 0i64;
        let mut bit = self.get_bit();
        while bit == 0 {
            significant += 1;
            bit = self.get_bit();
            if significant > 31 {
                return 0;
            }
        }
        (1i64 << significant) + self.get_bits(significant) - 1
    }

    pub fn exp_golomb_se(&mut self) -> i64 {
        let result = self.exp_golomb_ue();
        if result & 1 == 0 {
            -(result >> 1)
        } else {
            (result + 1) >> 1
        }
    }

    pub fn read_data(&mut self) {
        self.skip_bits(8);
        self.skip_bits(8);
        let profile = self.get_bits(8);
        if profile > 0 {
            self.skip_bits(8);
            let _level = self.get_bits(8);
            self.exp_golomb_ue();
            self.exp_golomb_ue();
            let pic_order_type = self.exp_golomb_ue();
            if pic_order_type == 0 {
                self.exp_golomb_ue();
            } else if pic_order_type == 1 {
                self.skip_bits(1);
                self.exp_golomb_se();
                self.exp_golomb_se();
                let cycle = self.exp_golomb_ue();
                let mut i = 0;
                while i < cycle {
                    self.exp_golomb_se();
                    i += 1;
                }
            }
            self.exp_golomb_ue();
            self.skip_bits(1);
            let width_mbs = self.exp_golomb_ue();
            let height_units = self.exp_golomb_ue();
            let frame_mbs_only = self.get_bits(1);
            if frame_mbs_only == 0 {
                self.skip_bits(1);
            }
            self.skip_bits(1);
            let cropping = self.get_bits(1);
            let (mut left, mut right, mut top, mut bottom) = (0, 0, 0, 0);
            if cropping != 0 {
                left = self.exp_golomb_ue();
                right = self.exp_golomb_ue();
                top = self.exp_golomb_ue();
                bottom = self.exp_golomb_ue();
            }
            self.skip_bits(1);
            self.width = Value::Int((width_mbs + 1) * 16 - left * 2 - right * 2);
            self.height =
                Value::Int((2 - frame_mbs_only) * (height_units + 1) * 16 - top * 2 - bottom * 2);
        }
    }

    pub fn properties(&self) -> PhpArray {
        let mut out = PhpArray::new();
        out.insert(key("sps"), Value::String(self.sps.clone()));
        out.insert(key("start"), Value::Int(0));
        out.insert(key("currentBytes"), Value::Int(self.current_bytes));
        out.insert(key("currentBits"), Value::Int(self.current_bits));
        out.insert(key("width"), self.width.clone());
        out.insert(key("height"), self.height.clone());
        out
    }
}
