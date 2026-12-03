//! Port of `wp-includes/class-wp-http-encoding.php` (`WP_Http_Encoding`).

use flate2::Compression;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use flate2::write::DeflateEncoder;
use std::io::{Read, Write};

use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

/// WordPress `WP_Http_Encoding` class.
pub struct WpHttpEncoding;

impl WpHttpEncoding {
    /// `WP_Http_Encoding::compress( $raw, $level = 9, $supports = null )`.
    pub fn compress(raw: &[u8], level: u32) -> Result<Vec<u8>, std::io::Error> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(level.min(9)));
        encoder.write_all(raw)?;
        encoder.finish()
    }

    /// `WP_Http_Encoding::decompress( $compressed, $length = null )`.
    pub fn decompress(compressed: &[u8]) -> Vec<u8> {
        if compressed.is_empty() {
            return Vec::new();
        }
        if let Some(out) = inflate_raw(compressed) {
            return out;
        }
        if let Some(out) = Self::compatible_gzinflate(compressed) {
            return out;
        }
        if let Some(out) = inflate_zlib(compressed) {
            return out;
        }
        if let Some(out) = inflate_gzip(compressed) {
            return out;
        }
        compressed.to_vec()
    }

    /// `WP_Http_Encoding::compatible_gzinflate( $gz_data )`.
    pub fn compatible_gzinflate(gz_data: &[u8]) -> Option<Vec<u8>> {
        if gz_data.len() >= 18 && gz_data.starts_with(&[0x1f, 0x8b, 0x08]) {
            let mut i = 10usize;
            let flg = gz_data[3];
            if flg > 0 {
                if (flg & 4) != 0 && i + 2 <= gz_data.len() {
                    let xlen = u16::from_le_bytes([gz_data[i], gz_data[i + 1]]) as usize;
                    i = i.saturating_add(2 + xlen);
                }
                if (flg & 8) != 0 {
                    let pos = gz_data.get(i..)?.iter().position(|&b| b == 0)?;
                    i += pos + 1;
                }
                if (flg & 16) != 0 {
                    let pos = gz_data.get(i..)?.iter().position(|&b| b == 0)?;
                    i += pos + 1;
                }
                if (flg & 2) != 0 {
                    i += 2;
                }
            }
            if i <= gz_data.len().saturating_sub(8)
                && let Some(out) = inflate_raw(&gz_data[i..gz_data.len() - 8])
            {
                return Some(out);
            }
        }
        if gz_data.len() > 2
            && let Some(out) = inflate_raw(&gz_data[2..])
        {
            return Some(out);
        }
        None
    }

    /// `WP_Http_Encoding::accept_encoding( $url, $args )`.
    pub fn accept_encoding<C: HookContext>(
        ctx: &mut C,
        url: &str,
        decompress: bool,
        stream: bool,
        limit_response_size: Option<usize>,
    ) -> String {
        let mut types = PhpArray::new();
        let enabled =
            Self::is_available() && decompress && !stream && limit_response_size.is_none();
        if enabled {
            types.insert(Key::Int(0), Value::String(b"deflate;q=1.0".to_vec()));
            types.insert(Key::Int(1), Value::String(b"compress;q=0.5".to_vec()));
            types.insert(Key::Int(2), Value::String(b"gzip;q=0.5".to_vec()));
        }
        let mut args = PhpArray::new();
        args.insert(Key::String(b"decompress".to_vec()), Value::Bool(decompress));
        args.insert(Key::String(b"stream".to_vec()), Value::Bool(stream));
        if let Some(lim) = limit_response_size {
            args.insert(
                Key::String(b"limit_response_size".to_vec()),
                Value::Int(lim as i64),
            );
        }
        let filtered = apply_filters(
            ctx,
            "wp_http_accept_encoding",
            Value::Array(types),
            &[Value::String(url.as_bytes().to_vec()), Value::Array(args)],
        );
        match filtered {
            Value::Array(a) => a
                .iter()
                .map(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        }
    }

    /// `WP_Http_Encoding::content_encoding()`.
    pub fn content_encoding() -> &'static str {
        "deflate"
    }

    /// `WP_Http_Encoding::should_decode( $headers )`.
    pub fn should_decode(headers: &Value) -> bool {
        match headers {
            Value::Array(map) => map
                .get_bytes(b"content-encoding")
                .is_some_and(|v| v.to_bool()),
            Value::String(bytes) => {
                let s = String::from_utf8_lossy(bytes).to_ascii_lowercase();
                s.contains("content-encoding:")
            }
            _ => false,
        }
    }

    /// `WP_Http_Encoding::is_available()`.
    pub fn is_available() -> bool {
        true
    }
}

fn inflate_raw(data: &[u8]) -> Option<Vec<u8>> {
    let mut dec = DeflateDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).ok()?;
    Some(out)
}

fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    let mut dec = ZlibDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).ok()?;
    Some(out)
}

fn inflate_gzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut dec = GzDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).ok()?;
    Some(out)
}
