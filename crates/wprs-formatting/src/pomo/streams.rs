//! Port of `wp-includes/pomo/streams.php` (`POMO_Reader`, `POMO_FileReader`,
//! `POMO_StringReader`, `POMO_CachedFileReader`, `POMO_CachedIntFileReader`).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// Base stream helper (`POMO_Reader`).
#[derive(Debug, Clone)]
pub struct PomoReader {
    pub endian: String,
    pub pos: usize,
    pub is_overloaded: bool,
}

impl Default for PomoReader {
    fn default() -> Self {
        Self::new()
    }
}

impl PomoReader {
    /// `POMO_Reader::__construct()`.
    pub fn new() -> Self {
        Self {
            endian: "little".to_string(),
            pos: 0,
            is_overloaded: false,
        }
    }

    /// PHP4 constructor `POMO_Reader::POMO_Reader()`.
    pub fn pomo_reader_php4() -> Self {
        Self::new()
    }

    /// `POMO_Reader::setEndian( $endian )`.
    pub fn set_endian(&mut self, endian: &str) {
        self.endian = endian.to_string();
    }

    /// `POMO_Reader::substr( $input_string, $start, $length )`.
    pub fn substr(&self, input: &[u8], start: isize, length: Option<isize>) -> Vec<u8> {
        let len = input.len() as isize;
        let s = if start < 0 {
            (len + start).max(0) as usize
        } else {
            (start as usize).min(input.len())
        };
        let e = match length {
            None => input.len(),
            Some(l) if l < 0 => ((len + l).max(s as isize)) as usize,
            Some(l) => (s.saturating_add(l as usize)).min(input.len()),
        };
        input[s..e].to_vec()
    }

    /// `POMO_Reader::strlen( $input_string )`.
    pub fn strlen(&self, input: &[u8]) -> usize {
        input.len()
    }

    /// `POMO_Reader::str_split( $input_string, $chunk_size )`.
    pub fn str_split(&self, input: &[u8], chunk_size: usize) -> Vec<Vec<u8>> {
        if chunk_size == 0 {
            return Vec::new();
        }
        if input.is_empty() {
            return vec![Vec::new()];
        }
        input.chunks(chunk_size).map(|c| c.to_vec()).collect()
    }

    /// `POMO_Reader::pos()`.
    pub fn pos(&self) -> usize {
        self.pos
    }

    /// `POMO_Reader::is_resource()`.
    pub fn is_resource(&self) -> bool {
        true
    }

    /// `POMO_Reader::close()`.
    pub fn close(&mut self) -> bool {
        true
    }

    pub(crate) fn unpack_u32(&self, bytes: &[u8]) -> Option<u32> {
        let arr: [u8; 4] = bytes.try_into().ok()?;
        Some(if self.endian == "big" {
            u32::from_be_bytes(arr)
        } else {
            u32::from_le_bytes(arr)
        })
    }

    pub(crate) fn unpack_u32_array(&self, bytes: &[u8], count: usize) -> Option<Vec<u32>> {
        if bytes.len() != count.saturating_mul(4) {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        for &arr in bytes.as_chunks::<4>().0 {
            out.push(if self.endian == "big" {
                u32::from_be_bytes(arr)
            } else {
                u32::from_le_bytes(arr)
            });
        }
        Some(out)
    }
}

/// Shared trait for `MO::import_from_reader`.
pub trait PomoStream {
    fn reader(&self) -> &PomoReader;
    fn reader_mut(&mut self) -> &mut PomoReader;
    fn read(&mut self, bytes: usize) -> Option<Vec<u8>>;
    fn seekto(&mut self, pos: usize) -> bool;
    fn read_all(&mut self) -> Option<Vec<u8>>;
    fn close(&mut self) -> bool;

    /// `POMO_Reader::readint32()`.
    fn readint32(&mut self) -> Option<u32> {
        let bytes = self.read(4)?;
        if bytes.len() != 4 {
            return None;
        }
        self.reader().unpack_u32(&bytes)
    }

    /// `POMO_Reader::readint32array( $count )`.
    fn readint32array(&mut self, count: usize) -> Option<Vec<u32>> {
        let needed = count.saturating_mul(4);
        let bytes = self.read(needed)?;
        if bytes.len() != needed {
            return None;
        }
        self.reader().unpack_u32_array(&bytes, count)
    }
}

/// File-backed stream reader (`POMO_FileReader`).
#[derive(Debug)]
pub struct PomoFileReader {
    pub base: PomoReader,
    file: Option<File>,
    eof: bool,
}

impl PomoFileReader {
    /// `POMO_FileReader::__construct( $filename )`.
    pub fn new(filename: &str) -> Self {
        let file = File::open(filename).ok();
        Self {
            base: PomoReader::new(),
            file,
            eof: false,
        }
    }

    /// PHP4 constructor `POMO_FileReader::POMO_FileReader( $filename )`.
    pub fn pomo_file_reader_php4(filename: &str) -> Self {
        Self::new(filename)
    }

    /// `POMO_FileReader::is_resource()`.
    pub fn is_resource(&self) -> bool {
        self.file.is_some()
    }

    /// `POMO_FileReader::feof()`.
    pub fn feof(&self) -> bool {
        self.eof
    }

    /// `POMO_FileReader::read( $bytes )`.
    pub fn read(&mut self, bytes: usize) -> Option<Vec<u8>> {
        let f = self.file.as_mut()?;
        if bytes == 0 {
            return Some(Vec::new());
        }
        let mut buf = vec![0u8; bytes];
        let mut total = 0usize;
        while total < bytes {
            match f.read(&mut buf[total..]) {
                Ok(0) => {
                    self.eof = true;
                    break;
                }
                Ok(n) => total += n,
                Err(_) => return None,
            }
        }
        buf.truncate(total);
        Some(buf)
    }

    /// `POMO_FileReader::seekto( $pos )`.
    pub fn seekto(&mut self, pos: usize) -> bool {
        let Some(f) = self.file.as_mut() else {
            return false;
        };
        if f.seek(SeekFrom::Start(pos as u64)).is_err() {
            return false;
        }
        self.eof = false;
        self.base.pos = pos;
        true
    }

    /// `POMO_FileReader::close()`.
    pub fn close(&mut self) -> bool {
        self.file.take().is_some()
    }

    /// `POMO_FileReader::read_all()`.
    pub fn read_all(&mut self) -> Option<Vec<u8>> {
        let f = self.file.as_mut()?;
        let mut out = Vec::new();
        f.read_to_end(&mut out).ok()?;
        self.eof = true;
        Some(out)
    }
}

impl PomoStream for PomoFileReader {
    fn reader(&self) -> &PomoReader {
        &self.base
    }
    fn reader_mut(&mut self) -> &mut PomoReader {
        &mut self.base
    }
    fn read(&mut self, bytes: usize) -> Option<Vec<u8>> {
        PomoFileReader::read(self, bytes)
    }
    fn seekto(&mut self, pos: usize) -> bool {
        PomoFileReader::seekto(self, pos)
    }
    fn read_all(&mut self) -> Option<Vec<u8>> {
        PomoFileReader::read_all(self)
    }
    fn close(&mut self) -> bool {
        PomoFileReader::close(self)
    }
}

/// String-backed stream reader (`POMO_StringReader`).
#[derive(Debug, Clone)]
pub struct PomoStringReader {
    pub base: PomoReader,
    pub str_bytes: Option<Vec<u8>>,
}

impl PomoStringReader {
    /// `POMO_StringReader::__construct( $str = '' )`.
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            base: PomoReader::new(),
            str_bytes: Some(data),
        }
    }

    /// PHP4 constructor `POMO_StringReader::POMO_StringReader( $str = '' )`.
    pub fn pomo_string_reader_php4(data: Vec<u8>) -> Self {
        Self::new(data)
    }

    /// `POMO_StringReader::read( $bytes )`.
    pub fn read(&mut self, bytes: usize) -> Vec<u8> {
        let Some(ref data) = self.str_bytes else {
            return Vec::new();
        };
        let out = self
            .base
            .substr(data, self.base.pos as isize, Some(bytes as isize));
        self.base.pos = self.base.pos.saturating_add(bytes).min(data.len());
        out
    }

    /// `POMO_StringReader::seekto( $pos )`.
    pub fn seekto(&mut self, pos: usize) -> usize {
        let len = self.str_bytes.as_ref().map_or(0, Vec::len);
        self.base.pos = pos.min(len);
        self.base.pos
    }

    /// `POMO_StringReader::length()`.
    pub fn length(&self) -> usize {
        self.str_bytes.as_ref().map_or(0, Vec::len)
    }

    /// `POMO_StringReader::read_all()`.
    pub fn read_all(&self) -> Vec<u8> {
        let Some(ref data) = self.str_bytes else {
            return Vec::new();
        };
        self.base
            .substr(data, self.base.pos as isize, Some(data.len() as isize))
    }
}

impl PomoStream for PomoStringReader {
    fn reader(&self) -> &PomoReader {
        &self.base
    }
    fn reader_mut(&mut self) -> &mut PomoReader {
        &mut self.base
    }
    fn read(&mut self, bytes: usize) -> Option<Vec<u8>> {
        Some(PomoStringReader::read(self, bytes))
    }
    fn seekto(&mut self, pos: usize) -> bool {
        PomoStringReader::seekto(self, pos);
        true
    }
    fn read_all(&mut self) -> Option<Vec<u8>> {
        Some(PomoStringReader::read_all(self))
    }
    fn close(&mut self) -> bool {
        self.base.close()
    }
}

/// In-memory file reader (`POMO_CachedFileReader`).
#[derive(Debug, Clone)]
pub struct PomoCachedFileReader {
    pub inner: PomoStringReader,
}

impl PomoCachedFileReader {
    /// `POMO_CachedFileReader::__construct( $filename )`.
    pub fn new(filename: &str) -> Self {
        let mut inner = PomoStringReader::new(Vec::new());
        inner.str_bytes = std::fs::read(filename).ok();
        inner.base.pos = 0;
        Self { inner }
    }

    /// PHP4 constructor `POMO_CachedFileReader::POMO_CachedFileReader( $filename )`.
    pub fn pomo_cached_file_reader_php4(filename: &str) -> Self {
        Self::new(filename)
    }
}

impl PomoStream for PomoCachedFileReader {
    fn reader(&self) -> &PomoReader {
        self.inner.reader()
    }
    fn reader_mut(&mut self) -> &mut PomoReader {
        self.inner.reader_mut()
    }
    fn read(&mut self, bytes: usize) -> Option<Vec<u8>> {
        PomoStream::read(&mut self.inner, bytes)
    }
    fn seekto(&mut self, pos: usize) -> bool {
        PomoStream::seekto(&mut self.inner, pos)
    }
    fn read_all(&mut self) -> Option<Vec<u8>> {
        PomoStream::read_all(&mut self.inner)
    }
    fn close(&mut self) -> bool {
        self.inner.close()
    }
}

/// Alias subclass (`POMO_CachedIntFileReader`).
#[derive(Debug, Clone)]
pub struct PomoCachedIntFileReader {
    pub inner: PomoCachedFileReader,
}

impl PomoCachedIntFileReader {
    /// `POMO_CachedIntFileReader::__construct( $filename )`.
    pub fn new(filename: &str) -> Self {
        Self {
            inner: PomoCachedFileReader::new(filename),
        }
    }

    /// PHP4 constructor `POMO_CachedIntFileReader::POMO_CachedIntFileReader( $filename )`.
    pub fn pomo_cached_int_file_reader_php4(filename: &str) -> Self {
        Self::new(filename)
    }
}

impl PomoStream for PomoCachedIntFileReader {
    fn reader(&self) -> &PomoReader {
        self.inner.reader()
    }
    fn reader_mut(&mut self) -> &mut PomoReader {
        self.inner.reader_mut()
    }
    fn read(&mut self, bytes: usize) -> Option<Vec<u8>> {
        PomoStream::read(&mut self.inner, bytes)
    }
    fn seekto(&mut self, pos: usize) -> bool {
        self.inner.seekto(pos)
    }
    fn read_all(&mut self) -> Option<Vec<u8>> {
        self.inner.read_all()
    }
    fn close(&mut self) -> bool {
        self.inner.close()
    }
}
