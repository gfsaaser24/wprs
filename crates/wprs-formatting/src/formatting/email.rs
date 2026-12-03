//! wp-includes/formatting.php::sanitize_email and is_email, byte-string APIs.
//! No RFC/IDNA normalization is substituted for WordPress's ASCII checks.
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::Value;

fn local_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~.-".contains(&byte)
}
fn domain_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-'
}
fn whitespace(byte: u8) -> bool {
    b" \t\n\r\0\x0b".contains(&byte)
}
fn trim(bytes: &[u8], extra: u8) -> &[u8] {
    // PHP's explicit trim mask omits form feed.
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && (whitespace(bytes[start]) || bytes[start] == extra) {
        start += 1;
    }
    while end > start && (whitespace(bytes[end - 1]) || bytes[end - 1] == extra) {
        end -= 1;
    }
    &bytes[start..end]
}
fn filtered<C: HookContext>(
    ctx: &mut C,
    hook: &str,
    email: &[u8],
    value: Value,
    context: Option<&str>,
) -> Value {
    apply_filters(
        ctx,
        hook,
        value,
        &[
            Value::String(email.to_vec()),
            context
                .map(|s| Value::String(s.as_bytes().to_vec()))
                .unwrap_or(Value::Null),
        ],
    )
}

/// wp-includes/formatting.php::is_email, without the deprecated argument adapter.
/// Preserve the source's first-failure context and filtered return value.
pub fn is_email<C: HookContext>(ctx: &mut C, email: &[u8]) -> Value {
    let context = if email.len() < 6 {
        Some("email_too_short")
    } else if !email[1..].contains(&b'@') {
        Some("email_no_at")
    } else {
        let at = email
            .iter()
            .position(|byte| *byte == b'@')
            .expect("at sign observed");
        let (local, domain) = (&email[..at], &email[at + 1..]);
        // PCRE's $ accepts a single final LF, including in the local part.
        let local_match = local.strip_suffix(b"\n").unwrap_or(local);
        if local_match.is_empty() || !local_match.iter().all(|byte| local_char(*byte)) {
            Some("local_invalid_chars")
        } else if domain.windows(2).any(|pair| pair == b"..") {
            Some("domain_period_sequence")
        } else if trim(domain, b'.') != domain {
            Some("domain_period_limits")
        } else {
            let subs: Vec<_> = domain.split(|byte| *byte == b'.').collect();
            if subs.len() < 2 {
                Some("domain_no_periods")
            } else {
                subs.iter().find_map(|sub| {
                    if trim(sub, b'-') != *sub {
                        Some("sub_hyphen_limits")
                    } else if sub.is_empty() || !sub.iter().all(|byte| domain_char(*byte)) {
                        Some("sub_invalid_chars")
                    } else {
                        None
                    }
                })
            }
        }
    };
    let value = if context.is_some() {
        Value::Bool(false)
    } else {
        Value::String(email.to_vec())
    };
    filtered(ctx, "is_email", email, value, context)
}

/// wp-includes/formatting.php::sanitize_email, preserving its domain cleanup
/// order and its intentionally narrower character set than general email syntax.
pub fn sanitize_email<C: HookContext>(ctx: &mut C, email: &[u8]) -> Value {
    let fail = |ctx: &mut C, context| {
        filtered(
            ctx,
            "sanitize_email",
            email,
            Value::String(Vec::new()),
            Some(context),
        )
    };
    if email.len() < 6 {
        return fail(ctx, "email_too_short");
    }
    if !email[1..].contains(&b'@') {
        return fail(ctx, "email_no_at");
    }
    let at = email
        .iter()
        .position(|byte| *byte == b'@')
        .expect("at sign observed");
    let local: Vec<_> = email[..at]
        .iter()
        .copied()
        .filter(|byte| local_char(*byte))
        .collect();
    if local.is_empty() {
        return fail(ctx, "local_invalid_chars");
    }
    let raw_domain = &email[at + 1..];
    let mut domain = Vec::new();
    let mut index = 0;
    while index < raw_domain.len() {
        if raw_domain[index] == b'.' {
            let start = index;
            while index < raw_domain.len() && raw_domain[index] == b'.' {
                index += 1;
            }
            if index - start == 1 {
                domain.push(b'.');
            }
        } else {
            domain.push(raw_domain[index]);
            index += 1;
        }
    }
    if domain.is_empty() {
        return fail(ctx, "domain_period_sequence");
    }
    let domain = trim(&domain, b'.');
    if domain.is_empty() {
        return fail(ctx, "domain_period_limits");
    }
    let subs: Vec<_> = domain.split(|byte| *byte == b'.').collect();
    if subs.len() < 2 {
        return fail(ctx, "domain_no_periods");
    }
    let valid: Vec<Vec<u8>> = subs
        .iter()
        .map(|sub| {
            trim(sub, b'-')
                .iter()
                .copied()
                .filter(|byte| domain_char(*byte))
                .collect()
        })
        .filter(|sub: &Vec<u8>| !sub.is_empty())
        .collect();
    if valid.len() < 2 {
        return fail(ctx, "domain_no_valid_subs");
    }
    let mut result = local;
    result.push(b'@');
    result.extend(valid.join(&b'.'));
    filtered(ctx, "sanitize_email", email, Value::String(result), None)
}
