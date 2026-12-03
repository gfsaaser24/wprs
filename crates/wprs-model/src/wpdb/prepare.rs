//! `wpdb::prepare()` (wp-includes/class-wpdb.php) with the placeholder
//! parsing, the identifier and value escaping and a `vsprintf()` that covers
//! the `%s`, `%d` and `%F` conversions the prepared query can contain.

use wprs_hooks::{HookContext, doing_it_wrong};
use wprs_php::{
    Value,
    pcre::{SplitFlags, preg_replace, preg_split},
};

const ALLOWED_FORMAT: &str = r#"(?:[1-9][0-9]*[$])?[-+0-9]*(?: |0|\'.)?[-+0-9]*(?:\.[0-9]+)?"#;

/// `str_replace( $search, $replace, $subject )` for byte strings.
fn str_replace(subject: &[u8], search: &[u8], replace: &[u8]) -> Vec<u8> {
    if search.is_empty() {
        return subject.to_vec();
    }
    let mut out = Vec::with_capacity(subject.len());
    let mut at = 0;
    while at < subject.len() {
        if subject[at..].starts_with(search) {
            out.extend_from_slice(replace);
            at += search.len();
        } else {
            out.push(subject[at]);
            at += 1;
        }
    }
    out
}

/// mysqli_real_escape_string for the utf8 connection charsets.
fn real_escape(value: &[u8]) -> Vec<u8> {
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

/// `(int) substr( $format, 0, strpos( $format, '$' ) ) - 1` or `$arg_id`.
fn arg_position(format: &[u8], arg_id: usize) -> i64 {
    match format.iter().position(|b| *b == b'$') {
        Some(at) => {
            let digits: Vec<u8> = format[..at]
                .iter()
                .copied()
                .take_while(u8::is_ascii_digit)
                .collect();
            Value::String(digits).to_int() - 1
        }
        None => arg_id as i64,
    }
}

/// One parsed `%` conversion of the final format.
struct Spec {
    argnum: Option<usize>,
    left: bool,
    plus: bool,
    pad: u8,
    width: usize,
    precision: Option<usize>,
    kind: u8,
}

fn parse_spec(format: &[u8], at: &mut usize) -> Result<Spec, &'static str> {
    let mut i = *at;
    let mut spec = Spec {
        argnum: None,
        left: false,
        plus: false,
        pad: b' ',
        width: 0,
        precision: None,
        kind: 0,
    };
    let digits_end = |from: usize| {
        let mut j = from;
        while j < format.len() && format[j].is_ascii_digit() {
            j += 1;
        }
        j
    };
    let end = digits_end(i);
    if end > i && format.get(end) == Some(&b'$') {
        let number: usize = std::str::from_utf8(&format[i..end])
            .map_err(|_| "argnum")?
            .parse()
            .map_err(|_| "argnum")?;
        if number == 0 {
            return Err("argnum zero");
        }
        spec.argnum = Some(number - 1);
        i = end + 1;
    }
    loop {
        match format.get(i) {
            Some(b'-') => spec.left = true,
            Some(b'+') => spec.plus = true,
            Some(b'0') => spec.pad = b'0',
            Some(b' ') => spec.pad = b' ',
            Some(b'\'') => {
                i += 1;
                spec.pad = *format.get(i).ok_or("custom padding")?;
            }
            _ => break,
        }
        i += 1;
    }
    let end = digits_end(i);
    if end > i {
        spec.width = std::str::from_utf8(&format[i..end])
            .map_err(|_| "width")?
            .parse()
            .map_err(|_| "width")?;
        i = end;
    }
    if format.get(i) == Some(&b'.') {
        i += 1;
        let end = digits_end(i);
        spec.precision = Some(if end > i {
            std::str::from_utf8(&format[i..end])
                .map_err(|_| "precision")?
                .parse()
                .map_err(|_| "precision")?
        } else {
            0
        });
        i = end;
    }
    spec.kind = *format.get(i).ok_or("missing conversion")?;
    if !matches!(spec.kind, b's' | b'd' | b'F') {
        return Err("conversion");
    }
    *at = i + 1;
    Ok(spec)
}

/// `php_sprintf_appendstring()`.
fn append_string(
    out: &mut Vec<u8>,
    text: &[u8],
    spec: &Spec,
    max_width: Option<usize>,
    negative: bool,
    always_sign: bool,
) {
    let mut text = text;
    let mut copy_len = max_width.map_or(text.len(), |m| m.min(text.len()));
    let npad = spec.width.saturating_sub(copy_len);
    let mut npad = npad;
    if !spec.left {
        if (negative || always_sign) && spec.pad == b'0' && !text.is_empty() {
            out.push(text[0]);
            text = &text[1..];
            copy_len = copy_len.saturating_sub(1);
        }
        while npad > 0 {
            out.push(spec.pad);
            npad -= 1;
        }
    }
    out.extend_from_slice(&text[..copy_len.min(text.len())]);
    if spec.left {
        while npad > 0 {
            out.push(spec.pad);
            npad -= 1;
        }
    }
}

/// `vsprintf( $format, $args )` for `%s`, `%d` and `%F` conversions.
pub fn vsprintf(format: &[u8], args: &[Value]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut current = 0usize;
    while at < format.len() {
        let byte = format[at];
        if byte != b'%' {
            out.push(byte);
            at += 1;
            continue;
        }
        at += 1;
        if format.get(at) == Some(&b'%') {
            out.push(b'%');
            at += 1;
            continue;
        }
        let spec = parse_spec(format, &mut at)?;
        let index = match spec.argnum {
            Some(n) => n,
            None => {
                let n = current;
                current += 1;
                n
            }
        };
        let arg = args.get(index).ok_or("too few arguments")?;
        match spec.kind {
            b's' => {
                append_string(
                    &mut out,
                    &arg.to_string_bytes(),
                    &spec,
                    spec.precision,
                    false,
                    false,
                );
            }
            b'd' => {
                let number = arg.to_int();
                let mut text = number.to_string().into_bytes();
                if number >= 0 && spec.plus {
                    text.insert(0, b'+');
                }
                append_string(&mut out, &text, &spec, None, number < 0, spec.plus);
            }
            _ => {
                let number = arg.to_float();
                if !number.is_finite() {
                    return Err("non-finite float");
                }
                let precision = spec.precision.unwrap_or(6);
                let mut text = format!("{:.*}", precision, number.abs()).into_bytes();
                let negative = number.is_sign_negative() && number != 0.0
                    || (number == 0.0 && number.is_sign_negative());
                if negative {
                    text.insert(0, b'-');
                } else if spec.plus {
                    text.insert(0, b'+');
                }
                append_string(&mut out, &text, &spec, None, negative, spec.plus);
            }
        }
    }
    Ok(out)
}

/// The result of `wpdb::prepare()`: `None` is PHP `null`.
pub fn prepare<C: HookContext>(
    ctx: &mut C,
    query: Option<&[u8]>,
    args: &[Value],
    placeholder: &[u8],
) -> Result<Option<Vec<u8>>, &'static str> {
    let Some(query) = query else {
        return Ok(None);
    };
    if !query.contains(&b'%') {
        doing_it_wrong(
            ctx,
            b"wpdb::prepare",
            b"The query argument of wpdb::prepare() must have a placeholder.",
            b"3.9.0",
            false,
        );
    }
    let query = str_replace(query, b"'%s'", b"%s");
    let query = str_replace(&query, b"\"%s\"", b"%s");
    let normalise = format!("/%(?:%|$|(?!({ALLOWED_FORMAT})?[sdfFi]))/");
    let query = preg_replace(normalise.as_bytes(), b"%%\\1", &query, None)
        .map_err(|_| "pcre")?
        .0;
    let split_pattern = format!("/(^|[^%]|(?:%%)+)(%(?:{ALLOWED_FORMAT})?[sdfFi])/");
    let split = preg_split(
        split_pattern.as_bytes(),
        &query,
        SplitFlags {
            delim_capture: true,
            ..SplitFlags::default()
        },
    )
    .map_err(|_| "pcre")?;
    let count = split.len();
    let mut placeholder_count = (count as i64 - 1) / 3;

    let passed_as_array = args.len() == 1 && matches!(args[0], Value::Array(_));
    let list: Vec<Value> = match args.first() {
        Some(Value::Array(inner)) if passed_as_array => {
            inner.iter().map(|(_, v)| v.clone()).collect()
        }
        _ => args.to_vec(),
    };

    let mut new_query = Vec::new();
    let mut key = 2;
    let mut arg_id = 0usize;
    let mut arg_identifiers: Vec<i64> = Vec::new();
    let mut arg_strings: Vec<i64> = Vec::new();
    while key < count {
        let mut placeholder_text = split[key].clone();
        let format = split[key][1..split[key].len() - 1].to_vec();
        let mut kind = split[key][split[key].len() - 1];
        let before_ends_with_percent = split[key - 1].last() == Some(&b'%');
        // `allow_unsafe_unquoted_parameters` is true in core.
        if kind == b'f' && before_ends_with_percent {
            let glue: Vec<u8> = [split[key - 2].as_slice(), split[key - 1].as_slice()].concat();
            let mut k = 1usize;
            while k <= glue.len() && glue[glue.len() - k] == b'%' {
                k += 1;
            }
            placeholder_text = [
                &b"%"[..],
                if k % 2 == 1 { b"%" } else { b"" },
                &format,
                &[kind][..],
            ]
            .concat();
            placeholder_count -= 1;
        } else {
            if kind == b'f' {
                kind = b'F';
                placeholder_text = [&b"%"[..], &format, &[kind][..]].concat();
            }
            if kind == b'i' {
                placeholder_text = [&b"`%"[..], &format, &b"s`"[..]].concat();
                arg_identifiers.push(arg_position(&format, arg_id));
            } else if kind != b'd' && kind != b'F' {
                arg_strings.push(arg_position(&format, arg_id));
                if format.is_empty() && !before_ends_with_percent {
                    placeholder_text = [&b"'%"[..], &format, &b"s'"[..]].concat();
                }
            }
        }
        new_query.extend_from_slice(&split[key - 2]);
        new_query.extend_from_slice(&split[key - 1]);
        new_query.extend_from_slice(&placeholder_text);
        key += 3;
        arg_id += 1;
    }
    new_query.extend_from_slice(&split[key - 2]);
    let query = new_query;

    let dual_use: Vec<i64> = arg_identifiers
        .iter()
        .copied()
        .filter(|id| arg_strings.contains(id))
        .collect();
    if !dual_use.is_empty() {
        doing_it_wrong(
            ctx,
            b"wpdb::prepare",
            b"Arguments cannot be prepared as both an Identifier and Value.",
            b"6.2.0",
            false,
        );
        return Ok(None);
    }

    let args_count = list.len() as i64;
    if args_count != placeholder_count {
        if placeholder_count == 1 && passed_as_array {
            doing_it_wrong(
                ctx,
                b"wpdb::prepare",
                b"The query only expected one placeholder, but an array of multiple placeholders was sent.",
                b"4.9.0",
                false,
            );
            return Ok(None);
        }
        doing_it_wrong(
            ctx,
            b"wpdb::prepare",
            b"The query does not contain the correct number of placeholders for the number of arguments passed.",
            b"4.8.3",
            false,
        );
        if args_count < placeholder_count {
            let mut max_numbered = 0i64;
            let mut i = 2;
            while i < count {
                let digits: Vec<u8> = split[i][1..]
                    .iter()
                    .copied()
                    .take_while(u8::is_ascii_digit)
                    .collect();
                let argnum = Value::String(digits).to_int();
                if max_numbered < argnum {
                    max_numbered = argnum;
                }
                i += 3;
            }
            if max_numbered == 0 || args_count < max_numbered {
                return Ok(Some(Vec::new()));
            }
        }
        placeholder_count = args_count.min(placeholder_count);
    }
    let _ = placeholder_count;

    let mut escaped: Vec<Value> = Vec::new();
    for (i, value) in list.iter().enumerate() {
        if arg_identifiers.contains(&(i as i64)) {
            let text = value.to_string_bytes();
            let mut out = Vec::new();
            for byte in text {
                if byte == b'`' {
                    out.push(b'`');
                }
                out.push(byte);
            }
            escaped.push(Value::String(out));
        } else if matches!(value, Value::Int(_) | Value::Float(_)) {
            escaped.push(value.clone());
        } else {
            let mut value = value.clone();
            if !matches!(
                value,
                Value::Null | Value::Bool(_) | Value::String(_) | Value::Int(_) | Value::Float(_)
            ) {
                doing_it_wrong(
                    ctx,
                    b"wpdb::prepare",
                    b"Unsupported value type.",
                    b"4.8.2",
                    false,
                );
                value = Value::String(Vec::new());
            }
            // _real_escape(): a non-scalar (null) is the empty string.
            let text = match &value {
                Value::Null => Vec::new(),
                other => str_replace(&real_escape(&other.to_string_bytes()), b"%", placeholder),
            };
            escaped.push(Value::String(text));
        }
    }
    let formatted = vsprintf(&query, &escaped)?;
    Ok(Some(str_replace(&formatted, b"%", placeholder)))
}
