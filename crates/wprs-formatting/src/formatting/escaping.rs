//! Byte-string ports of WordPress HTML escaping. PHP string-coercion diagnostics
//! and unsupported-charset warnings need a diagnostic adapter and fail explicitly.
use crate::{
    entities::{self, EntityTables},
    utf8::{self, Utf8Context},
};
use std::{error::Error, fmt};
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Value, encode_stored};

pub trait EscapeContext: Utf8Context + HookContext {
    fn entity_tables(&self) -> &EntityTables;
}

#[derive(Debug)]
pub enum EscapeError<E> {
    Context(E),
    Unsupported(&'static str),
}
impl<E: fmt::Display> fmt::Display for EscapeError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Context(error) => write!(f, "Escaping option lookup failed: {error}"),
            Self::Unsupported(part) => write!(f, "Escaping behavior is not implemented: {part}"),
        }
    }
}
impl<E: Error + 'static> Error for EscapeError<E> {}

fn charset_bytes<E>(value: &Value) -> Result<Vec<u8>, EscapeError<E>> {
    match value {
        Value::String(bytes) => Ok(bytes.clone()),
        Value::Null | Value::Array(_) | Value::Object { .. } => Err(EscapeError::Unsupported(
            "charset string-coercion diagnostic adapter",
        )),
        scalar => Ok(encode_stored(scalar).expect("scalar storage conversion")),
    }
}

/// functions.php::_canonical_charset. Retains the original scalar type when no
/// canonical replacement is made, including false (PHP's default-charset hint).
pub fn canonical_charset<C: Utf8Context>(
    ctx: &mut C,
    charset: &Value,
) -> Result<Value, EscapeError<C::Error>> {
    if utf8::is_utf8_charset(ctx, Some(charset)).map_err(EscapeError::Context)? {
        return Ok(Value::String(b"UTF-8".to_vec()));
    }
    let bytes = charset_bytes(charset)?;
    if bytes.eq_ignore_ascii_case(b"iso-8859-1") || bytes.eq_ignore_ascii_case(b"iso8859-1") {
        Ok(Value::String(b"ISO-8859-1".to_vec()))
    } else {
        Ok(charset.clone())
    }
}

#[derive(Clone, Copy)]
enum Charset {
    Utf8,
    SingleByte,
    Big5,
    Gb2312,
    Sjis,
    EucJp,
}
impl Charset {
    // PHP 8.3.20 ext/standard/html_tables.h::charset_map. UTF8 (no hyphen)
    // is normalized by WordPress before reaching this resolver.
    fn resolve<E>(hint: &[u8]) -> Result<Self, EscapeError<E>> {
        let hint = hint.split(|b| *b == 0).next().unwrap_or_default();
        if hint.is_empty() || hint.eq_ignore_ascii_case(b"UTF-8") {
            return Ok(Self::Utf8);
        }
        for (names, charset) in [
            (
                &[
                    "ISO-8859-1",
                    "ISO8859-1",
                    "ISO-8859-15",
                    "ISO8859-15",
                    "cp1252",
                    "Windows-1252",
                    "1252",
                    "KOI8-R",
                    "koi8-ru",
                    "koi8r",
                    "cp1251",
                    "Windows-1251",
                    "win-1251",
                    "iso8859-5",
                    "iso-8859-5",
                    "cp866",
                    "866",
                    "ibm866",
                    "MacRoman",
                ][..],
                Self::SingleByte,
            ),
            (&["BIG5", "950", "BIG5-HKSCS"][..], Self::Big5),
            (&["GB2312", "936"][..], Self::Gb2312),
            (
                &["Shift_JIS", "SJIS", "932", "SJIS-win", "CP932"][..],
                Self::Sjis,
            ),
            (&["EUCJP", "EUC-JP", "eucJP-win"][..], Self::EucJp),
        ] {
            if names
                .iter()
                .any(|name| hint.eq_ignore_ascii_case(name.as_bytes()))
            {
                return Ok(charset);
            }
        }
        Err(EscapeError::Unsupported(
            "unsupported charset warning diagnostic adapter",
        ))
    }
    fn valid(self, bytes: &[u8]) -> bool {
        if matches!(self, Self::Utf8) {
            return utf8::wp_is_valid_utf8(bytes);
        }
        let mut i = 0;
        while i < bytes.len() {
            let byte = bytes[i];
            let width = match self {
                Self::SingleByte => 1,
                Self::Big5 if (0x81..=0xfe).contains(&byte) => {
                    if !bytes
                        .get(i + 1)
                        .is_some_and(|b| matches!(b, 0x40..=0x7e | 0xa1..=0xfe))
                    {
                        return false;
                    }
                    2
                }
                Self::Big5 => 1,
                Self::Gb2312 if (0xa1..=0xfe).contains(&byte) => {
                    if !bytes.get(i + 1).is_some_and(|b| (0xa1..=0xfe).contains(b)) {
                        return false;
                    }
                    2
                }
                Self::Gb2312 => {
                    if matches!(byte, 0x8e | 0x8f | 0xa0 | 0xff) {
                        return false;
                    }
                    1
                }
                Self::Sjis if matches!(byte, 0x81..=0x9f | 0xe0..=0xfc) => {
                    if !bytes
                        .get(i + 1)
                        .is_some_and(|b| matches!(b, 0x40..=0x7e | 0x80..=0xfc))
                    {
                        return false;
                    }
                    2
                }
                Self::Sjis => {
                    if byte >= 0x80 && !(0xa1..=0xdf).contains(&byte) {
                        return false;
                    }
                    1
                }
                Self::EucJp if (0xa1..=0xfe).contains(&byte) || byte == 0x8e => {
                    let end = if byte == 0x8e { 0xdf } else { 0xfe };
                    if !bytes.get(i + 1).is_some_and(|b| (0xa1..=end).contains(b)) {
                        return false;
                    }
                    2
                }
                Self::EucJp if byte == 0x8f => {
                    if !bytes
                        .get(i + 1..i + 3)
                        .is_some_and(|tail| tail.iter().all(|b| (0xa1..=0xfe).contains(b)))
                    {
                        return false;
                    }
                    3
                }
                Self::EucJp => {
                    if matches!(byte, 0xa0 | 0xff) {
                        return false;
                    }
                    1
                }
                Self::Utf8 => unreachable!(),
            };
            i += width;
        }
        true
    }
}

#[derive(Clone, Copy)]
struct Quotes {
    single: bool,
    double: bool,
    xml: bool,
}
impl Quotes {
    fn from_value(value: &Value) -> Self {
        let (single, double, xml) = if !value.to_bool() {
            (false, false, false)
        } else {
            match value {
                Value::Int(2) => (false, true, false),
                Value::Int(16) => (true, true, true),
                Value::String(bytes) if bytes == b"single" => (true, false, false),
                Value::String(bytes) if bytes == b"double" => (false, true, false),
                _ => (true, true, false),
            }
        };
        Self {
            single,
            double,
            xml,
        }
    }
}

// PHP htmlspecialchars has its own immutable entity set, independent of KSES's
// tables. HTML401 excludes apos; XML recognizes only its five predefined names.
fn preserved_reference(input: &[u8], xml: bool) -> Option<usize> {
    if let Some(numeric) = input.strip_prefix(b"#") {
        let (digits, base) = if matches!(numeric.first(), Some(b'x' | b'X')) {
            (&numeric[1..], 16)
        } else {
            (numeric, 10)
        };
        let mut value = 0_u32;
        let mut count = 0;
        for byte in digits {
            let digit = (*byte as char).to_digit(base);
            let Some(digit) = digit else {
                break;
            };
            value = value.checked_mul(base)?.checked_add(digit)?;
            if value > 0x10ffff {
                return None;
            }
            count += 1;
        }
        return (count > 0 && digits.get(count) == Some(&b';'))
            .then_some(input.len() - digits.len() + count + 1);
    }
    let end = input.iter().position(|b| !b.is_ascii_alphanumeric())?;
    if input[end] != b';' {
        return None;
    }
    let name = &input[..end];
    let accepted = if xml {
        matches!(name, b"amp" | b"lt" | b"gt" | b"apos" | b"quot")
    } else {
        name != b"apos"
            && crate::entity_names::HTML_ENTITIES
                .iter()
                .any(|(known, _)| *known == name)
    };
    accepted.then_some(end + 1)
}

fn htmlspecialchars(
    bytes: &[u8],
    quotes: Quotes,
    charset: Charset,
    double_encode: bool,
) -> Vec<u8> {
    if !charset.valid(bytes) {
        return Vec::new();
    }
    let mut output = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'&' if !double_encode
                && let Some(length) = preserved_reference(&bytes[i + 1..], quotes.xml) =>
            {
                output.extend(&bytes[i..i + 1 + length]);
                i += length;
            }
            b'&' => output.extend(b"&amp;"),
            b'<' => output.extend(b"&lt;"),
            b'>' => output.extend(b"&gt;"),
            b'"' if quotes.double => output.extend(b"&quot;"),
            b'\'' if quotes.single => output.extend(if quotes.xml {
                b"&apos;".as_slice()
            } else {
                b"&#039;"
            }),
            byte => output.push(byte),
        }
        i += 1;
    }
    output
}

/// formatting.php::_wp_specialchars, preserving WordPress's early return,
/// strict quote-style comparisons, normalization order and single-quote mode.
/// Pass false for the charset to use the current blog_charset option.
pub fn specialchars<C: EscapeContext>(
    ctx: &mut C,
    text: &[u8],
    quote_style: &Value,
    charset: &Value,
    double_encode: bool,
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    if !text
        .iter()
        .any(|b| matches!(b, b'&' | b'<' | b'>' | b'"' | b'\''))
    {
        return Ok(text.to_vec());
    }
    let charset = if charset.to_bool() {
        charset.clone()
    } else {
        ctx.blog_charset().map_err(EscapeError::Context)?
    };
    let canonical = canonical_charset(ctx, &charset)?;
    let charset = Charset::resolve(&charset_bytes(&canonical)?)?;
    let quotes = Quotes::from_value(quote_style);
    let normalized;
    let text = if double_encode {
        text
    } else {
        normalized = entities::normalize_entities(
            text,
            if quotes.xml { b"xml" } else { b"html" },
            ctx.entity_tables(),
        );
        &normalized
    };
    Ok(htmlspecialchars(text, quotes, charset, double_encode))
}

fn text_bytes<E>(value: &Value) -> Result<Vec<u8>, EscapeError<E>> {
    match value {
        Value::String(bytes) => Ok(bytes.clone()),
        Value::Null => Ok(Vec::new()),
        Value::Array(_) | Value::Object { .. } => Err(EscapeError::Unsupported(
            "text string-coercion diagnostic adapter",
        )),
        scalar => Ok(encode_stored(scalar).expect("scalar storage conversion")),
    }
}
fn escaped_value<C: EscapeContext>(
    ctx: &mut C,
    original: Value,
    hook: &str,
) -> Result<Value, EscapeError<C::Error>> {
    if let Value::String(bytes) = &original
        && !bytes
            .iter()
            .any(|b| matches!(b, b'&' | b'<' | b'>' | b'"' | b'\''))
    {
        let valid = if bytes.is_empty() {
            true
        } else {
            let is_utf8 = match *ctx.cached_utf8_charset() {
                Some(value) => value,
                None => {
                    let value = utf8::is_utf8_charset(ctx, None).map_err(EscapeError::Context)?;
                    *ctx.cached_utf8_charset() = Some(value);
                    value
                }
            };
            !is_utf8 || utf8::wp_is_valid_utf8(bytes)
        };
        if valid {
            if !ctx.hooks().observes_filter(hook) {
                ctx.hooks().record_unobserved_filter(hook);
                return Ok(original);
            }
            return Ok(apply_filters(ctx, hook, original.clone(), &[original]));
        }
        if !ctx.hooks().observes_filter(hook) {
            ctx.hooks().record_unobserved_filter(hook);
            return Ok(Value::String(Vec::new()));
        }
        return Ok(apply_filters(
            ctx,
            hook,
            Value::String(Vec::new()),
            &[original],
        ));
    }
    let bytes = text_bytes(&original)?;
    let checked = utf8::wp_check_invalid_utf8(ctx, &bytes, false).map_err(EscapeError::Context)?;
    let safe = specialchars(ctx, &checked, &Value::Int(3), &Value::Bool(false), false)?;
    Ok(apply_filters(ctx, hook, Value::String(safe), &[original]))
}
/// formatting.php::esc_html, including the original byte string in its filter.
pub fn esc_html<C: EscapeContext>(
    ctx: &mut C,
    text: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    esc_html_value(ctx, Value::String(text.to_vec()))
}
/// Scalar-aware esc_html; the filter receives the original scalar type.
/// Array/object string-coercion diagnostics remain explicit unsupported paths.
pub fn esc_html_value<C: EscapeContext>(
    ctx: &mut C,
    text: Value,
) -> Result<Value, EscapeError<C::Error>> {
    escaped_value(ctx, text, "esc_html")
}
/// formatting.php::esc_attr uses the legacy attribute_escape filter name.
pub fn esc_attr<C: EscapeContext>(
    ctx: &mut C,
    text: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    esc_attr_value(ctx, Value::String(text.to_vec()))
}
/// Scalar-aware esc_attr, preserving the original value in attribute_escape.
pub fn esc_attr_value<C: EscapeContext>(
    ctx: &mut C,
    text: Value,
) -> Result<Value, EscapeError<C::Error>> {
    escaped_value(ctx, text, "attribute_escape")
}

/// formatting.php::esc_textarea: PHP's htmlspecialchars( $text, ENT_QUOTES,
/// get_option( 'blog_charset' ) ) with double encoding, then the esc_textarea
/// filter with the original text. The option value is not canonicalized, so a
/// charset PHP does not know stays an explicit unsupported (warning) path.
pub fn esc_textarea<C: EscapeContext>(
    ctx: &mut C,
    text: &[u8],
) -> Result<Value, EscapeError<C::Error>> {
    let charset = ctx.blog_charset().map_err(EscapeError::Context)?;
    let charset = Charset::resolve(&charset_bytes(&charset)?)?;
    let safe = htmlspecialchars(text, Quotes::from_value(&Value::Int(3)), charset, true);
    Ok(apply_filters(
        ctx,
        "esc_textarea",
        Value::String(safe),
        &[Value::String(text.to_vec())],
    ))
}

/// formatting.php::format_to_edit: runs the `format_to_edit` filter and,
/// unless `rich_text` is true, passes the result through `esc_textarea`.
pub fn format_to_edit<C: EscapeContext>(
    ctx: &mut C,
    content: &[u8],
    rich_text: bool,
) -> Result<Value, EscapeError<C::Error>> {
    let content = apply_filters(ctx, "format_to_edit", Value::String(content.to_vec()), &[]);
    if !rich_text {
        let bytes = crate::text::bytes(&content)?;
        return esc_textarea(ctx, &bytes);
    }
    Ok(content)
}

/// `htmlspecialchars( $text, ENT_NOQUOTES, get_option( 'blog_charset' ) )`.
pub fn htmlspecialchars_noquotes_blog<C: EscapeContext>(
    ctx: &mut C,
    text: &[u8],
) -> Result<Vec<u8>, EscapeError<C::Error>> {
    let charset = ctx.blog_charset().map_err(EscapeError::Context)?;
    let charset = Charset::resolve(&charset_bytes(&charset)?)?;
    Ok(htmlspecialchars(
        text,
        Quotes::from_value(&Value::Int(0)),
        charset,
        true,
    ))
}

/// formatting.php::format_for_editor: escapes with `htmlspecialchars(..., ENT_NOQUOTES,
/// get_option('blog_charset'))` when truthy, then runs `format_for_editor`.
pub fn format_for_editor<C: EscapeContext>(
    ctx: &mut C,
    text: &[u8],
    default_editor: Option<&[u8]>,
) -> Result<Value, EscapeError<C::Error>> {
    let out = if !text.is_empty() && text != b"0" {
        let charset = ctx.blog_charset().map_err(EscapeError::Context)?;
        let charset = Charset::resolve(&charset_bytes(&charset)?)?;
        htmlspecialchars(text, Quotes::from_value(&Value::Int(0)), charset, true)
    } else {
        text.to_vec()
    };
    let editor = match default_editor {
        Some(e) => Value::String(e.to_vec()),
        None => Value::Null,
    };
    Ok(apply_filters(
        ctx,
        "format_for_editor",
        Value::String(out),
        &[editor],
    ))
}

/// The esc_xml pattern, `{$cdata_regex}` interpolated as in the PHP heredoc.
const ESC_XML: &[u8] = br"/
	(?=.*?\<\!\[CDATA\[.*?\]\]\>)                 # lookahead that will match anything followed by a CDATA Section
	(?<non_cdata_followed_by_cdata>(.*?)) # the 'anything' matched by the lookahead
	(?<cdata>(\<\!\[CDATA\[.*?\]\]\>))            # the CDATA Section matched by the lookahead

|	                                      # alternative

	(?<non_cdata>(.*))                    # non-CDATA Section
/sx";

/// formatting.php::esc_xml: invalid UTF-8 cleared, CDATA sections kept as
/// they are, the rest through _wp_specialchars( ..., ENT_XML1 ), then the
/// esc_xml filter with the original text. A PCRE failure yields '' as PHP's
/// `(string) null`.
pub fn esc_xml<C: EscapeContext>(ctx: &mut C, text: &[u8]) -> Result<Value, EscapeError<C::Error>> {
    let safe = utf8::wp_check_invalid_utf8(ctx, text, false).map_err(EscapeError::Context)?;
    let mut failure = None;
    let replaced = wprs_php::pcre::preg_replace_callback(ESC_XML, &safe, None, |s, g, out| {
        let part = |n: usize| g.get(n).copied().flatten().map(|(a, b)| &s[a..b]);
        let (text, cdata) = match part(5) {
            // isset( $matches['non_cdata'] ): PHP drops unset trailing groups.
            Some(non_cdata) => (non_cdata, &b""[..]),
            None => (part(1).unwrap_or_default(), part(3).unwrap_or_default()),
        };
        match specialchars(ctx, text, &Value::Int(16), &Value::Bool(false), false) {
            Ok(escaped) => out.extend_from_slice(&escaped),
            Err(error) => failure = failure.take().or(Some(error)),
        }
        out.extend_from_slice(cdata);
    });
    if let Some(error) = failure {
        return Err(error);
    }
    let safe = replaced.map(|(out, _)| out).unwrap_or_default();
    Ok(apply_filters(
        ctx,
        "esc_xml",
        Value::String(safe),
        &[Value::String(text.to_vec())],
    ))
}

/// formatting.php::esc_js: invalid UTF-8 cleared, `_wp_specialchars( ...,
/// ENT_COMPAT )`, stripslashes, every `&#39;`/`&#x27;` form back to a quote,
/// carriage returns dropped, addslashes and newlines written as `\n`, then the
/// js_escape filter with the original text.
pub fn esc_js<C: EscapeContext>(ctx: &mut C, text: &[u8]) -> Result<Value, EscapeError<C::Error>> {
    let safe = utf8::wp_check_invalid_utf8(ctx, text, false).map_err(EscapeError::Context)?;
    let safe = specialchars(ctx, &safe, &Value::Int(2), &Value::Bool(false), false)?;
    let safe = js_single_quotes(&crate::comment::stripslashes(&safe));
    let safe: Vec<u8> = safe.into_iter().filter(|b| *b != b'\r').collect();
    let mut out = Vec::with_capacity(safe.len());
    for byte in crate::comment::addslashes(&safe) {
        if byte == b'\n' {
            out.extend(b"\\n");
        } else {
            out.push(byte);
        }
    }
    Ok(apply_filters(
        ctx,
        "js_escape",
        Value::String(out),
        &[Value::String(text.to_vec())],
    ))
}

/// `preg_replace( '/&#(x)?0*(?(1)27|39);?/i', "'", $text )`.
fn js_single_quotes(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(b"&#") {
            let mut j = i + 2;
            let hex = text.get(j).is_some_and(|b| b.eq_ignore_ascii_case(&b'x'));
            if hex {
                j += 1;
            }
            while text.get(j) == Some(&b'0') {
                j += 1;
            }
            let digits: &[u8] = if hex { b"27" } else { b"39" };
            if text[j..].starts_with(digits) {
                j += 2;
                if text.get(j) == Some(&b';') {
                    j += 1;
                }
                out.push(b'\'');
                i = j;
                continue;
            }
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

/// mysqli_real_escape_string semantics for utf8mb4/utf8 connections:
/// NUL, LF, CR, backslash, quotes, and Ctrl-Z are backslash-escaped.
fn mysqli_escape_bytes(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for &byte in value {
        match byte {
            0 => out.extend_from_slice(b"\\0"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\'' => out.extend_from_slice(b"\\'"),
            b'"' => out.extend_from_slice(b"\\\""),
            0x1a => out.extend_from_slice(b"\\Z"),
            byte => out.push(byte),
        }
    }
    out
}

/// formatting.php::esc_sql / wpdb::_escape: recursively escapes arrays and
/// escapes scalar values using mysqli_real_escape_string semantics (non-scalar
/// values become `""`).
pub fn esc_sql(data: &Value) -> Value {
    match data {
        Value::Array(arr) => {
            let mut out = wprs_php::PhpArray::new();
            for (k, v) in arr.iter() {
                out.insert(k.clone(), esc_sql(v));
            }
            Value::Array(out)
        }
        Value::String(s) => Value::String(mysqli_escape_bytes(s)),
        Value::Int(n) => Value::String(mysqli_escape_bytes(n.to_string().as_bytes())),
        Value::Float(f) => {
            let s = encode_stored(&Value::Float(*f)).unwrap_or_default();
            Value::String(mysqli_escape_bytes(&s))
        }
        Value::Bool(true) => Value::String(b"1".to_vec()),
        Value::Bool(false) | Value::Null | Value::Object { .. } => Value::String(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wprs_hooks::Hooks;
    struct Context {
        tables: EntityTables,
        hooks: Hooks<Self>,
        cached: Option<bool>,
        reads: usize,
        fail: bool,
        charset: Value,
    }
    impl HookContext for Context {
        fn hooks(&mut self) -> &mut Hooks<Self> {
            &mut self.hooks
        }
    }
    impl Utf8Context for Context {
        type Error = std::io::Error;
        fn cached_utf8_charset(&mut self) -> &mut Option<bool> {
            &mut self.cached
        }
        fn blog_charset(&mut self) -> Result<Value, Self::Error> {
            self.reads += 1;
            if self.fail {
                Err(std::io::Error::other("option read failed"))
            } else {
                Ok(self.charset.clone())
            }
        }
    }
    impl EscapeContext for Context {
        fn entity_tables(&self) -> &EntityTables {
            &self.tables
        }
    }
    fn context(charset: &[u8]) -> Context {
        Context {
            tables: EntityTables::default(),
            hooks: Hooks::default(),
            cached: None,
            reads: 0,
            fail: false,
            charset: Value::String(charset.to_vec()),
        }
    }
    #[test]
    fn failed_lookup_is_not_cached_and_early_return_does_not_lookup() {
        let mut ctx = context(b"UTF-8");
        ctx.fail = true;
        assert_eq!(
            specialchars(
                &mut ctx,
                b"plain\xff",
                &Value::Int(3),
                &Value::Bool(false),
                false
            )
            .unwrap(),
            b"plain\xff"
        );
        assert_eq!(ctx.reads, 0);
        assert!(matches!(
            esc_html(&mut ctx, b"<"),
            Err(EscapeError::Context(_))
        ));
        assert_eq!(ctx.cached, None);
        assert_eq!(ctx.hooks.did_filter("esc_html"), 0);
        ctx.fail = false;
        assert_eq!(
            esc_html(&mut ctx, b"<").unwrap(),
            Value::String(b"&lt;".to_vec())
        );
        assert_eq!(ctx.cached, Some(true));
    }
    #[test]
    fn unsupported_charset_diagnostic_is_explicit_before_output_filter() {
        let mut ctx = context(b"utf8mb4");
        assert!(matches!(
            esc_html(&mut ctx, b"<"),
            Err(EscapeError::Unsupported(_))
        ));
        assert_eq!(ctx.hooks.did_filter("esc_html"), 0);
        assert_eq!(
            specialchars(
                &mut ctx,
                b"plain",
                &Value::Int(3),
                &Value::String(b"unknown".to_vec()),
                false
            )
            .unwrap(),
            b"plain"
        );
    }
}
