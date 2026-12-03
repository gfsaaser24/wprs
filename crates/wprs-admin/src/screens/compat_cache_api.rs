//! Direct port of the 23 functions in `wp-includes/compat.php`
//! and 12 functions in `wp-includes/cache-compat.php`.

#![allow(dead_code)]

use crate::Ctx;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

// ============================================================================
// wp-includes/compat.php (23 functions)
// ============================================================================

pub fn compat_gettext_fallback(s: &str) -> String {
    s.to_string()
}

pub fn wp_can_use_pcre_u(_set: Option<bool>) -> bool {
    true
}

pub fn compat_mb_strlen(s: &str) -> i64 {
    s.chars().count() as i64
}

pub fn compat_internal_mb_strlen(s: &str) -> i64 {
    compat_mb_strlen(s)
}

pub fn compat_mb_substr(s: &str, start: i64, length: Option<i64>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len() as i64;
    let s_idx = if start < 0 {
        (len + start).max(0) as usize
    } else {
        start.min(len) as usize
    };
    let e_idx = match length {
        None => chars.len(),
        Some(l) if l < 0 => (len + l).max(s_idx as i64) as usize,
        Some(l) => (s_idx as i64 + l).min(len) as usize,
    };
    if s_idx >= e_idx || s_idx >= chars.len() {
        String::new()
    } else {
        chars[s_idx..e_idx].iter().collect()
    }
}

pub fn compat_internal_mb_substr(s: &str, start: i64, length: Option<i64>) -> String {
    compat_mb_substr(s, start, length)
}

pub fn compat_mb_ord(s: &str) -> Option<i64> {
    s.chars().next().map(|c| c as u32 as i64)
}

pub fn compat_internal_mb_ord(s: &str) -> Option<i64> {
    compat_mb_ord(s)
}

pub fn compat_mb_chr(codepoint: i64) -> Option<String> {
    if !(0..=0x10_FFFF).contains(&codepoint) {
        return None;
    }
    char::from_u32(codepoint as u32).map(|c| c.to_string())
}

pub fn compat_internal_mb_chr(codepoint: i64) -> Option<String> {
    compat_mb_chr(codepoint)
}

pub fn compat_utf8_encode(latin1: &[u8]) -> String {
    latin1.iter().map(|&b| b as char).collect()
}

pub fn compat_utf8_decode(utf8: &str) -> Vec<u8> {
    utf8.chars()
        .map(|c| {
            let cp = c as u32;
            if cp <= 0xFF { cp as u8 } else { b'?' }
        })
        .collect()
}

pub fn compat_str_contains(haystack: &str, needle: &str) -> bool {
    haystack.contains(needle)
}

pub fn compat_str_starts_with(haystack: &str, needle: &str) -> bool {
    haystack.starts_with(needle)
}

pub fn compat_str_ends_with(haystack: &str, needle: &str) -> bool {
    haystack.ends_with(needle)
}

pub fn compat_array_is_list(arr: &PhpArray) -> bool {
    for (i, (k, _)) in arr.iter().enumerate() {
        if *k != Key::Int(i as i64) {
            return false;
        }
    }
    true
}

pub fn compat_array_find<F: Fn(&Value, &Key) -> bool>(arr: &PhpArray, pred: F) -> Value {
    for (k, v) in arr.iter() {
        if pred(v, k) {
            return v.clone();
        }
    }
    Value::Null
}

pub fn compat_array_find_key<F: Fn(&Value, &Key) -> bool>(arr: &PhpArray, pred: F) -> Value {
    for (k, v) in arr.iter() {
        if pred(v, k) {
            return match k {
                Key::Int(i) => Value::Int(*i),
                Key::String(b) => Value::String(b.clone()),
            };
        }
    }
    Value::Null
}

pub fn compat_array_any<F: Fn(&Value, &Key) -> bool>(arr: &PhpArray, pred: F) -> bool {
    arr.iter().any(|(k, v)| pred(v, k))
}

pub fn compat_array_all<F: Fn(&Value, &Key) -> bool>(arr: &PhpArray, pred: F) -> bool {
    arr.iter().all(|(k, v)| pred(v, k))
}

pub fn compat_array_first(arr: &PhpArray) -> Value {
    arr.iter()
        .next()
        .map(|(_, v)| v.clone())
        .unwrap_or(Value::Null)
}

pub fn compat_array_last(arr: &PhpArray) -> Value {
    arr.iter()
        .last()
        .map(|(_, v)| v.clone())
        .unwrap_or(Value::Null)
}

pub fn compat_clamp(value: i64, min: i64, max: i64) -> i64 {
    value.clamp(min, max)
}

// ============================================================================
// wp-includes/cache-compat.php (12 functions)
// ============================================================================

pub fn wp_cache_add_multiple(ctx: &mut Ctx, data: &PhpArray, group: &str) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in data.iter() {
        let kv = match k {
            Key::Int(i) => Value::Int(*i),
            Key::String(b) => Value::String(b.clone()),
        };
        let ok = ctx
            .cache
            .add(&kv, v.clone(), group.as_bytes(), 0)
            .unwrap_or(false);
        out.insert(k.clone(), Value::Bool(ok));
    }
    out
}

pub fn wp_cache_set_multiple(ctx: &mut Ctx, data: &PhpArray, group: &str) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in data.iter() {
        let kv = match k {
            Key::Int(i) => Value::Int(*i),
            Key::String(b) => Value::String(b.clone()),
        };
        let ok = ctx
            .cache
            .set(&kv, v.clone(), group.as_bytes(), 0)
            .unwrap_or(false);
        out.insert(k.clone(), Value::Bool(ok));
    }
    out
}

pub fn wp_cache_get_multiple(ctx: &mut Ctx, keys: &[String], group: &str) -> PhpArray {
    let mut out = PhpArray::new();
    for k in keys {
        let v = match ctx.cache.get(&text(k), group.as_bytes(), false) {
            Ok(wprs_cache::Lookup { found: true, value }) => value,
            _ => Value::Bool(false),
        };
        out.insert(key(k), v);
    }
    out
}

pub fn wp_cache_delete_multiple(ctx: &mut Ctx, keys: &[String], group: &str) -> PhpArray {
    let mut out = PhpArray::new();
    for k in keys {
        let ok = ctx
            .cache
            .delete(&text(k), group.as_bytes())
            .unwrap_or(false);
        out.insert(key(k), Value::Bool(ok));
    }
    out
}

pub fn wp_cache_set_salted(
    ctx: &mut Ctx,
    cache_key: &str,
    data: Value,
    group: &str,
    salt: &str,
) -> bool {
    let mut wrapped = PhpArray::new();
    wrapped.insert(key("salt"), text(salt));
    wrapped.insert(key("data"), data);
    ctx.cache
        .set(&text(cache_key), Value::Array(wrapped), group.as_bytes(), 0)
        .unwrap_or(false)
}

pub fn wp_cache_get_salted(ctx: &mut Ctx, cache_key: &str, group: &str, salt: &str) -> Value {
    match ctx.cache.get(&text(cache_key), group.as_bytes(), false) {
        Ok(wprs_cache::Lookup {
            found: true,
            value: Value::Array(arr),
        }) => {
            if let Some(Value::String(s)) = arr.get_bytes(b"salt")
                && s.as_slice() == salt.as_bytes()
            {
                return arr
                    .get_bytes(b"data")
                    .cloned()
                    .unwrap_or(Value::Bool(false));
            }
            Value::Bool(false)
        }
        _ => Value::Bool(false),
    }
}

pub fn wp_cache_set_multiple_salted(
    ctx: &mut Ctx,
    data: &PhpArray,
    group: &str,
    salt: &str,
) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in data.iter() {
        let ks = match k {
            Key::Int(i) => i.to_string(),
            Key::String(b) => String::from_utf8_lossy(b).into_owned(),
        };
        let ok = wp_cache_set_salted(ctx, &ks, v.clone(), group, salt);
        out.insert(k.clone(), Value::Bool(ok));
    }
    out
}

pub fn wp_cache_get_multiple_salted(
    ctx: &mut Ctx,
    keys: &[String],
    group: &str,
    salt: &str,
) -> PhpArray {
    let mut out = PhpArray::new();
    for k in keys {
        let v = wp_cache_get_salted(ctx, k, group, salt);
        out.insert(key(k), v);
    }
    out
}

pub fn wp_cache_flush_runtime(ctx: &mut Ctx) -> bool {
    ctx.cache.flush()
}

pub fn wp_cache_flush_group(ctx: &mut Ctx, group: &str) -> bool {
    ctx.cache.flush_group(group.as_bytes())
}

pub fn wp_cache_supports(feature: &str) -> bool {
    wprs_cache::ObjectCache::supports(feature)
}

pub fn wp_cache_switch_to_blog(ctx: &mut Ctx, blog_id: i64) {
    ctx.cache.switch_to_blog(blog_id);
}
