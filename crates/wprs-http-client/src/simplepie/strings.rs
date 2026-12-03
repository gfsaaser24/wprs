//! The PHP string functions the SimplePie parsers lean on, over bytes.

/// `strspn( $subject, $mask, $offset )`.
pub fn strspn(subject: &[u8], mask: &[u8], offset: usize) -> usize {
    if offset > subject.len() {
        return 0;
    }
    subject[offset..]
        .iter()
        .take_while(|b| mask.contains(b))
        .count()
}

/// `strcspn( $subject, $mask, $offset )`.
pub fn strcspn(subject: &[u8], mask: &[u8], offset: usize) -> usize {
    if offset > subject.len() {
        return 0;
    }
    subject[offset..]
        .iter()
        .take_while(|b| !mask.contains(b))
        .count()
}

/// `substr( $subject, $offset, $length )` for non-negative arguments.
pub fn substr(subject: &[u8], offset: usize, length: Option<usize>) -> Vec<u8> {
    if offset > subject.len() {
        return Vec::new();
    }
    let rest = &subject[offset..];
    match length {
        Some(length) => rest[..length.min(rest.len())].to_vec(),
        None => rest.to_vec(),
    }
}

/// `trim( $string, $characters )`.
pub fn trim(bytes: &[u8], mask: &[u8]) -> Vec<u8> {
    let start = bytes
        .iter()
        .position(|b| !mask.contains(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !mask.contains(b))
        .map_or(start, |i| i + 1);
    bytes[start..end].to_vec()
}

/// `$string[$offset]` as a one-byte slice: empty past the end (a warning in PHP).
pub fn char_at(subject: &[u8], offset: usize) -> &[u8] {
    subject.get(offset..=offset).unwrap_or(&[])
}

/// `strpos( $haystack, $needle, $offset )`.
pub fn strpos(haystack: &[u8], needle: &[u8], offset: usize) -> Option<usize> {
    if offset > haystack.len() {
        return None;
    }
    haystack[offset..]
        .windows(needle.len().max(1))
        .position(|w| w == needle)
        .map(|i| i + offset)
}

/// `strtolower()` (ASCII only since PHP 8).
pub fn strtolower(bytes: &[u8]) -> Vec<u8> {
    bytes.to_ascii_lowercase()
}

/// The truthiness of a string.
pub fn truthy(bytes: &[u8]) -> bool {
    !(bytes.is_empty() || bytes == b"0")
}
