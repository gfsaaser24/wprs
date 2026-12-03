//! WordPress UTF-8 primitives (wp-includes/utf8.php, compat-utf8.php and compat.php).
//!
//! Rust's validator and lossy decoder implement the same well-formed UTF-8 and
//! Unicode maximal-subpart replacement rules as the pinned WordPress functions.
use wprs_hooks::HookContext;
use wprs_php::Value;

/// wp_is_valid_utf8: rejects overlong forms, surrogates and out-of-range scalars;
/// Unicode noncharacters remain valid UTF-8.
pub fn wp_is_valid_utf8(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok()
}

/// wp_scrub_utf8: replaces each maximal ill-formed subpart with U+FFFD.
pub fn wp_scrub_utf8(bytes: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(bytes).into_owned().into_bytes()
}

/// wp-includes/utf8.php::wp_has_noncharacters. Matches raw UTF-8 byte sequences
/// for U+FDD0..U+FDEF, U+FFFE..U+FFFF and U+1FFFE..U+10FFFF noncharacters even
/// when malformed UTF-8 exists elsewhere in `text`.
pub fn wp_has_noncharacters(text: &[u8]) -> bool {
    let len = text.len();
    for i in 0..len {
        if text[i] == 0xEF && i + 2 < len {
            let b2 = text[i + 1];
            let b3 = text[i + 2];
            if (b2 == 0xB7 && (0x90..=0xAF).contains(&b3))
                || (b2 == 0xBF && (b3 == 0xBE || b3 == 0xBF))
            {
                return true;
            }
        } else if i + 3 < len && text[i + 2] == 0xBF && (text[i + 3] == 0xBE || text[i + 3] == 0xBF)
        {
            let b1 = text[i];
            let b2 = text[i + 1];
            let matches_plane = (b1 == 0xF0 && matches!(b2, 0x9F | 0xAF | 0xBF))
                || ((0xF1..=0xF3).contains(&b1) && matches!(b2, 0x8F | 0x9F | 0xAF | 0xBF))
                || (b1 == 0xF4 && b2 == 0x8F);
            if matches_plane {
                return true;
            }
        }
    }
    false
}

/// wp-includes/compat-utf8.php::_wp_scan_utf8.
pub fn wp_scan_utf8(
    bytes: &[u8],
    at: &mut usize,
    invalid_length: &mut usize,
    max_bytes: Option<usize>,
    max_code_points: Option<usize>,
    has_noncharacters: &mut bool,
) -> usize {
    let byte_length = bytes.len();
    let end = byte_length.min(at.saturating_add(max_bytes.unwrap_or(usize::MAX)));
    *invalid_length = 0;
    let mut count = 0usize;
    let max_count = max_code_points.unwrap_or(usize::MAX);
    *has_noncharacters = false;

    let mut i = *at;
    while i < end && count <= max_count {
        let limit = (end - i).min(max_count - count);
        let ascii_byte_count = bytes[i..i + limit]
            .iter()
            .take_while(|&&b| b <= 0x7F)
            .count();

        if count + ascii_byte_count >= max_count {
            *at = i + (max_count - count);
            return max_count;
        }

        count += ascii_byte_count;
        i += ascii_byte_count;

        if i >= end {
            *at = end;
            return count;
        }

        let b1 = bytes[i];
        let b2 = bytes.get(i + 1).copied().unwrap_or(0xC0);

        // Valid two-byte code points.
        if (0xC2..=0xDF).contains(&b1) && (0x80..=0xBF).contains(&b2) {
            count += 1;
            i += 2;
            continue;
        }

        // Valid three-byte code points.
        let b3 = bytes.get(i + 2).copied().unwrap_or(0xC0);
        if (0x80..=0xBF).contains(&b3)
            && ((b1 == 0xE0 && (0xA0..=0xBF).contains(&b2))
                || ((0xE1..=0xEC).contains(&b1) && (0x80..=0xBF).contains(&b2))
                || (b1 == 0xED && (0x80..=0x9F).contains(&b2))
                || ((0xEE..=0xEF).contains(&b1) && (0x80..=0xBF).contains(&b2)))
        {
            count += 1;
            i += 3;
            if b1 == 0xEF
                && ((b2 == 0xB7 && (0x90..=0xAF).contains(&b3))
                    || (b2 == 0xBF && (b3 == 0xBE || b3 == 0xBF)))
            {
                *has_noncharacters = true;
            }
            continue;
        }

        // Valid four-byte code points.
        let b4 = bytes.get(i + 3).copied().unwrap_or(0xC0);
        if (0x80..=0xBF).contains(&b3)
            && (0x80..=0xBF).contains(&b4)
            && ((b1 == 0xF0 && (0x90..=0xBF).contains(&b2))
                || ((0xF1..=0xF3).contains(&b1) && (0x80..=0xBF).contains(&b2))
                || (b1 == 0xF4 && (0x80..=0x8F).contains(&b2)))
        {
            count += 1;
            i += 4;
            if (b2 & 0x0F) == 0x0F && b3 == 0xBF && (b4 == 0xBE || b4 == 0xBF) {
                *has_noncharacters = true;
            }
            continue;
        }

        // invalid_utf8:
        *at = i;
        *invalid_length = 1;

        if (b1 & 0x80) == 0x00 || (b1 & 0xE0) == 0xC0 {
            return count;
        }

        if (b1 & 0xF0) == 0xE0 {
            let b2_valid = (b1 == 0xE0 && (0xA0..=0xBF).contains(&b2))
                || ((0xE1..=0xEC).contains(&b1) && (0x80..=0xBF).contains(&b2))
                || (b1 == 0xED && (0x80..=0x9F).contains(&b2))
                || ((0xEE..=0xEF).contains(&b1) && (0x80..=0xBF).contains(&b2));
            *invalid_length = (end - i).min(if b2_valid { 2 } else { 1 });
            return count;
        } else if (b1 & 0xF8) == 0xF0 {
            let b2_valid = (b1 == 0xF0 && (0x90..=0xBF).contains(&b2))
                || ((0xF1..=0xF3).contains(&b1) && (0x80..=0xBF).contains(&b2))
                || (b1 == 0xF4 && (0x80..=0x8F).contains(&b2));
            let b3_valid = (0x80..=0xBF).contains(&b3);
            let span = if b2_valid {
                if b3_valid { 3 } else { 2 }
            } else {
                1
            };
            *invalid_length = (end - i).min(span);
            return count;
        }

        return count;
    }

    *at = i;
    count
}

/// wp-includes/compat-utf8.php::_wp_is_valid_utf8_fallback.
pub fn wp_is_valid_utf8_fallback(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    let mut next_byte_at = 0;
    let mut invalid_length = 0;
    let mut has_nonchars = false;
    wp_scan_utf8(
        bytes,
        &mut next_byte_at,
        &mut invalid_length,
        None,
        None,
        &mut has_nonchars,
    );
    bytes.len() == next_byte_at && invalid_length == 0
}

/// wp-includes/compat-utf8.php::_wp_scrub_utf8_fallback.
pub fn wp_scrub_utf8_fallback(bytes: &[u8]) -> Vec<u8> {
    let bytes_length = bytes.len();
    let mut next_byte_at = 0;
    let mut was_at = 0;
    let mut invalid_length = 0;
    let mut has_nonchars = false;
    let mut scrubbed = Vec::with_capacity(bytes_length);

    while next_byte_at <= bytes_length {
        wp_scan_utf8(
            bytes,
            &mut next_byte_at,
            &mut invalid_length,
            None,
            None,
            &mut has_nonchars,
        );

        if next_byte_at >= bytes_length {
            if was_at == 0 {
                return bytes.to_vec();
            }
            let end = next_byte_at
                .saturating_sub(invalid_length)
                .min(bytes_length);
            if was_at < end {
                scrubbed.extend_from_slice(&bytes[was_at..end]);
            }
            return scrubbed;
        }

        scrubbed.extend_from_slice(&bytes[was_at..next_byte_at]);
        scrubbed.extend_from_slice("\u{FFFD}".as_bytes());

        next_byte_at += invalid_length;
        was_at = next_byte_at;
    }

    scrubbed
}

/// wp-includes/compat-utf8.php::_wp_utf8_codepoint_count.
pub fn wp_utf8_codepoint_count(
    text: &[u8],
    byte_offset: i64,
    max_byte_length: Option<i64>,
) -> usize {
    if byte_offset < 0 {
        return 0;
    }
    let byte_offset = byte_offset as usize;
    let end = text.len();
    if byte_offset >= end {
        return 0;
    }
    let max_len = max_byte_length.unwrap_or(i64::MAX);
    if max_len <= 0 {
        return 0;
    }
    let max_byte_length = (end - byte_offset).min(max_len as usize);
    let mut count = 0usize;
    let mut at = byte_offset;
    let mut invalid_length = 0usize;
    let mut has_nonchars = false;

    while at < end && (at - byte_offset) < max_byte_length {
        let rem = max_byte_length - (at - byte_offset);
        count += wp_scan_utf8(
            text,
            &mut at,
            &mut invalid_length,
            Some(rem),
            None,
            &mut has_nonchars,
        );
        if invalid_length > 0 {
            count += 1;
        }
        at += invalid_length;
    }

    count
}

/// wp-includes/compat-utf8.php::_wp_utf8_codepoint_span.
pub fn wp_utf8_codepoint_span(
    text: &[u8],
    mut byte_offset: usize,
    max_code_points: usize,
    found_code_points: &mut usize,
) -> usize {
    let was_at = byte_offset;
    let mut invalid_length = 0usize;
    let mut has_nonchars = false;
    let end = text.len();
    *found_code_points = 0;

    while byte_offset < end && *found_code_points < max_code_points {
        let needed = max_code_points - *found_code_points;
        let chunk_count = wp_scan_utf8(
            text,
            &mut byte_offset,
            &mut invalid_length,
            None,
            Some(needed),
            &mut has_nonchars,
        );
        *found_code_points += chunk_count;

        if invalid_length != 0 && *found_code_points < max_code_points {
            *found_code_points += 1;
            byte_offset += invalid_length;
        }
    }

    byte_offset.saturating_sub(was_at)
}

/// wp-includes/compat-utf8.php::_wp_has_noncharacters_fallback.
pub fn wp_has_noncharacters_fallback<C: HookContext>(
    ctx: &mut C,
    text: &[u8],
    wp_debug: bool,
) -> bool {
    wprs_hooks::deprecated_function(
        ctx,
        b"_wp_has_noncharacters_fallback",
        b"7.1.0",
        b"",
        wp_debug,
    );
    wp_has_noncharacters(text)
}

/// wp-includes/compat-utf8.php::_wp_utf8_encode_fallback.
pub fn wp_utf8_encode_fallback(iso_8859_1_text: &[u8]) -> Vec<u8> {
    let mut at = 0usize;
    let mut was_at = 0usize;
    let end = iso_8859_1_text.len();
    let mut utf8 = Vec::with_capacity(end);

    while at < end {
        let ascii_byte_count = iso_8859_1_text[at..]
            .iter()
            .take_while(|&&b| b <= 0x7F)
            .count();
        if ascii_byte_count > 0 {
            at += ascii_byte_count;
            continue;
        }

        let code_point = iso_8859_1_text[at];
        let byte1 = 0xC0 | (code_point >> 6);
        let byte2 = 0x80 | (code_point & 0x3F);

        utf8.extend_from_slice(&iso_8859_1_text[was_at..at]);
        utf8.push(byte1);
        utf8.push(byte2);

        at += 1;
        was_at = at;
    }

    if was_at == 0 {
        return iso_8859_1_text.to_vec();
    }

    utf8.extend_from_slice(&iso_8859_1_text[was_at..]);
    utf8
}

/// wp-includes/compat-utf8.php::_wp_utf8_decode_fallback.
pub fn wp_utf8_decode_fallback(utf8_text: &[u8]) -> Vec<u8> {
    let mut at = 0usize;
    let mut was_at = 0usize;
    let end = utf8_text.len();
    let mut iso_8859_1_text = Vec::with_capacity(end);

    while at < end {
        let ascii_byte_count = utf8_text[at..].iter().take_while(|&&b| b <= 0x7F).count();
        if ascii_byte_count > 0 {
            at += ascii_byte_count;
            continue;
        }

        let mut next_at = at;
        let mut invalid_length = 0usize;
        let mut has_nonchars = false;
        let found = wp_scan_utf8(
            utf8_text,
            &mut next_at,
            &mut invalid_length,
            None,
            Some(1),
            &mut has_nonchars,
        );
        let span_length = next_at - at;
        let mut next_byte: Option<u8> = Some(b'?');

        if found != 1 {
            if invalid_length > 0 {
                next_byte = None;
            } else {
                break;
            }
        } else {
            let byte1 = utf8_text[at];
            if (byte1 & 0xE0) == 0xC0 {
                let byte2 = utf8_text[at + 1];
                let code_point = ((u16::from(byte1 & 0x1F)) << 6) | u16::from(byte2 & 0x3F);
                if code_point <= 0xFF {
                    next_byte = Some(code_point as u8);
                }
            }
        }

        iso_8859_1_text.extend_from_slice(&utf8_text[was_at..at]);
        if let Some(b) = next_byte {
            iso_8859_1_text.push(b);
        }
        at += span_length;
        was_at = at;

        if invalid_length > 0 {
            iso_8859_1_text.push(b'?');
            at += invalid_length;
            was_at = at;
        }
    }

    if was_at == 0 {
        return utf8_text.to_vec();
    }

    iso_8859_1_text.extend_from_slice(&utf8_text[was_at..]);
    iso_8859_1_text
}

/// compat.php::_is_utf8_charset does not coerce non-string values or trim text.
pub fn is_utf8_charset_slug(value: &Value) -> bool {
    matches!(value, Value::String(bytes) if bytes.eq_ignore_ascii_case(b"UTF-8") || bytes.eq_ignore_ascii_case(b"UTF8"))
}

/// The PHP function caches the charset only for the current request. Implementors
/// keep this slot in their request context; option retrieval remains fallible.
pub trait Utf8Context {
    type Error;
    fn cached_utf8_charset(&mut self) -> &mut Option<bool>;
    fn blog_charset(&mut self) -> Result<Value, Self::Error>;
}

/// functions.php::is_utf8_charset, including null's option-lookup behavior.
pub fn is_utf8_charset<C: Utf8Context>(
    ctx: &mut C,
    charset: Option<&Value>,
) -> Result<bool, C::Error> {
    match charset {
        Some(value) if !matches!(value, Value::Null) => Ok(is_utf8_charset_slug(value)),
        _ => Ok(is_utf8_charset_slug(&ctx.blog_charset()?)),
    }
}

/// formatting.php::wp_check_invalid_utf8, using a byte-string API. Empty input
/// skips charset retrieval; the first nonempty call fixes the charset for this
/// request even when the option changes later. This never changes stored bytes.
pub fn wp_check_invalid_utf8<C: Utf8Context>(
    ctx: &mut C,
    text: &[u8],
    strip: bool,
) -> Result<Vec<u8>, C::Error> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let is_utf8 = match *ctx.cached_utf8_charset() {
        Some(value) => value,
        None => {
            let value = is_utf8_charset(ctx, None)?;
            *ctx.cached_utf8_charset() = Some(value);
            value
        }
    };
    Ok(if !is_utf8 || wp_is_valid_utf8(text) {
        text.to_vec()
    } else if strip {
        wp_scrub_utf8(text)
    } else {
        Vec::new()
    })
}
