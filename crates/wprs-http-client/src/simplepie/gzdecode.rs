//! `SimplePie\Gzdecode`: a gzip member read field by field.
use super::exception::Exception;
use super::strings::{strcspn, substr};
use crate::requests::Thrown;
use crate::requests::session::gz_inflate;
use wprs_php::{Key, PhpArray, Value};

#[derive(Clone, Debug)]
pub struct Gzdecode {
    pub compressed_data: Vec<u8>,
    pub compressed_size: i64,
    pub min_compressed_size: i64,
    pub position: usize,
    pub flags: Option<i64>,
    pub data: Option<Vec<u8>>,
    /// An int, `false` when the four bytes are not there, or unset.
    pub mtime: Option<Value>,
    pub xfl: Option<i64>,
    pub os: Option<i64>,
    pub si1: Option<Vec<u8>>,
    pub si2: Option<Vec<u8>>,
    pub extra_field: Option<Vec<u8>>,
    pub filename: Option<Vec<u8>>,
    pub comment: Option<Vec<u8>>,
}

fn opt_int(value: Option<i64>) -> Value {
    value.map_or(Value::Null, Value::Int)
}

fn opt_bytes(value: &Option<Vec<u8>>) -> Value {
    value.clone().map_or(Value::Null, Value::String)
}

impl Gzdecode {
    /// `new Gzdecode( $data )`.
    pub fn new(data: &[u8]) -> Self {
        Gzdecode {
            compressed_data: data.to_vec(),
            compressed_size: data.len() as i64,
            min_compressed_size: 18,
            position: 0,
            flags: None,
            data: None,
            mtime: None,
            xfl: None,
            os: None,
            si1: None,
            si2: None,
            extra_field: None,
            filename: None,
            comment: None,
        }
    }

    /// `get_object_vars( $gzdecode )`.
    pub fn properties(&self) -> Value {
        let mut out = PhpArray::new();
        let mut put = |name: &str, value: Value| {
            out.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
        };
        put(
            "compressed_data",
            Value::String(self.compressed_data.clone()),
        );
        put("compressed_size", Value::Int(self.compressed_size));
        put("min_compressed_size", Value::Int(self.min_compressed_size));
        put("position", Value::Int(self.position as i64));
        put("flags", opt_int(self.flags));
        put("data", opt_bytes(&self.data));
        put("MTIME", self.mtime.clone().unwrap_or(Value::Null));
        put("XFL", opt_int(self.xfl));
        put("OS", opt_int(self.os));
        put("SI1", opt_bytes(&self.si1));
        put("SI2", opt_bytes(&self.si2));
        put("extra_field", opt_bytes(&self.extra_field));
        put("filename", opt_bytes(&self.filename));
        put("comment", opt_bytes(&self.comment));
        Value::Array(out)
    }

    /// `__set( $name, $value )`.
    pub fn set_undefined(name: &[u8]) -> Thrown {
        Exception::new(format!(
            "Cannot write property {}",
            String::from_utf8_lossy(name)
        ))
        .into()
    }

    fn byte(&self, at: usize) -> u8 {
        self.compressed_data.get(at).copied().unwrap_or(0)
    }

    /// `current( (array) unpack( 'v', ... ) )`: `None` is `false`.
    fn unpack_v(&self, at: usize) -> Option<i64> {
        let part = substr(&self.compressed_data, at, Some(2));
        if part.len() < 2 {
            return None;
        }
        Some(i64::from(u16::from_le_bytes([part[0], part[1]])))
    }

    /// `current( (array) unpack( 'V', ... ) )`, with `false` read as 0 by sprintf( '%u' ).
    fn unpack_big_v(&self, at: usize) -> i64 {
        let part = substr(&self.compressed_data, at, Some(4));
        if part.len() < 4 {
            return 0;
        }
        i64::from(u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
    }

    /// `parse()`.
    pub fn parse(&mut self) -> Result<bool, Thrown> {
        if self.compressed_size < self.min_compressed_size {
            return Ok(false);
        }
        let mut len: Option<i64> = Some(0);
        if substr(&self.compressed_data, 0, Some(3)) != b"\x1F\x8B\x08" {
            return Ok(false);
        }
        let flags = i64::from(self.byte(3));
        self.flags = Some(flags);
        if flags > 0x1F {
            return Ok(false);
        }
        self.position += 4;
        let mtime = substr(&self.compressed_data, self.position, Some(4));
        // unpack( 'l' ) in machine (little-endian) order; false when fewer than four bytes.
        self.mtime = Some(if mtime.len() < 4 {
            Value::Bool(false)
        } else {
            Value::Int(i64::from(i32::from_le_bytes([
                mtime[0], mtime[1], mtime[2], mtime[3],
            ])))
        });
        self.position += 4;
        self.xfl = Some(i64::from(self.byte(self.position)));
        self.position += 1;
        self.os = Some(i64::from(self.byte(self.position)));
        self.position += 1;
        if flags & 4 != 0 {
            self.si1 = Some(substr(&self.compressed_data, self.position, Some(1)));
            self.position += 1;
            self.si2 = Some(substr(&self.compressed_data, self.position, Some(1)));
            self.position += 1;
            if self.si2.as_deref() == Some(b"\x00") {
                return Ok(false);
            }
            len = self.unpack_v(self.position);
            self.position += 2;
            self.min_compressed_size += len.unwrap_or(0) + 4;
            if self.compressed_size >= self.min_compressed_size {
                let Some(count) = len else {
                    // substr() takes an int; strict_types rejects the false from unpack().
                    return Err(Thrown {
                        class: "TypeError",
                        message: "substr(): Argument #3 ($length) must be of type ?int, bool given"
                            .into(),
                    });
                };
                self.extra_field = Some(substr(
                    &self.compressed_data,
                    self.position,
                    Some(count as usize),
                ));
                self.position += count as usize;
            } else {
                return Ok(false);
            }
        }
        for (flag, is_name) in [(8, true), (16, false)] {
            if flags & flag != 0 {
                let run = strcspn(&self.compressed_data, b"\x00", self.position) as i64;
                len = Some(run);
                self.min_compressed_size += run + 1;
                if self.compressed_size >= self.min_compressed_size {
                    let text = substr(&self.compressed_data, self.position, Some(run as usize));
                    if is_name {
                        self.filename = Some(text);
                    } else {
                        self.comment = Some(text);
                    }
                    self.position += run as usize + 1;
                } else {
                    return Ok(false);
                }
            }
        }
        if flags & 2 != 0 {
            self.min_compressed_size += len.unwrap_or(0) + 2;
            if self.compressed_size >= self.min_compressed_size {
                let crc = self.unpack_v(self.position);
                let head = substr(&self.compressed_data, 0, Some(self.position));
                if Some(i64::from(crc32(&head) & 0xFFFF)) == crc {
                    self.position += 2;
                } else {
                    return Ok(false);
                }
            } else {
                return Ok(false);
            }
        }
        // gzinflate( substr( $data, $position, -8 ) )
        let end = (self.compressed_data.len() as i64 - 8).max(0) as usize;
        let body: &[u8] = if self.position >= end {
            &[]
        } else {
            &self.compressed_data[self.position..end]
        };
        let Some(inflated) = gz_inflate(body) else {
            return Ok(false);
        };
        self.data = Some(inflated);
        self.position = (self.compressed_size - 8).max(0) as usize;
        self.position += 4;
        let isize = self.unpack_big_v(self.position);
        self.position += 4;
        let length = self.data.as_ref().map_or(0, Vec::len) as i64 & 0xFFFF_FFFF;
        Ok(length == isize)
    }
}

/// `crc32()`.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
