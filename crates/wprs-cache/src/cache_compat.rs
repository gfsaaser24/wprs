//! Port of `wp-includes/cache-compat.php` (12 object cache compatibility functions).

use crate::{InvalidKey, ObjectCache};
use wprs_php::{Key, PhpArray, Value};

/// `wp_cache_add_multiple( array $data, $group = '', $expire = 0 )`
pub fn wp_cache_add_multiple(
    cache: &mut ObjectCache,
    data: &[(Value, Value)],
    group: &[u8],
    expire: i64,
) -> Result<Vec<(Value, bool)>, InvalidKey> {
    let mut out = Vec::with_capacity(data.len());
    for (k, v) in data {
        let ok = cache.add(k, v.clone(), group, expire)?;
        out.push((k.clone(), ok));
    }
    Ok(out)
}

/// `wp_cache_set_multiple( array $data, $group = '', $expire = 0 )`
pub fn wp_cache_set_multiple(
    cache: &mut ObjectCache,
    data: &[(Value, Value)],
    group: &[u8],
    expire: i64,
) -> Result<Vec<(Value, bool)>, InvalidKey> {
    let mut out = Vec::with_capacity(data.len());
    for (k, v) in data {
        let ok = cache.set(k, v.clone(), group, expire)?;
        out.push((k.clone(), ok));
    }
    Ok(out)
}

/// `wp_cache_get_multiple( $keys, $group = '', $force = false )`
pub fn wp_cache_get_multiple(
    cache: &mut ObjectCache,
    keys: &[Value],
    group: &[u8],
    force: bool,
) -> Result<Vec<(Value, Value)>, InvalidKey> {
    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        let lookup = cache.get(k, group, force)?;
        out.push((k.clone(), lookup.value));
    }
    Ok(out)
}

/// `wp_cache_delete_multiple( array $keys, $group = '' )`
pub fn wp_cache_delete_multiple(
    cache: &mut ObjectCache,
    keys: &[Value],
    group: &[u8],
) -> Result<Vec<(Value, bool)>, InvalidKey> {
    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        let ok = cache.delete(k, group)?;
        out.push((k.clone(), ok));
    }
    Ok(out)
}

/// `wp_cache_supports( $feature )`
pub fn wp_cache_supports(feature: &str) -> bool {
    ObjectCache::supports(feature)
}

/// `wp_cache_flush_runtime()`
pub fn wp_cache_flush_runtime(cache: &mut ObjectCache) -> bool {
    if !wp_cache_supports("flush_runtime") {
        return false;
    }
    cache.flush()
}

/// `wp_cache_flush_group( $group )`
pub fn wp_cache_flush_group(cache: &mut ObjectCache, group: &[u8]) -> bool {
    if !wp_cache_supports("flush_group") {
        return false;
    }
    cache.flush_group(group)
}

fn join_salt(salt: &[&str]) -> Vec<u8> {
    salt.join(":").into_bytes()
}

/// `wp_cache_set_salted( $cache_key, $data, $group, $salt, $expire = 0 )`
pub fn wp_cache_set_salted(
    cache: &mut ObjectCache,
    cache_key: &Value,
    data: Value,
    group: &[u8],
    salt: &[&str],
    expire: i64,
) -> Result<bool, InvalidKey> {
    let salt_bytes = join_salt(salt);
    let mut entry = PhpArray::new();
    entry.insert(Key::from_bytes(b"data".to_vec()), data);
    entry.insert(Key::from_bytes(b"salt".to_vec()), Value::String(salt_bytes));
    cache.set(cache_key, Value::Array(entry), group, expire)
}

/// `wp_cache_get_salted( $cache_key, $group, $salt )`
pub fn wp_cache_get_salted(
    cache: &mut ObjectCache,
    cache_key: &Value,
    group: &[u8],
    salt: &[&str],
) -> Result<Value, InvalidKey> {
    let salt_bytes = join_salt(salt);
    let lookup = cache.get(cache_key, group, false)?;
    let Value::Array(map) = lookup.value else {
        return Ok(Value::Bool(false));
    };
    let Some(stored_salt) = map.get(&Key::from_bytes(b"salt".to_vec())) else {
        return Ok(Value::Bool(false));
    };
    let Some(data) = map.get(&Key::from_bytes(b"data".to_vec())) else {
        return Ok(Value::Bool(false));
    };
    if *stored_salt != Value::String(salt_bytes) {
        return Ok(Value::Bool(false));
    }
    Ok(data.clone())
}

/// `wp_cache_set_multiple_salted( $data, $group, $salt, $expire = 0 )`
pub fn wp_cache_set_multiple_salted(
    cache: &mut ObjectCache,
    data: &[(Value, Value)],
    group: &[u8],
    salt: &[&str],
    expire: i64,
) -> Result<Vec<(Value, bool)>, InvalidKey> {
    let salt_bytes = join_salt(salt);
    let wrapped: Vec<(Value, Value)> = data
        .iter()
        .map(|(k, v)| {
            let mut entry = PhpArray::new();
            entry.insert(Key::from_bytes(b"data".to_vec()), v.clone());
            entry.insert(
                Key::from_bytes(b"salt".to_vec()),
                Value::String(salt_bytes.clone()),
            );
            (k.clone(), Value::Array(entry))
        })
        .collect();
    wp_cache_set_multiple(cache, &wrapped, group, expire)
}

/// `wp_cache_get_multiple_salted( $cache_keys, $group, $salt )`
pub fn wp_cache_get_multiple_salted(
    cache: &mut ObjectCache,
    cache_keys: &[Value],
    group: &[u8],
    salt: &[&str],
) -> Result<Vec<(Value, Value)>, InvalidKey> {
    let salt_bytes = join_salt(salt);
    let raw = wp_cache_get_multiple(cache, cache_keys, group, false)?;
    let out = raw
        .into_iter()
        .map(|(k, v)| {
            let resolved = if let Value::Array(map) = v {
                match (
                    map.get(&Key::from_bytes(b"salt".to_vec())),
                    map.get(&Key::from_bytes(b"data".to_vec())),
                ) {
                    (Some(s), Some(d)) if *s == Value::String(salt_bytes.clone()) => d.clone(),
                    _ => Value::Bool(false),
                }
            } else {
                Value::Bool(false)
            };
            (k, resolved)
        })
        .collect();
    Ok(out)
}

/// `wp_cache_switch_to_blog( $blog_id )`
pub fn wp_cache_switch_to_blog(cache: &mut ObjectCache, blog_id: i64) {
    cache.switch_to_blog(blog_id);
}
