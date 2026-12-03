//! Ports of the block-pattern file and cache methods of `WP_Theme`
//! (`wp-includes/class-wp-theme.php`): `get_block_patterns`, `get_pattern_cache`,
//! `set_pattern_cache`, `delete_pattern_cache`, `cache_add` and `cache_get`.
//!
//! The theme is reduced to what these methods read: its stylesheet directory, whether it
//! exists, its `Version` header and its cache hash. Site transients and the object cache come
//! in through [`PatternEnv`] and `ObjectCache`.

use std::path::Path;
use wprs_blocks::registries::DoingItWrong;
use wprs_cache::ObjectCache;
use wprs_hooks::{HookContext, apply_filters, get_file_data};
use wprs_php::functions_php::wp_parse_list;
use wprs_php::{Key, PhpArray, Value};

/// `private static $cache_expiration` of `WP_Theme` (no persistent object cache).
pub const CACHE_EXPIRATION: i64 = 1800;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn s(v: &str) -> Value {
    Value::String(v.as_bytes().to_vec())
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        other => !other.to_bool(),
    }
}

/// The parts of a `WP_Theme` the pattern methods read.
#[derive(Debug, Clone)]
pub struct PatternTheme {
    /// `$this->get_stylesheet_directory()`, `''` for a theme without a stylesheet.
    pub stylesheet_directory: String,
    /// `$this->exists()`
    pub exists: bool,
    /// `$this->get( 'Version' )`
    pub version: Value,
    /// `$this->cache_hash`
    pub cache_hash: String,
    /// `! wp_is_development_mode( 'theme' )` is the opposite of this.
    pub development_mode: bool,
}

/// Site transients behind `get_site_transient()` and friends.
pub trait PatternEnv {
    fn get_site_transient(&mut self, key: &str) -> Option<Value>;
    fn set_site_transient(&mut self, key: &str, value: &Value, expiration: i64);
    fn delete_site_transient(&mut self, key: &str);
}

fn transient_key(theme: &PatternTheme) -> String {
    format!("wp_theme_files_patterns-{}", theme.cache_hash)
}

/// `WP_Theme::get_pattern_cache()`: `None` is `false`.
pub fn get_pattern_cache<E: PatternEnv>(theme: &PatternTheme, env: &mut E) -> Option<PhpArray> {
    if !theme.exists {
        return None;
    }
    let Some(Value::Array(data)) = env.get_site_transient(&transient_key(theme)) else {
        return None;
    };
    let version = data.get(&key("version")).cloned().unwrap_or(Value::Null);
    if version != theme.version {
        return None;
    }
    match data.get(&key("patterns")) {
        Some(Value::Array(patterns)) => Some(patterns.clone()),
        _ => None,
    }
}

/// `WP_Theme::set_pattern_cache( array $patterns )`
pub fn set_pattern_cache<C: HookContext, E: PatternEnv>(
    ctx: &mut C,
    theme: &PatternTheme,
    env: &mut E,
    patterns: &PhpArray,
    notices: &mut Vec<DoingItWrong>,
) {
    let mut data = PhpArray::new();
    data.insert(key("version"), theme.version.clone());
    data.insert(key("patterns"), Value::Array(patterns.clone()));
    let filtered = apply_filters(
        ctx,
        "wp_theme_files_cache_ttl",
        Value::Int(CACHE_EXPIRATION),
        &[s("theme_block_patterns")],
    );
    let mut expiration = filtered.to_int();
    if expiration <= 0 {
        notices.push(DoingItWrong {
            function: "WP_Theme::set_pattern_cache".into(),
            message: "The <code>wp_theme_files_cache_ttl</code> filter must return an integer value greater than 0."
                .into(),
            version: "6.6.0".into(),
        });
        expiration = CACHE_EXPIRATION;
    }
    env.set_site_transient(&transient_key(theme), &Value::Array(data), expiration);
}

/// `WP_Theme::delete_pattern_cache()`
pub fn delete_pattern_cache<E: PatternEnv>(theme: &PatternTheme, env: &mut E) {
    env.delete_site_transient(&transient_key(theme));
}

/// `WP_Theme::scandir( $path, 'php', -1 )` without exclusions beyond the filtered list.
fn scandir_php<C: HookContext>(
    ctx: &mut C,
    path: &Path,
    relative_path: &str,
) -> Option<Vec<(String, String)>> {
    if !path.is_dir() {
        return None;
    }
    let relative = if relative_path.is_empty() {
        String::new()
    } else {
        format!("{}/", relative_path.trim_end_matches('/'))
    };
    let mut results: Vec<String> = std::fs::read_dir(path)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    results.sort();
    let mut exclusions = PhpArray::new();
    for (i, name) in ["CVS", "node_modules", "vendor", "bower_components"]
        .iter()
        .enumerate()
    {
        exclusions.insert(Key::Int(i as i64), s(name));
    }
    let exclusions = match apply_filters(
        ctx,
        "theme_scandir_exclusions",
        Value::Array(exclusions),
        &[],
    ) {
        Value::Array(a) => a
            .iter()
            .map(|(_, v)| v.to_string_bytes())
            .collect::<Vec<_>>(),
        other => vec![other.to_string_bytes()],
    };
    let mut files: Vec<(String, String)> = Vec::new();
    for result in results {
        if result.starts_with('.') || exclusions.iter().any(|e| e.as_slice() == result.as_bytes()) {
            continue;
        }
        let full = path.join(&result);
        if full.is_dir() {
            let found = scandir_php(ctx, &full, &format!("{relative}{result}")).unwrap_or_default();
            // array_merge_recursive over string keys: later entries with the same key become lists
            // in PHP; relative paths are unique, so a plain append is exact.
            files.extend(found);
        } else if result.ends_with(".php") {
            files.push((
                format!("{relative}{result}"),
                format!("{}/{}", path.to_string_lossy(), result),
            ));
        }
    }
    Some(files)
}

/// `WP_Theme::get_block_patterns()`
pub fn get_block_patterns<C: HookContext, E: PatternEnv>(
    ctx: &mut C,
    theme: &PatternTheme,
    env: &mut E,
    notices: &mut Vec<DoingItWrong>,
) -> PhpArray {
    let can_use_cached = !theme.development_mode;
    if let Some(cached) = get_pattern_cache(theme, env) {
        if can_use_cached {
            return cached;
        }
        delete_pattern_cache(theme, env);
    }
    let dirpath = format!("{}/patterns", theme.stylesheet_directory);
    let mut pattern_data = PhpArray::new();
    if !Path::new(&dirpath).exists() {
        if can_use_cached {
            set_pattern_cache(ctx, theme, env, &pattern_data, notices);
        }
        return pattern_data;
    }
    let found = scandir_php(ctx, Path::new(&dirpath), "").unwrap_or_default();
    let mut files = PhpArray::new();
    for (rel, full) in &found {
        files.insert(Key::from_bytes(rel.as_bytes().to_vec()), s(full));
    }
    let files = match apply_filters(
        ctx,
        "theme_block_pattern_files",
        Value::Array(files),
        &[s(&dirpath)],
    ) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    };
    let dirpath = format!("{}/", dirpath.trim_end_matches('/'));
    if files.is_empty() {
        if can_use_cached {
            set_pattern_cache(ctx, theme, env, &pattern_data, notices);
        }
        return pattern_data;
    }
    let mut default_headers = PhpArray::new();
    for (k, v) in [
        ("title", "Title"),
        ("slug", "Slug"),
        ("description", "Description"),
        ("viewportWidth", "Viewport Width"),
        ("inserter", "Inserter"),
        ("categories", "Categories"),
        ("keywords", "Keywords"),
        ("blockTypes", "Block Types"),
        ("postTypes", "Post Types"),
        ("templateTypes", "Template Types"),
    ] {
        default_headers.insert(key(k), s(v));
    }
    let properties_to_parse = [
        "categories",
        "keywords",
        "blockTypes",
        "postTypes",
        "templateTypes",
    ];
    for (_, file) in files.iter() {
        let file_bytes = file.to_string_bytes();
        let file_text = String::from_utf8_lossy(&file_bytes).into_owned();
        let mut pattern = get_file_data(ctx, &file_bytes, &default_headers, b"");
        let slug = pattern.get(&key("slug")).cloned().unwrap_or(Value::Null);
        if php_empty(&slug) {
            notices.push(DoingItWrong {
                function: "get_block_patterns".into(),
                message: format!(
                    "Could not register file \"{file_text}\" as a block pattern (\"Slug\" field missing)"
                ),
                version: "6.0.0".into(),
            });
            continue;
        }
        let slug_bytes = slug.to_string_bytes();
        // preg_match( '/^[A-z0-9\/_-]+$/', $slug ): note the A-z range.
        let slug_valid = !slug_bytes.is_empty()
            && slug_bytes.iter().all(|b| {
                (b'A'..=b'z').contains(b) || b.is_ascii_digit() || matches!(b, b'/' | b'_' | b'-')
            });
        if !slug_valid {
            notices.push(DoingItWrong {
                function: "get_block_patterns".into(),
                message: format!(
                    "Could not register file \"{file_text}\" as a block pattern (invalid slug \"{}\")",
                    String::from_utf8_lossy(&slug_bytes)
                ),
                version: "6.0.0".into(),
            });
        }
        if !pattern.get(&key("title")).is_some_and(Value::to_bool) {
            notices.push(DoingItWrong {
                function: "get_block_patterns".into(),
                message: format!(
                    "Could not register file \"{file_text}\" as a block pattern (\"Title\" field missing)"
                ),
                version: "6.0.0".into(),
            });
            continue;
        }
        for property in properties_to_parse {
            let value = pattern.get(&key(property)).cloned().unwrap_or(Value::Null);
            if !php_empty(&value) {
                let list = wp_parse_list(&Value::String(value.to_string_bytes()));
                // array_filter keeps keys and drops empty values.
                let mut filtered = PhpArray::new();
                for (k, v) in list.iter() {
                    if !php_empty(v) {
                        filtered.insert(k.clone(), v.clone());
                    }
                }
                pattern.insert(key(property), Value::Array(filtered));
            } else {
                pattern.remove(&key(property));
            }
        }
        let width = pattern
            .get(&key("viewportWidth"))
            .cloned()
            .unwrap_or(Value::Null);
        if !php_empty(&width) {
            pattern.insert(key("viewportWidth"), Value::Int(width.to_int()));
        } else {
            pattern.remove(&key("viewportWidth"));
        }
        let inserter = pattern
            .get(&key("inserter"))
            .cloned()
            .unwrap_or(Value::Null);
        if !php_empty(&inserter) {
            let lowered = inserter.to_string_bytes().to_ascii_lowercase();
            pattern.insert(
                key("inserter"),
                Value::Bool(lowered == b"yes" || lowered == b"true"),
            );
        } else {
            pattern.remove(&key("inserter"));
        }
        let file_key = file_text.replace(&dirpath, "");
        pattern_data.insert(
            Key::from_bytes(file_key.into_bytes()),
            Value::Array(pattern),
        );
    }
    if can_use_cached {
        set_pattern_cache(ctx, theme, env, &pattern_data, notices);
    }
    pattern_data
}

/// `WP_Theme::cache_add( $key, $data )`
pub fn cache_add(cache: &mut ObjectCache, theme: &PatternTheme, name: &str, data: Value) -> bool {
    cache
        .add(
            &s(&format!("{name}-{}", theme.cache_hash)),
            data,
            b"themes",
            CACHE_EXPIRATION,
        )
        .unwrap_or(false)
}

/// `WP_Theme::cache_get( $key )`: `false` when missing.
pub fn cache_get(cache: &mut ObjectCache, theme: &PatternTheme, name: &str) -> Value {
    cache
        .get(
            &s(&format!("{name}-{}", theme.cache_hash)),
            b"themes",
            false,
        )
        .map_or(Value::Bool(false), |lookup| lookup.value)
}
