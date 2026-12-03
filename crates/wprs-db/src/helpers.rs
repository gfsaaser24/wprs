//! Pure string helpers of `wpdb` (wp-includes/class-wpdb.php): `esc_like`,
//! `quote_identifier`, `_escape_identifier_value`, `_weak_escape`,
//! `check_ascii` and `parse_db_host`.

/// `wpdb::esc_like( $text )`: `addcslashes( $text, '_%\\' )`.
pub fn esc_like(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &byte in text {
        if matches!(byte, b'_' | b'%' | b'\\') {
            out.push(b'\\');
        }
        out.push(byte);
    }
    out
}

/// `wpdb::_escape_identifier_value( $identifier )`: backticks double.
pub fn escape_identifier_value(identifier: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(identifier.len());
    for &byte in identifier {
        if byte == b'`' {
            out.push(b'`');
        }
        out.push(byte);
    }
    out
}

/// `wpdb::quote_identifier( $identifier )`.
pub fn quote_identifier(identifier: &[u8]) -> Vec<u8> {
    let mut out = vec![b'`'];
    out.extend(escape_identifier_value(identifier));
    out.push(b'`');
    out
}

/// `wpdb::_weak_escape( $message )`: `addslashes()` (the deprecation notice for
/// the one-argument call is the caller's `_deprecated_function`).
pub fn weak_escape(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len());
    for &byte in message {
        match byte {
            0 => out.extend_from_slice(b"\\0"),
            b'\'' | b'"' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            byte => out.push(byte),
        }
    }
    out
}

/// `wpdb::check_ascii( $input )`.
pub fn check_ascii(input: &[u8]) -> bool {
    input.is_ascii()
}

/// The result of `wpdb::parse_db_host()`.
#[derive(Debug, PartialEq, Eq)]
pub struct DbHost {
    pub host: Vec<u8>,
    pub port: Option<i64>,
    pub socket: Option<Vec<u8>>,
    pub is_ipv6: bool,
}

/// PHP's `absint( '123' )` for a digit string: `(int)` saturates at the integer maximum.
fn digits_to_int(digits: &[u8]) -> i64 {
    let mut value: i64 = 0;
    for &digit in digits {
        value = match value
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(digit - b'0')))
        {
            Some(next) => next,
            None => return i64::MAX,
        };
    }
    value
}

/// `wpdb::parse_db_host( $host )`; `None` is PHP `false`.
pub fn parse_db_host(host: &[u8]) -> Option<DbHost> {
    let mut socket = None;
    let mut host = host;
    if let Some(at) = host.windows(2).position(|pair| pair == b":/") {
        socket = Some(host[at + 1..].to_vec());
        host = &host[..at];
    }
    let colons = host.iter().filter(|b| **b == b':').count();
    let is_ipv6 = colons > 1;
    let (name, port): (&[u8], Option<&[u8]>) = if is_ipv6 {
        // ^(?:\[)?(?P<host>[0-9a-fA-F:]+)(?:\]:(?P<port>[\d]+))?
        let start = usize::from(host.first() == Some(&b'['));
        let length = host[start..]
            .iter()
            .take_while(|b| b.is_ascii_hexdigit() || **b == b':')
            .count();
        if length == 0 {
            return None;
        }
        let name = &host[start..start + length];
        let rest = &host[start + length..];
        let port = rest.strip_prefix(b"]:").and_then(|digits| {
            let n = digits.iter().take_while(|b| b.is_ascii_digit()).count();
            (n > 0).then(|| &digits[..n])
        });
        (name, port)
    } else {
        // ^(?P<host>[^:/]*)(?::(?P<port>[\d]+))?
        let length = host
            .iter()
            .take_while(|b| **b != b':' && **b != b'/')
            .count();
        let name = &host[..length];
        let port = host[length..].strip_prefix(b":").and_then(|digits| {
            let n = digits.iter().take_while(|b| b.is_ascii_digit()).count();
            (n > 0).then(|| &digits[..n])
        });
        (name, port)
    };
    // `! empty( ... )`: an empty string and "0" are both empty.
    let name = if name.is_empty() || name == b"0" {
        Vec::new()
    } else {
        name.to_vec()
    };
    let port = port.filter(|digits| *digits != b"0").map(digits_to_int);
    Some(DbHost {
        host: name,
        port,
        socket,
        is_ipv6,
    })
}
