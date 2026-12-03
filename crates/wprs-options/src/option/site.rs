//! Site-option and network-option APIs (`wp-includes/option.php`).
//! Single-site calls delegate to `options`; multisite calls read and write
//! `{base_prefix}sitemeta` with `site-options` object caching.
use super::{OptionError, OptionsContext, OptionsWriteContext, lookup, protect_special, string};
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

/// Decode a stored network option value: SPEC §5.3 JSON first, with PHP
/// `maybe_unserialize` fallback for rows seeded by `populate_network_meta()`.
fn decode_network_stored(bytes: &[u8]) -> Value {
    let decoded = wprs_php::decode_stored(bytes);
    if let Value::String(ref raw) = decoded
        && wprs_php::is_serialized(raw, true)
    {
        return wprs_php::maybe_unserialize_php(raw);
    }
    decoded
}

fn cache_key(network_id: i64, name: &str) -> Value {
    string(format!("{network_id}:{name}").as_bytes())
}

/// wp_prime_site_option_caches -> network-cache primer. Installation
/// skips priming, unlike calling the ordinary option primer directly.
pub fn prime<C: OptionsContext>(ctx: &mut C, names: &[&str]) -> Result<(), OptionError> {
    prime_network(ctx, &Value::Null, names)
}

/// wp-includes/option.php::wp_prime_network_option_caches.
pub fn prime_network<C: OptionsContext>(
    ctx: &mut C,
    network_id: &Value,
    names: &[&str],
) -> Result<(), OptionError> {
    if ctx.option_flags().installing {
        return Ok(());
    }
    if !ctx.option_flags().multisite {
        return super::prime(ctx, names);
    }
    let Some(network_id) = resolve_network_id_for(ctx, network_id) else {
        return Ok(());
    };
    let mut notoptions = match negative(ctx, network_id) {
        Value::Array(arr) => arr,
        _ => PhpArray::new(),
    };
    let mut missing = Vec::new();
    for &name in names {
        let name = name.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\0']);
        if name.is_empty() || name == "0" {
            continue;
        }
        if notoptions.get_bytes(name.as_bytes()).is_some() {
            continue;
        }
        let found = ctx
            .cache()
            .get(&cache_key(network_id, name), b"site-options", false)
            .expect("internal cache key")
            .found;
        if !found {
            missing.push(name.as_bytes().to_vec());
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let rows = ctx.network_option_rows_named(network_id, &missing)?;
    let mut seen = std::collections::HashSet::new();
    for (k, v) in rows {
        seen.insert(k.clone());
        let name = String::from_utf8_lossy(&k);
        let val = decode_network_stored(&v);
        ctx.cache()
            .set(&cache_key(network_id, &name), val, b"site-options", 0)
            .expect("internal cache key");
    }
    let mut updated_not = false;
    for name in missing {
        if !seen.contains(&name) {
            notoptions.insert(Key::from_bytes(name), Value::Bool(true));
            updated_not = true;
        }
    }
    if updated_not {
        cache_negative(ctx, network_id, Value::Array(notoptions));
    }
    Ok(())
}

/// wp-includes/option.php::wp_load_core_site_options.
pub fn load_core_site_options<C: OptionsContext>(
    ctx: &mut C,
    network_id: &Value,
) -> Result<(), OptionError> {
    if !ctx.option_flags().multisite || ctx.option_flags().installing {
        return Ok(());
    }
    let core_options = [
        "site_name",
        "siteurl",
        "active_sitewide_plugins",
        "_site_transient_timeout_theme_roots",
        "_site_transient_theme_roots",
        "site_admins",
        "can_compress_scripts",
        "global_terms_enabled",
        "ms_files_rewriting",
        "WPLANG",
    ];
    prime_network(ctx, network_id, &core_options)
}

fn is_php_numeric_str(bytes: &[u8]) -> bool {
    let Ok(s) = std::str::from_utf8(bytes) else {
        return false;
    };
    let s = s.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    if s.is_empty() {
        return false;
    }
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    if s.is_empty() {
        return false;
    }
    let (mantissa, exp) = match s.find(['e', 'E']) {
        Some(pos) => (&s[..pos], Some(&s[pos + 1..])),
        None => (s, None),
    };
    if let Some(exp) = exp {
        let exp = exp.strip_prefix(['+', '-']).unwrap_or(exp);
        if exp.is_empty() || !exp.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    let mut seen_digit = false;
    let mut seen_dot = false;
    for b in mantissa.bytes() {
        if b.is_ascii_digit() {
            seen_digit = true;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
        } else {
            return false;
        }
    }
    seen_digit
}

fn php_int_cast_str(bytes: &[u8]) -> i64 {
    let s = String::from_utf8_lossy(bytes);
    let trimmed = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let mut end = 0;
    for (i, ch) in trimmed.char_indices() {
        if (i == 0 && (ch == '+' || ch == '-')) || ch.is_ascii_digit() {
            end = i + ch.len_utf8();
        } else {
            break;
        }
    }
    trimmed[..end].parse::<i64>().unwrap_or(0)
}

/// Validates and resolves `$network_id` as in `get_network_option` / `add_network_option` /
/// `update_network_option` / `delete_network_option`. Returns `None` when PHP returns `false`.
pub fn resolve_network_id(network_id: &Value) -> Option<i64> {
    resolve_network_id_with_default(network_id, 1)
}

fn resolve_network_id_for<C: OptionsContext>(ctx: &C, network_id: &Value) -> Option<i64> {
    resolve_network_id_with_default(network_id, ctx.network_id().max(1))
}

fn resolve_network_id_with_default(network_id: &Value, default_id: i64) -> Option<i64> {
    let n = match network_id {
        Value::Null | Value::Bool(false) => 0,
        Value::Bool(true) => return None,
        Value::Int(n) => *n,
        Value::Float(f) => *f as i64,
        Value::String(bytes) => {
            if bytes.is_empty() || bytes == b"0" {
                0
            } else if is_php_numeric_str(bytes) {
                php_int_cast_str(bytes)
            } else {
                return None;
            }
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                0
            } else {
                return None;
            }
        }
        Value::Object { .. } => return None,
    };
    Some(if n == 0 { default_id } else { n })
}

fn negative<C: OptionsContext>(ctx: &mut C, network_id: i64) -> Value {
    let key = format!("{network_id}:notoptions");
    ctx.cache()
        .get(&string(key.as_bytes()), b"site-options", false)
        .expect("internal cache key")
        .value
}
fn cache_negative<C: OptionsContext>(ctx: &mut C, network_id: i64, value: Value) {
    let key = format!("{network_id}:notoptions");
    ctx.cache()
        .set(&string(key.as_bytes()), value, b"site-options", 0)
        .expect("internal cache key");
}

/// get_site_option -> get_network_option.
pub fn get<C: OptionsContext>(
    ctx: &mut C,
    name: &str,
    fallback: Value,
) -> Result<Value, OptionError> {
    get_network(ctx, &Value::Null, name, fallback)
}

/// wp-includes/option.php::get_network_option.
pub fn get_network<C: OptionsContext>(
    ctx: &mut C,
    network_id: &Value,
    name: &str,
    fallback: Value,
) -> Result<Value, OptionError> {
    let Some(network_id) = resolve_network_id_for(ctx, network_id) else {
        return Ok(Value::Bool(false));
    };
    let option = string(name.as_bytes());
    let pre = apply_filters(
        ctx,
        &format!("pre_site_option_{name}"),
        Value::Bool(false),
        &[option.clone(), Value::Int(network_id), fallback.clone()],
    );
    let pre = apply_filters(
        ctx,
        "pre_site_option",
        pre,
        &[option.clone(), Value::Int(network_id), fallback.clone()],
    );
    if pre != Value::Bool(false) {
        return Ok(pre);
    }
    let not = negative(ctx, network_id);
    let fallback = apply_filters(
        ctx,
        &format!("default_site_option_{name}"),
        fallback,
        &[option.clone(), Value::Int(network_id)],
    );
    if lookup(&not, name.as_bytes()).is_some() {
        return Ok(fallback);
    }
    if !ctx.option_flags().multisite {
        let value = super::get(ctx, name, Some(fallback))?;
        if !matches!(not, Value::Array(_)) {
            cache_negative(ctx, network_id, Value::Array(PhpArray::new()));
        }
        return Ok(apply_filters(
            ctx,
            &format!("site_option_{name}"),
            value,
            &[option, Value::Int(network_id)],
        ));
    }

    // Multisite: check site-options cache, then `{base_prefix}sitemeta`.
    let ckey = cache_key(network_id, name);
    let lookup_res = ctx
        .cache()
        .get(&ckey, b"site-options", false)
        .expect("internal cache key");
    let value = if lookup_res.found {
        lookup_res.value
    } else if let Some(raw) = ctx.network_option_value(network_id, name.as_bytes())? {
        let decoded = decode_network_stored(&raw);
        ctx.cache()
            .set(&ckey, decoded.clone(), b"site-options", 0)
            .expect("internal cache key");
        decoded
    } else {
        let mut not_arr = match not {
            Value::Array(arr) => arr,
            _ => PhpArray::new(),
        };
        not_arr.insert(Key::from_bytes(name.as_bytes().to_vec()), Value::Bool(true));
        cache_negative(ctx, network_id, Value::Array(not_arr));
        fallback
    };
    Ok(apply_filters(
        ctx,
        &format!("site_option_{name}"),
        value,
        &[option, Value::Int(network_id)],
    ))
}

/// add_site_option -> add_network_option.
pub fn add<C: OptionsWriteContext>(
    ctx: &mut C,
    name: &str,
    value: Value,
) -> Result<bool, OptionError> {
    add_network(ctx, &Value::Null, name, value)
}

/// wp-includes/option.php::add_network_option.
pub fn add_network<C: OptionsWriteContext>(
    ctx: &mut C,
    network_id: &Value,
    name: &str,
    value: Value,
) -> Result<bool, OptionError> {
    let Some(network_id) = resolve_network_id_for(ctx, network_id) else {
        return Ok(false);
    };
    protect_special(name)?;
    let option = string(name.as_bytes());
    let value = apply_filters(
        ctx,
        &format!("pre_add_site_option_{name}"),
        value,
        &[option.clone(), Value::Int(network_id)],
    );
    let result = if !ctx.option_flags().multisite {
        super::add(ctx, name, value.clone(), &Value::Bool(false))?
    } else {
        let not = negative(ctx, network_id);
        let known_missing = lookup(&not, name.as_bytes()).is_some();
        if !known_missing
            && get_network(ctx, &Value::Int(network_id), name, Value::Bool(false))?
                != Value::Bool(false)
        {
            return Ok(false);
        }
        let encoded = wprs_php::encode_stored(&value).map_err(|_| OptionError::Storage)?;
        let inserted = ctx.insert_network_option_row(network_id, name.as_bytes(), &encoded)?;
        if inserted {
            let mut not = negative(ctx, network_id);
            if let Value::Array(ref mut arr) = not {
                arr.remove(&Key::from_bytes(name.as_bytes().to_vec()));
                cache_negative(ctx, network_id, not);
            }
            let cached_val = decode_network_stored(&encoded);
            ctx.cache()
                .set(&cache_key(network_id, name), cached_val, b"site-options", 0)
                .expect("internal cache key");
        }
        inserted
    };
    if result {
        let args = [option, value, Value::Int(network_id)];
        do_action(ctx, &format!("add_site_option_{name}"), &args);
        do_action(ctx, "add_site_option", &args);
    }
    Ok(result)
}

pub fn delete<C: OptionsWriteContext>(ctx: &mut C, name: &str) -> Result<bool, OptionError> {
    delete_network(ctx, &Value::Null, name)
}

/// wp-includes/option.php::delete_network_option.
pub fn delete_network<C: OptionsWriteContext>(
    ctx: &mut C,
    network_id: &Value,
    name: &str,
) -> Result<bool, OptionError> {
    let Some(network_id) = resolve_network_id_for(ctx, network_id) else {
        return Ok(false);
    };
    let args = [string(name.as_bytes()), Value::Int(network_id)];
    do_action(ctx, &format!("pre_delete_site_option_{name}"), &args);
    let result = if !ctx.option_flags().multisite {
        super::delete(ctx, name)?
    } else {
        let deleted = ctx.delete_network_option_row(network_id, name.as_bytes())?;
        if deleted {
            let _ = ctx
                .cache()
                .delete(&cache_key(network_id, name), b"site-options");
            let mut not = match negative(ctx, network_id) {
                Value::Array(arr) => arr,
                _ => PhpArray::new(),
            };
            not.insert(Key::from_bytes(name.as_bytes().to_vec()), Value::Bool(true));
            cache_negative(ctx, network_id, Value::Array(not));
        }
        deleted
    };
    if result {
        do_action(ctx, &format!("delete_site_option_{name}"), &args);
        do_action(ctx, "delete_site_option", &args);
    }
    Ok(result)
}

pub fn update<C: OptionsWriteContext>(
    ctx: &mut C,
    name: &str,
    value: Value,
) -> Result<bool, OptionError> {
    update_network(ctx, &Value::Null, name, value)
}

/// wp-includes/option.php::update_network_option.
pub fn update_network<C: OptionsWriteContext>(
    ctx: &mut C,
    network_id: &Value,
    name: &str,
    value: Value,
) -> Result<bool, OptionError> {
    let Some(network_id) = resolve_network_id_for(ctx, network_id) else {
        return Ok(false);
    };
    protect_special(name)?;
    let option = string(name.as_bytes());
    let old = get_network(ctx, &Value::Int(network_id), name, Value::Bool(false))?;
    let value = apply_filters(
        ctx,
        &format!("pre_update_site_option_{name}"),
        value,
        &[old.clone(), option.clone(), Value::Int(network_id)],
    );
    if value == old {
        return Ok(false);
    }
    // Like update_option, compare serialized shapes while preserving scalar
    // types. SPEC 5.3 supplies the structured storage representation.
    let bytes = wprs_php::encode_stored(&value).map_err(|_| OptionError::Storage)?;
    let old_bytes = wprs_php::encode_stored(&old).map_err(|_| OptionError::Storage)?;
    if super::cache_value(&value, &bytes) == super::cache_value(&old, &old_bytes) {
        return Ok(false);
    }
    if old == Value::Bool(false) {
        return add_network(ctx, &Value::Int(network_id), name, value);
    }
    let mut not = negative(ctx, network_id);
    if lookup(&not, name.as_bytes()).is_some() {
        if let Value::Array(array) = &mut not {
            array.remove(&Key::from_bytes(name.as_bytes().to_vec()));
        }
        cache_negative(ctx, network_id, not);
    }
    let result = if !ctx.option_flags().multisite {
        super::update(ctx, name, value.clone(), &Value::Bool(false))?
    } else {
        let updated = ctx.update_network_option_row(network_id, name.as_bytes(), &bytes)?;
        if updated {
            let cached_val = decode_network_stored(&bytes);
            ctx.cache()
                .set(&cache_key(network_id, name), cached_val, b"site-options", 0)
                .expect("internal cache key");
        }
        updated
    };
    if result {
        let args = [option, value, old, Value::Int(network_id)];
        do_action(ctx, &format!("update_site_option_{name}"), &args);
        do_action(ctx, "update_site_option", &args);
    }
    Ok(result)
}

#[cfg(test)]
mod multisite_tests {
    use super::*;
    use std::collections::HashMap;
    use wprs_cache::ObjectCache;
    use wprs_hooks::{HookContext, Hooks};

    struct MockNetCtx {
        hooks: Hooks<Self>,
        cache: ObjectCache,
        utf8: Option<bool>,
        protocols: wprs_formatting::protocols::ProtocolState,
        kses: wprs_formatting::kses::KsesState<OptionError>,
        entities: wprs_formatting::entities::EntityTables,
        network_id: i64,
        sitemeta: HashMap<(i64, Vec<u8>), Vec<u8>>,
        now: i64,
    }

    impl MockNetCtx {
        fn new(network_id: i64) -> Self {
            let mut cache = ObjectCache::new(true, 1);
            cache.add_global_groups(&[b"site-options".to_vec(), b"site-transient".to_vec()]);
            Self {
                hooks: Hooks::default(),
                cache,
                utf8: Some(true),
                protocols: Default::default(),
                kses: Default::default(),
                entities: Default::default(),
                network_id,
                sitemeta: HashMap::new(),
                now: 1_700_000_000,
            }
        }
    }

    impl HookContext for MockNetCtx {
        fn hooks(&mut self) -> &mut Hooks<Self> {
            &mut self.hooks
        }
    }
    impl wprs_formatting::protocols::ProtocolContext for MockNetCtx {
        fn protocol_state(&mut self) -> &mut wprs_formatting::protocols::ProtocolState {
            &mut self.protocols
        }
    }
    impl wprs_formatting::url::UrlContext for MockNetCtx {
        fn url_entity_tables(&self) -> &wprs_formatting::entities::EntityTables {
            &self.entities
        }
    }
    impl wprs_formatting::escaping::EscapeContext for MockNetCtx {
        fn entity_tables(&self) -> &wprs_formatting::entities::EntityTables {
            &self.entities
        }
    }
    impl wprs_formatting::utf8::Utf8Context for MockNetCtx {
        type Error = OptionError;
        fn cached_utf8_charset(&mut self) -> &mut Option<bool> {
            &mut self.utf8
        }
        fn blog_charset(&mut self) -> Result<Value, Self::Error> {
            Ok(Value::String(b"UTF-8".to_vec()))
        }
    }
    impl wprs_formatting::kses::KsesContext for MockNetCtx {
        fn kses_state(&mut self) -> &mut wprs_formatting::kses::KsesState<Self::Error> {
            &mut self.kses
        }
    }
    impl wprs_formatting::OptionSanitizeContext for MockNetCtx {}

    impl OptionsContext for MockNetCtx {
        fn cache(&mut self) -> &mut ObjectCache {
            &mut self.cache
        }
        fn option_flags(&self) -> crate::Flags {
            crate::Flags {
                multisite: true,
                ..Default::default()
            }
        }
        fn option_rows(&mut self, _: Option<&[Vec<u8>]>) -> Result<crate::Rows, OptionError> {
            Ok(Vec::new())
        }
        fn option_rows_named(&mut self, _: &[Vec<u8>]) -> Result<crate::Rows, OptionError> {
            Ok(Vec::new())
        }
        fn option_value(&mut self, _: &[u8]) -> Result<Option<Vec<u8>>, OptionError> {
            Ok(None)
        }
        fn network_id(&self) -> i64 {
            self.network_id
        }
        fn network_option_value(
            &mut self,
            nid: i64,
            name: &[u8],
        ) -> Result<Option<Vec<u8>>, OptionError> {
            Ok(self.sitemeta.get(&(nid, name.to_vec())).cloned())
        }
        fn network_option_rows_named(
            &mut self,
            nid: i64,
            names: &[Vec<u8>],
        ) -> Result<crate::Rows, OptionError> {
            Ok(names
                .iter()
                .filter_map(|n| {
                    self.sitemeta
                        .get(&(nid, n.clone()))
                        .map(|v| (n.clone(), v.clone()))
                })
                .collect())
        }
    }

    impl OptionsWriteContext for MockNetCtx {
        fn autoload_candidates(
            &mut self,
            _: &[Vec<u8>],
            _: &[Vec<u8>],
        ) -> Result<Vec<Vec<u8>>, OptionError> {
            Ok(Vec::new())
        }
        fn set_autoload_rows(&mut self, _: &[Vec<u8>], _: &[u8]) -> Result<bool, OptionError> {
            Ok(false)
        }
        fn update_option_row(
            &mut self,
            _: &[u8],
            _: &[u8],
            _: Option<&[u8]>,
        ) -> Result<bool, OptionError> {
            Ok(false)
        }
        fn insert_option_row(&mut self, _: &[u8], _: &[u8], _: &[u8]) -> Result<bool, OptionError> {
            Ok(false)
        }
        fn option_autoload(&mut self, _: &[u8]) -> Result<Option<Vec<u8>>, OptionError> {
            Ok(None)
        }
        fn delete_option_row(&mut self, _: &[u8]) -> Result<bool, OptionError> {
            Ok(false)
        }
        fn insert_network_option_row(
            &mut self,
            nid: i64,
            name: &[u8],
            value: &[u8],
        ) -> Result<bool, OptionError> {
            self.sitemeta.insert((nid, name.to_vec()), value.to_vec());
            Ok(true)
        }
        fn update_network_option_row(
            &mut self,
            nid: i64,
            name: &[u8],
            value: &[u8],
        ) -> Result<bool, OptionError> {
            self.sitemeta.insert((nid, name.to_vec()), value.to_vec());
            Ok(true)
        }
        fn delete_network_option_row(
            &mut self,
            nid: i64,
            name: &[u8],
        ) -> Result<bool, OptionError> {
            Ok(self.sitemeta.remove(&(nid, name.to_vec())).is_some())
        }
    }

    impl crate::transients::TransientContext for MockNetCtx {
        fn unix_time(&self) -> Result<i64, OptionError> {
            Ok(self.now)
        }
    }

    #[test]
    fn multisite_network_options_and_site_transients_are_isolated() {
        let mut ctx = MockNetCtx::new(1);
        assert!(
            add_network(
                &mut ctx,
                &Value::Int(1),
                "site_name",
                Value::String(b"Net One".to_vec())
            )
            .unwrap()
        );
        assert!(
            add_network(
                &mut ctx,
                &Value::Int(2),
                "site_name",
                Value::String(b"Net Two".to_vec())
            )
            .unwrap()
        );
        assert_eq!(
            get_network(&mut ctx, &Value::Int(1), "site_name", Value::Bool(false)).unwrap(),
            Value::String(b"Net One".to_vec())
        );
        assert_eq!(
            get_network(&mut ctx, &Value::Int(2), "site_name", Value::Bool(false)).unwrap(),
            Value::String(b"Net Two".to_vec())
        );

        // PHP-serialized legacy sitemeta rows decode transparently.
        ctx.sitemeta.insert(
            (1, b"site_admins".to_vec()),
            br#"a:1:{i:0;s:5:"admin";}"#.to_vec(),
        );
        let admins = get(&mut ctx, "site_admins", Value::Bool(false)).unwrap();
        let Value::Array(arr) = admins else {
            panic!("expected array");
        };
        assert_eq!(
            arr.get(&Key::Int(0)),
            Some(&Value::String(b"admin".to_vec()))
        );

        // Site transients round-trip and expire properly in multisite.
        assert!(
            crate::site_transients::set(
                &mut ctx,
                "ms_tok",
                Value::String(b"abc".to_vec()),
                &Value::Int(60)
            )
            .unwrap()
        );
        assert_eq!(
            crate::site_transients::get(&mut ctx, "ms_tok").unwrap(),
            Value::String(b"abc".to_vec())
        );
        ctx.now += 120;
        assert_eq!(
            crate::site_transients::get(&mut ctx, "ms_tok").unwrap(),
            Value::Bool(false)
        );

        assert!(delete_network(&mut ctx, &Value::Int(1), "site_name").unwrap());
        assert_eq!(
            get_network(
                &mut ctx,
                &Value::Int(1),
                "site_name",
                Value::String(b"fallback".to_vec())
            )
            .unwrap(),
            Value::String(b"fallback".to_vec())
        );
    }
}
