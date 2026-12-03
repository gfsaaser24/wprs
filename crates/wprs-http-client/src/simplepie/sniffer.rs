//! `SimplePie\Content\Type\Sniffer`: the content type of a fetched feed.
use super::strings::{char_at, strpos, strspn, strtolower, substr, trim};

/// What the sniffer reads of a `SimplePie\HTTP\Response`.
pub trait Response {
    fn has_header(&self, name: &str) -> bool;
    fn get_header_line(&self, name: &str) -> Vec<u8>;
    fn get_body_content(&self) -> Vec<u8>;
}

/// The result of a `get_type()`-style method: `None` is `false`.
pub type Sniffed = Option<Vec<u8>>;

fn text(value: &str) -> Sniffed {
    Some(value.as_bytes().to_vec())
}

pub struct Sniffer<'a, R: Response> {
    pub file: &'a R,
}

impl<R: Response> Sniffer<'_, R> {
    /// `get_type()`.
    pub fn get_type(&self) -> Sniffed {
        let content_type = self
            .file
            .has_header("content-type")
            .then(|| self.file.get_header_line("content-type"));
        let content_encoding = self
            .file
            .has_header("content-encoding")
            .then(|| self.file.get_header_line("content-encoding"));
        let Some(content_type) = content_type else {
            return self.unknown();
        };
        if content_encoding.is_none()
            && [
                &b"text/plain"[..],
                b"text/plain; charset=ISO-8859-1",
                b"text/plain; charset=iso-8859-1",
                b"text/plain; charset=UTF-8",
            ]
            .contains(&content_type.as_slice())
        {
            return self.text_or_binary();
        }
        let official = match strpos(&content_type, b";", 0) {
            Some(pos) => substr(&content_type, 0, Some(pos)),
            None => content_type.clone(),
        };
        let official = trim(&strtolower(&official), b" \t\n\r\0\x0b");
        if official == b"unknown/unknown" || official == b"application/unknown" {
            self.unknown()
        } else if official.ends_with(b"+xml")
            || official == b"text/xml"
            || official == b"application/xml"
        {
            Some(official)
        } else if official.starts_with(b"image/") {
            match self.image() {
                Some(found) if !found.is_empty() && found != b"0" => Some(found),
                _ => Some(official),
            }
        } else if official == b"text/html" {
            self.feed_or_html()
        } else {
            Some(official)
        }
    }

    /// `text_or_binary()`.
    pub fn text_or_binary(&self) -> Sniffed {
        let body = self.file.get_body_content();
        if body.starts_with(b"\xFE\xFF")
            || body.starts_with(b"\xFF\xFE")
            || body.starts_with(b"\x00\x00\xFE\xFF")
            || body.starts_with(b"\xEF\xBB\xBF")
        {
            text("text/plain")
        } else if body
            .iter()
            .any(|b| matches!(b, 0x00..=0x08 | 0x0E..=0x1A | 0x1C..=0x1F))
        {
            text("application/octet-stream")
        } else {
            text("text/plain")
        }
    }

    /// `unknown()`.
    pub fn unknown(&self) -> Sniffed {
        let body = self.file.get_body_content();
        let ws = strspn(&body, b"\x09\x0A\x0B\x0C\x0D\x20", 0);
        if strtolower(&substr(&body, ws, Some(14))) == b"<!doctype html"
            || strtolower(&substr(&body, ws, Some(5))) == b"<html"
            || strtolower(&substr(&body, ws, Some(7))) == b"<script"
        {
            text("text/html")
        } else if body.starts_with(b"%PDF-") {
            text("application/pdf")
        } else if body.starts_with(b"%!PS-Adobe-") {
            text("application/postscript")
        } else if let Some(image) = image_type(&body) {
            text(image)
        } else {
            self.text_or_binary()
        }
    }

    /// `image()`.
    pub fn image(&self) -> Sniffed {
        image_type(&self.file.get_body_content()).and_then(text)
    }

    /// `feed_or_html()`.
    pub fn feed_or_html(&self) -> Sniffed {
        let body = self.file.get_body_content();
        let len = body.len();
        let mut pos = strspn(&body, b"\x09\x0A\x0D\x20\xEF\xBB\xBF", 0);
        while pos < len {
            match body[pos] {
                b'\t' | b'\n' | b'\r' | b' ' => {
                    pos += strspn(&body, b"\x09\x0A\x0D\x20", pos);
                    continue;
                }
                b'<' => pos += 1,
                _ => return text("text/html"),
            }
            if substr(&body, pos, Some(3)) == b"!--" {
                pos += 3;
                match (pos < len).then(|| strpos(&body, b"-->", pos)).flatten() {
                    Some(end) => pos = end + 3,
                    None => return text("text/html"),
                }
            } else if char_at(&body, pos) == b"!" {
                match (pos < len).then(|| strpos(&body, b">", pos)).flatten() {
                    Some(end) => pos = end + 1,
                    None => return text("text/html"),
                }
            } else if char_at(&body, pos) == b"?" {
                match (pos < len).then(|| strpos(&body, b"?>", pos)).flatten() {
                    Some(end) => pos = end + 2,
                    None => return text("text/html"),
                }
            } else if substr(&body, pos, Some(3)) == b"rss"
                || substr(&body, pos, Some(7)) == b"rdf:RDF"
            {
                return text("application/rss+xml");
            } else if substr(&body, pos, Some(4)) == b"feed" {
                return text("application/atom+xml");
            } else {
                return text("text/html");
            }
        }
        text("text/html")
    }
}

fn image_type(body: &[u8]) -> Option<&'static str> {
    if body.starts_with(b"GIF87a") || body.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if body.starts_with(b"\x89\x50\x4E\x47\x0D\x0A\x1A\x0A") {
        Some("image/png")
    } else if body.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else if body.starts_with(b"\x42\x4D") {
        Some("image/bmp")
    } else if body.starts_with(b"\x00\x00\x01\x00") {
        Some("image/vnd.microsoft.icon")
    } else {
        None
    }
}
