//! The pure parts of wp-includes/class-wpdb.php (7.1.4): prepare(), the
//! escaping helpers, identifiers, esc_like(), get_table_from_query() and
//! check_ascii(). The placeholder escape that prepare() and _real_escape()
//! add is removed again before a query runs (the `query` filter), so these
//! functions return the query with `%` as is.
use crate::pcre::{SplitFlags, preg_match, preg_replace, preg_split};
use crate::sprintf::{SprintfError, vsprintf};
use crate::value::{Key, PhpArray, Value};

fn is_scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
    )
}

/// mysqli_real_escape_string() for a utf8mb4 connection.
pub fn mysqli_real_escape(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        match b {
            0 => out.extend_from_slice(b"\\0"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\'' => out.extend_from_slice(b"\\'"),
            b'"' => out.extend_from_slice(b"\\\""),
            0x1a => out.extend_from_slice(b"\\Z"),
            _ => out.push(b),
        }
    }
    out
}

/// addslashes()
pub fn addslashes(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for &b in data {
        match b {
            0 => out.extend_from_slice(b"\\0"),
            b'\'' | b'"' | b'\\' => {
                out.push(b'\\');
                out.push(b);
            }
            _ => out.push(b),
        }
    }
    out
}

/// wpdb::_real_escape( $data ) on a connected wpdb.
pub fn real_escape(data: &Value) -> Vec<u8> {
    if !is_scalar(data) {
        return Vec::new();
    }
    mysqli_real_escape(&data.to_string_bytes())
}

/// wpdb::_escape( $data )
pub fn escape_deep(data: &Value) -> Value {
    match data {
        Value::Array(array) => {
            let mut out = PhpArray::new();
            for (k, v) in array.iter() {
                let escaped = match v {
                    Value::Array(_) => escape_deep(v),
                    other => Value::String(real_escape(other)),
                };
                out.insert(k.clone(), escaped);
            }
            Value::Array(out)
        }
        other => Value::String(real_escape(other)),
    }
}

/// wpdb::_weak_escape( $data ): addslashes() of the string form.
pub fn weak_escape(data: &Value) -> Vec<u8> {
    addslashes(&data.to_string_bytes())
}

/// wpdb::escape( $data ) (deprecated): addslashes() all the way down.
pub fn escape_weak_deep(data: &Value) -> Value {
    match data {
        Value::Array(array) => {
            let mut out = PhpArray::new();
            for (k, v) in array.iter() {
                let escaped = match v {
                    Value::Array(_) => escape_weak_deep(v),
                    other => Value::String(weak_escape(other)),
                };
                out.insert(k.clone(), escaped);
            }
            Value::Array(out)
        }
        other => Value::String(weak_escape(other)),
    }
}

/// wpdb::escape_by_ref( &$data )
pub fn escape_by_ref(data: &Value) -> Value {
    if matches!(data, Value::Float(_)) {
        data.clone()
    } else {
        Value::String(real_escape(data))
    }
}

/// wpdb::esc_like( $text ): addcslashes( $text, '_%\\' ).
pub fn esc_like(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &b in text {
        if matches!(b, b'_' | b'%' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

fn escape_identifier_value(identifier: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(identifier.len());
    for &b in identifier {
        out.push(b);
        if b == b'`' {
            out.push(b'`');
        }
    }
    out
}

/// wpdb::quote_identifier( $identifier )
pub fn quote_identifier(identifier: &[u8]) -> Vec<u8> {
    [b"`".as_slice(), &escape_identifier_value(identifier), b"`"].concat()
}

fn replace(haystack: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(haystack.len());
    let mut at = 0;
    while at < haystack.len() {
        if haystack[at..].starts_with(from) {
            out.extend_from_slice(to);
            at += from.len();
        } else {
            out.push(haystack[at]);
            at += 1;
        }
    }
    out
}

/// `(int) substr( $text, ... )`: PHP's integer prefix of a string.
fn int_prefix(text: &[u8]) -> i64 {
    Value::String(text.to_vec()).to_int()
}

/// Why prepare() could not return a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareError {
    /// vsprintf() threw ArgumentCountError.
    ArgumentCount,
    /// vsprintf() threw ValueError.
    Value(String),
    /// A pattern failed to compile or match.
    Pcre(String),
}

/// Stands in for wpdb::placeholder_escape(): `{` + 64 hex digits + `}`, the
/// same length, made of bytes a prepared query cannot otherwise contain.
const PLACEHOLDER: &[u8] = b"{\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08\x01\x02\x03\x04\x05\x06\x07\x08}";

const ALLOWED_FORMAT: &str = r"(?:[1-9][0-9]*[$])?[-+0-9]*(?: |0|'.)?[-+0-9]*(?:\.[0-9]+)?";

/// wpdb::prepare( $query, ...$args ). `args` are the arguments as passed
/// (one array argument is unpacked as PHP does). `None` is a null return.
pub fn prepare(
    query: Option<&[u8]>,
    args: &[Value],
    allow_unsafe_unquoted_parameters: bool,
) -> Result<Option<Vec<u8>>, PrepareError> {
    let Some(query) = query else {
        return Ok(None);
    };
    let pcre = |e: crate::pcre::PcreError| PrepareError::Pcre(e.to_string());
    let query = replace(query, b"'%s'", b"%s");
    let query = replace(&query, b"\"%s\"", b"%s");
    let escape_pattern = format!("/%(?:%|$|(?!({ALLOWED_FORMAT})?[sdfFi]))/");
    let (query, _) =
        preg_replace(escape_pattern.as_bytes(), b"%%\\1", &query, None).map_err(pcre)?;
    let split_pattern = format!("/(^|[^%]|(?:%%)+)(%(?:{ALLOWED_FORMAT})?[sdfFi])/");
    let split = preg_split(
        split_pattern.as_bytes(),
        &query,
        SplitFlags {
            no_empty: false,
            delim_capture: true,
            limit: None,
        },
    )
    .map_err(pcre)?;
    let split_count = split.len();
    let mut placeholder_count = ((split_count as i64) - 1) / 3;

    // func_get_args() after $query, unpacking one array argument.
    let passed_as_array = args.len() == 1 && matches!(args[0], Value::Array(_));
    let args: Vec<(Key, Value)> = if passed_as_array {
        match &args[0] {
            Value::Array(a) => a.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            _ => unreachable!(),
        }
    } else {
        args.iter()
            .enumerate()
            .map(|(i, v)| (Key::Int(i as i64), v.clone()))
            .collect()
    };

    let mut new_query: Vec<u8> = Vec::new();
    let mut key = 2usize;
    let mut arg_id: i64 = 0;
    let mut arg_identifiers: Vec<i64> = Vec::new();
    let mut arg_strings: Vec<i64> = Vec::new();
    let argnum_of = |format: &[u8], arg_id: i64| -> i64 {
        match format.iter().position(|b| *b == b'$') {
            Some(pos) => int_prefix(&format[..pos]) - 1,
            None => arg_id,
        }
    };
    while key < split_count {
        let raw = &split[key];
        let format = raw[1..raw.len() - 1].to_vec();
        let mut kind = raw[raw.len() - 1];
        let mut placeholder = raw.clone();
        let previous_ends_with_percent = split[key - 1].last() == Some(&b'%');
        if kind == b'f' && allow_unsafe_unquoted_parameters && previous_ends_with_percent {
            let s = [split[key - 2].as_slice(), &split[key - 1]].concat();
            let l = s.len();
            let mut k = 1usize;
            while k <= l && s[l - k] == b'%' {
                k += 1;
            }
            placeholder = [
                b"%".as_slice(),
                if k % 2 == 1 { b"%" } else { b"" },
                &format,
                &[kind],
            ]
            .concat();
            placeholder_count -= 1;
        } else {
            if kind == b'f' {
                kind = b'F';
                placeholder = [b"%".as_slice(), &format, &[kind]].concat();
            }
            if kind == b'i' {
                placeholder = [b"`%".as_slice(), &format, b"s`"].concat();
                arg_identifiers.push(argnum_of(&format, arg_id));
            } else if kind != b'd' && kind != b'F' {
                arg_strings.push(argnum_of(&format, arg_id));
                if !allow_unsafe_unquoted_parameters
                    || (format.is_empty() && !previous_ends_with_percent)
                {
                    placeholder = [b"'%".as_slice(), &format, b"s'"].concat();
                }
            }
        }
        new_query.extend_from_slice(&split[key - 2]);
        new_query.extend_from_slice(&split[key - 1]);
        new_query.extend_from_slice(&placeholder);
        key += 3;
        arg_id += 1;
    }
    new_query.extend_from_slice(&split[key - 2]);
    let query = new_query;

    if arg_identifiers.iter().any(|i| arg_strings.contains(i)) {
        return Ok(None);
    }

    let args_count = args.len() as i64;
    if args_count != placeholder_count {
        if placeholder_count == 1 && passed_as_array {
            return Ok(None);
        }
        if args_count < placeholder_count {
            let mut max_numbered = 0i64;
            let mut i = 2;
            while i < split_count {
                let argnum = int_prefix(&split[i][1..]);
                if max_numbered < argnum {
                    max_numbered = argnum;
                }
                i += 3;
            }
            if max_numbered == 0 || args_count < max_numbered {
                return Ok(Some(Vec::new()));
            }
        }
    }

    let mut escaped: Vec<Value> = Vec::with_capacity(args.len());
    for (k, value) in &args {
        let is_identifier = matches!(k, Key::Int(n) if arg_identifiers.contains(n));
        if is_identifier {
            escaped.push(Value::String(escape_identifier_value(
                &value.to_string_bytes(),
            )));
        } else if matches!(value, Value::Int(_) | Value::Float(_)) {
            escaped.push(value.clone());
        } else {
            let value = if !is_scalar(value) && *value != Value::Null {
                Value::String(Vec::new())
            } else {
                value.clone()
            };
            // _real_escape() adds the placeholder escape before vsprintf()
            // pads: every `%` counts as the 66-byte placeholder there.
            escaped.push(Value::String(replace(
                &real_escape(&value),
                b"%",
                PLACEHOLDER,
            )));
        }
    }
    match vsprintf(&query, &escaped) {
        Ok(out) => Ok(Some(replace(&out, PLACEHOLDER, b"%"))),
        // vsprintf() reports a short argument array as a ValueError.
        Err(SprintfError::TooFewArguments) => Err(PrepareError::Value("too few arguments".into())),
        Err(SprintfError::Format(e)) => Err(PrepareError::Value(e)),
    }
}

fn php_rtrim<'a>(text: &'a [u8], chars: &[u8]) -> &'a [u8] {
    let end = text
        .iter()
        .rposition(|b| !chars.contains(b))
        .map_or(0, |p| p + 1);
    &text[..end]
}

fn php_ltrim<'a>(text: &'a [u8], chars: &[u8]) -> &'a [u8] {
    let start = text
        .iter()
        .position(|b| !chars.contains(b))
        .unwrap_or(text.len());
    &text[start..]
}

/// wpdb::get_table_from_query( $query ): the table name, or None (false).
pub fn get_table_from_query(query: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let e = |e: crate::pcre::PcreError| e.to_string();
    let query = php_rtrim(query, b";/-#");
    let query = php_ltrim(query, b"\r\n\t (");
    let (query, _) =
        preg_replace(br"/\((?!\s*select)[^(]*?\)/is", b"()", query, None).map_err(e)?;
    let (query, _) =
        preg_replace(br"/^SET STATEMENT.+?\sFOR\s+/is", b"", &query, None).map_err(e)?;
    let group = |groups: &crate::pcre::Groups, n: usize| -> Vec<u8> {
        groups
            .get(n)
            .copied()
            .flatten()
            .map_or(Vec::new(), |(s, t)| query[s..t].to_vec())
    };
    let first = concat!(
        r"/^\s*(?:",
        r"SELECT.*?\s+FROM",
        r"|INSERT(?:\s+LOW_PRIORITY|\s+DELAYED|\s+HIGH_PRIORITY)?(?:\s+IGNORE)?(?:\s+INTO)?",
        r"|REPLACE(?:\s+LOW_PRIORITY|\s+DELAYED)?(?:\s+INTO)?",
        r"|UPDATE(?:\s+LOW_PRIORITY)?(?:\s+IGNORE)?",
        r"|DELETE(?:\s+LOW_PRIORITY|\s+QUICK|\s+IGNORE)*(?:.+?FROM)?",
        r")\s+((?:[0-9a-zA-Z$_.`-]|[\xC2-\xDF][\x80-\xBF])+)/is"
    );
    if let Some(groups) = preg_match(first.as_bytes(), &query).map_err(e)? {
        return Ok(Some(replace(&group(&groups, 1), b"`", b"")));
    }
    let status = r#"/^\s*SHOW\s+(?:TABLE\s+STATUS|(?:FULL\s+)?TABLES).+WHERE\s+Name\s*=\s*("|')((?:[0-9a-zA-Z$_.-]|[\xC2-\xDF][\x80-\xBF])+)\1/is"#;
    if let Some(groups) = preg_match(status.as_bytes(), &query).map_err(e)? {
        return Ok(Some(group(&groups, 2)));
    }
    let like = r#"/^\s*SHOW\s+(?:TABLE\s+STATUS|(?:FULL\s+)?TABLES)\s+(?:WHERE\s+Name\s+)?LIKE\s*("|')((?:[\\0-9a-zA-Z$_.-]|[\xC2-\xDF][\x80-\xBF])+)%?\1/is"#;
    if let Some(groups) = preg_match(like.as_bytes(), &query).map_err(e)? {
        return Ok(Some(replace(&group(&groups, 2), b"\\_", b"_")));
    }
    let last = concat!(
        r"/^\s*(?:",
        r"(?:EXPLAIN\s+(?:EXTENDED\s+)?)?SELECT.*?\s+FROM",
        r"|DESCRIBE|DESC|EXPLAIN|HANDLER",
        r"|(?:LOCK|UNLOCK)\s+TABLE(?:S)?",
        r"|(?:RENAME|OPTIMIZE|BACKUP|RESTORE|CHECK|CHECKSUM|ANALYZE|REPAIR).*\s+TABLE",
        r"|TRUNCATE(?:\s+TABLE)?",
        r"|CREATE(?:\s+TEMPORARY)?\s+TABLE(?:\s+IF\s+NOT\s+EXISTS)?",
        r"|ALTER(?:\s+IGNORE)?\s+TABLE",
        r"|DROP\s+TABLE(?:\s+IF\s+EXISTS)?",
        r"|CREATE(?:\s+\w+)?\s+INDEX.*\s+ON",
        r"|DROP\s+INDEX.*\s+ON",
        r"|LOAD\s+DATA.*INFILE.*INTO\s+TABLE",
        r"|(?:GRANT|REVOKE).*ON\s+TABLE",
        r"|SHOW\s+(?:.*FROM|.*TABLE)",
        r")\s+\(*\s*((?:[0-9a-zA-Z$_.`-]|[\xC2-\xDF][\x80-\xBF])+)\s*\)*/is"
    );
    if let Some(groups) = preg_match(last.as_bytes(), &query).map_err(e)? {
        return Ok(Some(replace(&group(&groups, 1), b"`", b"")));
    }
    Ok(None)
}

/// wpdb::check_ascii( $input_string ): mb_check_encoding( $s, 'ASCII' ).
pub fn check_ascii(input: &[u8]) -> bool {
    input.iter().all(|b| *b < 0x80)
}
