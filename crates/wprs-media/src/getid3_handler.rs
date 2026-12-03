//! `getid3_handler` and `getid3_exception` (`wp-includes/ID3/getid3.php`).

use crate::getid3_lib::{self as glib, Thrown};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use wprs_php::{Key, PhpArray, Value};

pub type R<T> = Result<T, Thrown>;

pub const SEEK_SET: i64 = 0;
pub const SEEK_CUR: i64 = 1;
pub const SEEK_END: i64 = 2;

/// Attachment save mode (`getID3::option_save_attachments`).
#[derive(Debug, Clone)]
pub enum AttachmentMode {
    None,
    Inline,
    Directory(String),
}

/// Minimal `getID3` host state used by `getid3_handler`.
pub struct HandlerHost {
    pub fp: Option<File>,
    pub fp_eof: bool,
    pub info: PhpArray,
    pub memory_limit: i64,
    pub fread_buffer_size: usize,
    pub option_save_attachments: AttachmentMode,
}

impl HandlerHost {
    pub fn new() -> Self {
        let mut info = PhpArray::new();
        info.insert(Key::String(b"avdataoffset".to_vec()), Value::Int(0));
        info.insert(Key::String(b"avdataend".to_vec()), Value::Int(0));
        Self {
            fp: None,
            fp_eof: false,
            info,
            memory_limit: 128 * 1024 * 1024,
            fread_buffer_size: 32768,
            option_save_attachments: AttachmentMode::Inline,
        }
    }

    pub fn open_file(&mut self, path: &str) -> std::io::Result<()> {
        let f = File::open(path)?;
        let len = f.metadata().map(|m| m.len() as i64).unwrap_or(0);
        self.fp = Some(f);
        self.fp_eof = false;
        self.info
            .insert(Key::String(b"filesize".to_vec()), Value::Int(len));
        self.info
            .insert(Key::String(b"avdataoffset".to_vec()), Value::Int(0));
        self.info
            .insert(Key::String(b"avdataend".to_vec()), Value::Int(len));
        Ok(())
    }

    pub fn warning(&mut self, text: &[u8]) -> bool {
        push_info_msg(&mut self.info, b"warning", text);
        true
    }
}

impl Default for HandlerHost {
    fn default() -> Self {
        Self::new()
    }
}

fn push_info_msg(info: &mut PhpArray, field: &[u8], text: &[u8]) {
    let fk = Key::String(field.to_vec());
    let mut list = match info.get(&fk) {
        Some(Value::Array(a)) => a.clone(),
        _ => PhpArray::new(),
    };
    let next = list
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(i) => Some(*i),
            Key::String(_) => None,
        })
        .max()
        .map_or(0, |m| m + 1);
    list.insert(Key::Int(next), Value::String(text.to_vec()));
    info.insert(fk, Value::Array(list));
}

/// `abstract class getid3_handler`.
pub struct GetId3Handler {
    pub host: HandlerHost,
    pub data_string_flag: bool,
    pub data_string: Vec<u8>,
    pub data_string_position: i64,
    pub data_string_length: i64,
    dependency_to: Option<Vec<u8>>,
}

impl GetId3Handler {
    /// `getid3_handler::__construct( getID3 $getid3, $call_module = null )`
    pub fn new(host: HandlerHost, call_module: Option<&[u8]>) -> Self {
        let dependency_to = call_module.and_then(|m| {
            if m.is_empty() || m == b"0" {
                None
            } else {
                let s = String::from_utf8_lossy(m).replace("getid3_", "");
                Some(s.into_bytes())
            }
        });
        Self {
            host,
            data_string_flag: false,
            data_string: Vec::new(),
            data_string_position: 0,
            data_string_length: 0,
            dependency_to,
        }
    }

    /// Concrete default `Analyze()` (records `analyzed_len` and `avdataend`).
    pub fn analyze(&mut self) -> R<bool> {
        let avend = self
            .host
            .info
            .get(&Key::String(b"avdataend".to_vec()))
            .cloned()
            .unwrap_or(Value::Int(0));
        self.host
            .info
            .insert(Key::String(b"analyzed_end".to_vec()), avend);
        Ok(true)
    }

    /// `getid3_handler::AnalyzeString( $string )`
    pub fn analyze_string(&mut self, string: &[u8]) -> R<()> {
        self.set_string_mode(string);
        let k_off = Key::String(b"avdataoffset".to_vec());
        let k_end = Key::String(b"avdataend".to_vec());
        let k_sz = Key::String(b"filesize".to_vec());
        let saved_off = self.host.info.get(&k_off).cloned().unwrap_or(Value::Int(0));
        let saved_end = self.host.info.get(&k_end).cloned().unwrap_or(Value::Int(0));
        let saved_sz = self.host.info.get(&k_sz).cloned().unwrap_or(Value::Null);

        self.host.info.insert(k_off.clone(), Value::Int(0));
        self.host
            .info
            .insert(k_end.clone(), Value::Int(self.data_string_length));
        self.host
            .info
            .insert(k_sz.clone(), Value::Int(self.data_string_length));

        let _ = self.analyze()?;

        self.host.info.insert(k_off, saved_off);
        self.host.info.insert(k_end, saved_end);
        self.host.info.insert(k_sz, saved_sz);
        self.data_string_flag = false;
        Ok(())
    }

    /// `getid3_handler::setStringMode( $string )`
    pub fn set_string_mode(&mut self, string: &[u8]) {
        self.data_string_flag = true;
        self.data_string = string.to_vec();
        self.data_string_length = string.len() as i64;
    }

    /// `getid3_handler::ftell()`
    pub fn ftell(&mut self) -> R<i64> {
        if self.data_string_flag {
            return Ok(self.data_string_position);
        }
        match self.host.fp.as_mut() {
            Some(f) => Ok(f.stream_position().unwrap_or(0) as i64),
            None => Err(Thrown::new(
                "TypeError",
                "ftell(): Argument #1 ($stream) must be of type resource, null given",
            )),
        }
    }

    /// `getid3_handler::fread( $bytes )`
    pub fn fread(&mut self, bytes: i64) -> R<Vec<u8>> {
        if self.data_string_flag {
            let start = self.data_string_position;
            self.data_string_position += bytes;
            let len = self.data_string.len() as i64;
            let s = if start < 0 {
                (len + start).max(0) as usize
            } else {
                start.min(len) as usize
            };
            let e = if bytes < 0 {
                (len + bytes).max(s as i64) as usize
            } else {
                (s as i64 + bytes).min(len) as usize
            };
            return Ok(self.data_string[s..e].to_vec());
        }
        if bytes == 0 {
            return Ok(Vec::new());
        }
        if bytes < 0 {
            let pos = self.ftell()?;
            return Err(Thrown::new(
                "getid3_exception",
                format!("cannot fread({bytes} from {pos})"),
            ));
        }
        let cur = self.ftell()?;
        let end_pos = cur.saturating_add(bytes);
        if !glib::int_value_supported(&Value::Int(end_pos)) {
            return Err(Thrown::new(
                "getid3_exception",
                format!("cannot fread({bytes} from {cur}) because beyond PHP filesystem limit"),
            ));
        }
        let mut left = bytes as usize;
        let mut contents = Vec::new();
        while left > 0 {
            if self.host.memory_limit > 0 && (left as f64 / self.host.memory_limit as f64) > 0.99 {
                let pos = self.ftell()?;
                return Err(Thrown::new(
                    "getid3_exception",
                    format!(
                        "cannot fread({left} from {pos}) that is more than available PHP memory ({})",
                        self.host.memory_limit
                    ),
                ));
            }
            let Some(fp) = self.host.fp.as_mut() else {
                break;
            };
            let mut part = vec![0u8; left.min(65536)];
            let n = fp.read(&mut part).unwrap_or(0);
            if n == 0 {
                self.host.fp_eof = true;
                break;
            }
            contents.extend_from_slice(&part[..n]);
            left -= n;
        }
        Ok(contents)
    }

    /// `getid3_handler::fseek( $bytes, $whence = SEEK_SET )`
    pub fn fseek(&mut self, bytes: i64, whence: i64) -> R<i64> {
        if self.data_string_flag {
            match whence {
                SEEK_SET => self.data_string_position = bytes,
                SEEK_CUR => self.data_string_position += bytes,
                SEEK_END => self.data_string_position = self.data_string_length + bytes,
                _ => {}
            }
            return Ok(0);
        }
        let pos = match whence {
            SEEK_CUR => self.ftell()? + bytes,
            SEEK_END => {
                self.host
                    .info
                    .get(&Key::String(b"filesize".to_vec()))
                    .map_or(0, Value::to_int)
                    + bytes
            }
            _ => bytes,
        };
        if !glib::int_value_supported(&Value::Int(pos)) {
            return Err(Thrown::new(
                "getid3_exception",
                format!("cannot fseek({pos}) because beyond PHP filesystem limit"),
            ));
        }
        let Some(fp) = self.host.fp.as_mut() else {
            return Err(Thrown::new(
                "getid3_exception",
                format!("cannot fseek({pos}). resource/stream does not appear to support seeking"),
            ));
        };
        let target = match whence {
            SEEK_CUR => SeekFrom::Current(bytes),
            SEEK_END => SeekFrom::End(bytes),
            _ => {
                if bytes < 0 {
                    return Err(Thrown::new(
                        "getid3_exception",
                        format!(
                            "cannot fseek({pos}). resource/stream does not appear to support seeking"
                        ),
                    ));
                }
                SeekFrom::Start(bytes as u64)
            }
        };
        if fp.seek(target).is_err() {
            return Err(Thrown::new(
                "getid3_exception",
                format!("cannot fseek({pos}). resource/stream does not appear to support seeking"),
            ));
        }
        self.host.fp_eof = false;
        Ok(0)
    }

    /// `getid3_handler::fgets()`
    pub fn fgets(&mut self) -> R<Vec<u8>> {
        let mut buffer = Vec::new();
        let mut prev: Option<u8> = None;
        if self.data_string_flag {
            loop {
                let pos = self.data_string_position;
                self.data_string_position += 1;
                let cur = if pos >= 0 && (pos as usize) < self.data_string.len() {
                    Some(self.data_string[pos as usize])
                } else {
                    None
                };
                if prev == Some(b'\r') && cur != Some(b'\n') {
                    self.data_string_position -= 1;
                    break;
                }
                if let Some(b) = cur {
                    buffer.push(b);
                }
                if cur == Some(b'\n') || self.data_string_position >= self.data_string_length {
                    break;
                }
                prev = cur;
            }
        } else {
            loop {
                let mut byte = [0u8; 1];
                let n = match self.host.fp.as_mut() {
                    Some(fp) => fp.read(&mut byte).unwrap_or(0),
                    None => 0,
                };
                if n == 0 {
                    self.host.fp_eof = true;
                }
                let cur = if n == 1 { Some(byte[0]) } else { None };
                if prev == Some(b'\r') && cur != Some(b'\n') {
                    if n == 1
                        && let Some(fp) = self.host.fp.as_mut()
                    {
                        let _ = fp.seek(SeekFrom::Current(-1));
                    }
                    break;
                }
                if let Some(b) = cur {
                    buffer.push(b);
                }
                if cur == Some(b'\n') || self.host.fp_eof {
                    break;
                }
                prev = cur;
            }
        }
        Ok(buffer)
    }

    /// `getid3_handler::feof()`
    pub fn feof(&self) -> R<bool> {
        if self.data_string_flag {
            return Ok(self.data_string_position >= self.data_string_length);
        }
        if self.host.fp.is_none() {
            return Err(Thrown::new(
                "TypeError",
                "feof(): Argument #1 ($stream) must be of type resource, null given",
            ));
        }
        Ok(self.host.fp_eof)
    }

    /// `getid3_handler::isDependencyFor( $module )`
    pub fn is_dependency_for(&self, module: &[u8]) -> bool {
        match &self.dependency_to {
            Some(dep) => dep.as_slice() == module,
            None => module.is_empty(),
        }
    }

    /// Run a child handler sharing `self.host` (`$this->getid3`) with a fresh
    /// string-mode/dependency state (mirrors `new getid3_other($this->getid3)`).
    pub fn with_child<T>(
        &mut self,
        call_module: Option<&[u8]>,
        string_mode: Option<&[u8]>,
        f: impl FnOnce(&mut GetId3Handler) -> R<T>,
    ) -> R<T> {
        let saved_flag = self.data_string_flag;
        let saved_data = std::mem::take(&mut self.data_string);
        let saved_pos = self.data_string_position;
        let saved_len = self.data_string_length;
        let saved_dep = self.dependency_to.take();

        self.dependency_to = call_module.and_then(|m| {
            if m.is_empty() || m == b"0" {
                None
            } else {
                let s = String::from_utf8_lossy(m).replace("getid3_", "");
                Some(s.into_bytes())
            }
        });
        if let Some(bytes) = string_mode {
            self.data_string_flag = true;
            self.data_string = bytes.to_vec();
            self.data_string_position = 0;
            self.data_string_length = bytes.len() as i64;
        } else {
            self.data_string_flag = false;
            self.data_string_position = 0;
            self.data_string_length = 0;
        }

        let res = f(self);

        self.data_string_flag = saved_flag;
        self.data_string = saved_data;
        self.data_string_position = saved_pos;
        self.data_string_length = saved_len;
        self.dependency_to = saved_dep;
        res
    }

    /// `getid3_handler::error( $text )`
    pub fn error(&mut self, text: &[u8]) -> bool {
        push_info_msg(&mut self.host.info, b"error", text);
        false
    }

    /// `getid3_handler::warning( $text )`
    pub fn warning(&mut self, text: &[u8]) -> bool {
        self.host.warning(text)
    }

    /// `getid3_handler::notice( $text )`
    pub fn notice(&self, _text: &[u8]) {}

    /// `getid3_handler::saveAttachment( $name, $offset, $length, $image_mime = null )`
    pub fn save_attachment(
        &mut self,
        name: &[u8],
        offset: i64,
        length: i64,
        image_mime: Option<&[u8]>,
    ) -> R<Value> {
        let mode = self.host.option_save_attachments.clone();
        let name_s = String::from_utf8_lossy(name);
        let result: Result<Value, String> = match mode {
            AttachmentMode::None => Ok(Value::Null),
            AttachmentMode::Inline => (|| {
                self.fseek(offset, SEEK_SET).map_err(|e| e.message)?;
                let data = self.fread(length).map_err(|e| e.message)?;
                if data.len() as i64 != length {
                    return Err("failed to read attachment data".into());
                }
                Ok(Value::String(data))
            })(),
            AttachmentMode::Directory(dir_raw) => (|| {
                let dir = dir_raw.replace('\\', "/").trim_end_matches('/').to_string();
                let dir_path = Path::new(&dir);
                if !dir_path.is_dir() {
                    return Err(format!(
                        "supplied path ({dir}) does not exist, or is not writable"
                    ));
                }
                let ext_suffix = match image_mime {
                    Some(m) if !m.is_empty() && m != b"0" => {
                        let ext =
                            glib::image_ext_from_mime(&Value::String(m.to_vec())).to_string_bytes();
                        format!(".{}", String::from_utf8_lossy(&ext))
                    }
                    _ => String::new(),
                };
                let dest = format!("{dir}/{name_s}{ext_suffix}");
                let mut fp_dest =
                    File::create(&dest).map_err(|_| format!("failed to create file {dest}"))?;
                self.fseek(offset, SEEK_SET).map_err(|e| e.message)?;
                let bufsize = if self.data_string_flag {
                    length.max(0) as usize
                } else {
                    self.host.fread_buffer_size
                };
                let mut left = length.max(0) as usize;
                while left > 0 {
                    let want = bufsize.min(left) as i64;
                    let chunk = self.fread(want).map_err(|e| e.message)?;
                    if chunk.is_empty() {
                        let _ = std::fs::remove_file(&dest);
                        return Err(
                            "failed to write to destination file, may be not enough disk space"
                                .into(),
                        );
                    }
                    if fp_dest.write_all(&chunk).is_err() {
                        let _ = std::fs::remove_file(&dest);
                        return Err(
                            "failed to write to destination file, may be not enough disk space"
                                .into(),
                        );
                    }
                    left -= chunk.len();
                }
                Ok(Value::String(dest.into_bytes()))
            })(),
        };

        let attachment = match result {
            Ok(v) => v,
            Err(msg) => {
                let warn = format!("Failed to extract attachment {name_s}: {msg}");
                self.warning(warn.as_bytes());
                Value::Null
            }
        };
        let _ = self.fseek(offset + length, SEEK_SET);
        Ok(attachment)
    }
}
