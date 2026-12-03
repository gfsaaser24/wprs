//! Block registries and value classes (WordPress 7.1.4):
//! - `WP_Block_Styles_Registry` (`class-wp-block-styles-registry.php`) + `register_block_style` / `unregister_block_style`
//! - `WP_Block_Pattern_Categories_Registry` (`class-wp-block-pattern-categories-registry.php`) + `register_block_pattern_category` / `unregister_block_pattern_category`
//! - `WP_Block_Patterns_Registry` (`class-wp-block-patterns-registry.php`) + `register_block_pattern` / `unregister_block_pattern`
//! - `WP_Block_Bindings_Source` (`class-wp-block-bindings-source.php`)
//! - `WP_Block_Bindings_Registry` (`class-wp-block-bindings-registry.php`) + `block-bindings.php` functions
//! - `WP_Block_Editor_Context` (`class-wp-block-editor-context.php`)
//! - `WP_Block_Type` (`class-wp-block-type.php`)
//! - `WP_Block_Type_Registry` (`class-wp-block-type-registry.php`) + `register_block_type` / `unregister_block_type`

use crate::hooked_blocks::{HookCallback, apply_block_hooks_to_content};
use std::path::Path;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

/// A `_doing_it_wrong( $function_name, $message, $version )` notice captured
/// during a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoingItWrong {
    pub function: String,
    pub message: String,
    pub version: String,
}

/// An exception thrown by a class method (`UnexpectedValueException`,
/// `LogicException`, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhpException {
    pub class: String,
    pub message: String,
}

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn key_bytes(b: &[u8]) -> Key {
    Key::from_bytes(b.to_vec())
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
        other => !other.to_bool(),
    }
}

fn php_gettype(v: &Value) -> &'static str {
    match v {
        Value::Null => "NULL",
        Value::Bool(_) => "boolean",
        Value::Int(_) => "integer",
        Value::Float(_) => "double",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object { .. } => "object",
    }
}

/// PHP `array_merge( $a, $b )`: string keys overwrite, integer keys reindex from 0.
fn php_array_merge(a: &PhpArray, b: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    let mut next_int = 0i64;
    for (k, v) in a.iter().chain(b.iter()) {
        match k {
            Key::Int(_) => {
                out.insert(Key::Int(next_int), v.clone());
                next_int += 1;
            }
            Key::String(s) => {
                out.insert(Key::String(s.clone()), v.clone());
            }
        }
    }
    out
}

/// PHP `array_values( $a )`: reindex values sequentially from 0.
fn php_array_values(a: &PhpArray) -> PhpArray {
    let mut out = PhpArray::new();
    for (i, (_, v)) in a.iter().enumerate() {
        out.insert(Key::Int(i as i64), v.clone());
    }
    out
}

/// Escapes HTML special characters for `_doing_it_wrong` messages (`esc_html`).
fn esc_html_simple(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            other => out.push(other),
        }
    }
    out
}

/// Converts a PHP array key argument (string or int) to `Key`; returns `None`
/// for `Null` (matching PHP `isset( $key, $arr[$key] )`).
fn lookup_key(v: &Value) -> Option<Key> {
    match v {
        Value::Null => None,
        Value::Int(n) => Some(Key::Int(*n)),
        Value::Bool(b) => Some(Key::Int(i64::from(*b))),
        Value::Float(f) => Some(Key::Int(*f as i64)),
        Value::String(s) => Some(Key::from_bytes(s.clone())),
        _ => None,
    }
}

/// Matches `/^[a-z0-9-]+\/[a-z0-9-]+$/`.
fn is_valid_namespaced_name(bytes: &[u8]) -> bool {
    let Some(slash) = bytes.iter().position(|&b| b == b'/') else {
        return false;
    };
    let ns = &bytes[..slash];
    let local = &bytes[slash + 1..];
    if ns.is_empty() || local.is_empty() {
        return false;
    }
    let valid_part = |part: &[u8]| {
        part.iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    valid_part(ns) && valid_part(local)
}

fn has_ascii_uppercase(bytes: &[u8]) -> bool {
    bytes.iter().any(|b| b.is_ascii_uppercase())
}

// ============================================================================
// 1. WP_Block_Styles_Registry
// ============================================================================

/// `wp-includes/class-wp-block-styles-registry.php`
#[derive(Debug, Default, Clone)]
pub struct BlockStylesRegistry {
    registered_block_styles: PhpArray,
}

impl BlockStylesRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Block_Styles_Registry::register( $block_name, $style_properties )`
    pub fn register(
        &mut self,
        block_name: &Value,
        style_properties: &Value,
        notices: &mut Vec<DoingItWrong>,
    ) -> bool {
        if !matches!(block_name, Value::String(_) | Value::Array(_)) {
            notices.push(DoingItWrong {
                function: "WP_Block_Styles_Registry::register".into(),
                message: "Block name must be a string or array.".into(),
                version: "6.6.0".into(),
            });
            return false;
        }
        let props = match style_properties {
            Value::Array(a) => a,
            _ => {
                notices.push(DoingItWrong {
                    function: "WP_Block_Styles_Registry::register".into(),
                    message: "Block style name must be a string.".into(),
                    version: "5.3.0".into(),
                });
                return false;
            }
        };
        let Some(Value::String(block_style_name)) = props.get(&key("name")) else {
            notices.push(DoingItWrong {
                function: "WP_Block_Styles_Registry::register".into(),
                message: "Block style name must be a string.".into(),
                version: "5.3.0".into(),
            });
            return false;
        };
        if block_style_name.contains(&b' ') {
            notices.push(DoingItWrong {
                function: "WP_Block_Styles_Registry::register".into(),
                message: "Block style name must not contain any spaces.".into(),
                version: "5.9.0".into(),
            });
            return false;
        }

        let mut stored = props.clone();
        if stored.get(&key("label")).is_none_or(php_empty) {
            stored.insert(key("label"), Value::String(block_style_name.clone()));
        }

        let names: Vec<Key> = match block_name {
            Value::String(s) => vec![key_bytes(s)],
            Value::Array(arr) => arr
                .iter()
                .filter_map(|(_, v)| match v {
                    Value::String(s) => Some(key_bytes(s)),
                    Value::Int(n) => Some(Key::Int(*n)),
                    Value::Bool(b) => Some(Key::Int(i64::from(*b))),
                    Value::Float(f) => Some(Key::Int(*f as i64)),
                    Value::Null => Some(Key::String(Vec::new())),
                    _ => None,
                })
                .collect(),
            _ => unreachable!(),
        };

        let style_key = key_bytes(block_style_name);
        for name_key in names {
            if !matches!(
                self.registered_block_styles.get(&name_key),
                Some(Value::Array(_))
            ) {
                self.registered_block_styles
                    .insert(name_key.clone(), Value::Array(PhpArray::new()));
            }
            if let Some(Value::Array(per_block)) = self.registered_block_styles.get_mut(&name_key) {
                per_block.insert(style_key.clone(), Value::Array(stored.clone()));
            }
        }
        true
    }

    /// `WP_Block_Styles_Registry::unregister( $block_name, $block_style_name )`
    pub fn unregister(
        &mut self,
        block_name: &Value,
        block_style_name: &Value,
        notices: &mut Vec<DoingItWrong>,
    ) -> bool {
        if !self.is_registered(block_name, block_style_name) {
            let bn = String::from_utf8_lossy(&block_name.to_string_bytes()).into_owned();
            let sn = String::from_utf8_lossy(&block_style_name.to_string_bytes()).into_owned();
            notices.push(DoingItWrong {
                function: "WP_Block_Styles_Registry::unregister".into(),
                message: format!("Block \"{bn}\" does not contain a style named \"{sn}\"."),
                version: "5.3.0".into(),
            });
            return false;
        }
        if let (Some(bk), Some(sk)) = (lookup_key(block_name), lookup_key(block_style_name))
            && let Some(Value::Array(per_block)) = self.registered_block_styles.get_mut(&bk)
        {
            per_block.remove(&sk);
        }
        true
    }

    /// `WP_Block_Styles_Registry::get_registered( $block_name, $block_style_name )`
    pub fn get_registered(&self, block_name: &Value, block_style_name: &Value) -> Value {
        let (Some(bk), Some(sk)) = (lookup_key(block_name), lookup_key(block_style_name)) else {
            return Value::Null;
        };
        let Some(Value::Array(per_block)) = self.registered_block_styles.get(&bk) else {
            return Value::Null;
        };
        per_block.get(&sk).cloned().unwrap_or(Value::Null)
    }

    /// `WP_Block_Styles_Registry::get_all_registered()`
    pub fn get_all_registered(&self) -> PhpArray {
        self.registered_block_styles.clone()
    }

    /// `WP_Block_Styles_Registry::get_registered_styles_for_block( $block_name )`
    pub fn get_registered_styles_for_block(&self, block_name: &Value) -> PhpArray {
        let Some(bk) = lookup_key(block_name) else {
            return PhpArray::new();
        };
        match self.registered_block_styles.get(&bk) {
            Some(Value::Array(per_block)) => per_block.clone(),
            _ => PhpArray::new(),
        }
    }

    /// `WP_Block_Styles_Registry::is_registered( $block_name, $block_style_name )`
    pub fn is_registered(&self, block_name: &Value, block_style_name: &Value) -> bool {
        let (Some(bk), Some(sk)) = (lookup_key(block_name), lookup_key(block_style_name)) else {
            return false;
        };
        let Some(Value::Array(per_block)) = self.registered_block_styles.get(&bk) else {
            return false;
        };
        per_block.get(&sk).is_some_and(|v| *v != Value::Null)
    }
}

/// `blocks.php::register_block_style( $block_name, $style_properties )`
pub fn register_block_style(
    registry: &mut BlockStylesRegistry,
    block_name: &Value,
    style_properties: &Value,
    notices: &mut Vec<DoingItWrong>,
) -> bool {
    registry.register(block_name, style_properties, notices)
}

/// `blocks.php::unregister_block_style( $block_name, $block_style_name )`
pub fn unregister_block_style(
    registry: &mut BlockStylesRegistry,
    block_name: &Value,
    block_style_name: &Value,
    notices: &mut Vec<DoingItWrong>,
) -> bool {
    registry.unregister(block_name, block_style_name, notices)
}

// ============================================================================
// 2. WP_Block_Pattern_Categories_Registry
// ============================================================================

/// `wp-includes/class-wp-block-pattern-categories-registry.php`
#[derive(Debug, Default, Clone)]
pub struct BlockPatternCategoriesRegistry {
    registered_categories: PhpArray,
    registered_categories_outside_init: PhpArray,
}

impl BlockPatternCategoriesRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Block_Pattern_Categories_Registry::register( $category_name, $category_properties )`
    pub fn register<C: HookContext>(
        &mut self,
        ctx: &mut C,
        category_name: &Value,
        category_properties: &PhpArray,
        notices: &mut Vec<DoingItWrong>,
    ) -> bool {
        let Value::String(name_bytes) = category_name else {
            notices.push(DoingItWrong {
                function: "WP_Block_Pattern_Categories_Registry::register".into(),
                message: "Block pattern category name must be a string.".into(),
                version: "5.5.0".into(),
            });
            return false;
        };

        let mut base = PhpArray::new();
        base.insert(key("name"), Value::String(name_bytes.clone()));
        let category = php_array_merge(&base, category_properties);

        let k = key_bytes(name_bytes);
        self.registered_categories
            .insert(k.clone(), Value::Array(category.clone()));

        if let Some(action) = ctx.hooks().current_action()
            && !action.is_empty()
            && action != "init"
        {
            self.registered_categories_outside_init
                .insert(k, Value::Array(category));
        }
        true
    }

    /// `WP_Block_Pattern_Categories_Registry::unregister( $category_name )`
    pub fn unregister(&mut self, category_name: &Value, notices: &mut Vec<DoingItWrong>) -> bool {
        if !self.is_registered(category_name) {
            let cn = String::from_utf8_lossy(&category_name.to_string_bytes()).into_owned();
            notices.push(DoingItWrong {
                function: "WP_Block_Pattern_Categories_Registry::unregister".into(),
                message: format!("Block pattern category \"{cn}\" not found."),
                version: "5.5.0".into(),
            });
            return false;
        }
        if let Some(k) = lookup_key(category_name) {
            self.registered_categories.remove(&k);
            self.registered_categories_outside_init.remove(&k);
        }
        true
    }

    /// `WP_Block_Pattern_Categories_Registry::get_registered( $category_name )`
    pub fn get_registered(&self, category_name: &Value) -> Value {
        let Some(k) = lookup_key(category_name) else {
            return Value::Null;
        };
        self.registered_categories
            .get(&k)
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// `WP_Block_Pattern_Categories_Registry::get_all_registered( $outside_init_only = false )`
    pub fn get_all_registered(&self, outside_init_only: bool) -> PhpArray {
        let map = if outside_init_only {
            &self.registered_categories_outside_init
        } else {
            &self.registered_categories
        };
        php_array_values(map)
    }

    /// `WP_Block_Pattern_Categories_Registry::is_registered( $category_name )`
    pub fn is_registered(&self, category_name: &Value) -> bool {
        let Some(k) = lookup_key(category_name) else {
            return false;
        };
        self.registered_categories
            .get(&k)
            .is_some_and(|v| *v != Value::Null)
    }
}

/// `block-patterns.php::register_block_pattern_category`
pub fn register_block_pattern_category<C: HookContext>(
    registry: &mut BlockPatternCategoriesRegistry,
    ctx: &mut C,
    category_name: &Value,
    category_properties: &PhpArray,
    notices: &mut Vec<DoingItWrong>,
) -> bool {
    registry.register(ctx, category_name, category_properties, notices)
}

/// `block-patterns.php::unregister_block_pattern_category`
pub fn unregister_block_pattern_category(
    registry: &mut BlockPatternCategoriesRegistry,
    category_name: &Value,
    notices: &mut Vec<DoingItWrong>,
) -> bool {
    registry.unregister(category_name, notices)
}

// ============================================================================
// 3. WP_Block_Patterns_Registry
// ============================================================================

/// `wp-includes/class-wp-block-patterns-registry.php`
#[derive(Debug, Default, Clone)]
pub struct BlockPatternsRegistry {
    registered_patterns: PhpArray,
    registered_patterns_outside_init: PhpArray,
}

impl BlockPatternsRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Block_Patterns_Registry::register( $pattern_name, $pattern_properties )`
    pub fn register<C: HookContext>(
        &mut self,
        ctx: &mut C,
        pattern_name: &Value,
        pattern_properties: &PhpArray,
        notices: &mut Vec<DoingItWrong>,
    ) -> bool {
        let Value::String(name_bytes) = pattern_name else {
            notices.push(DoingItWrong {
                function: "WP_Block_Patterns_Registry::register".into(),
                message: "Pattern name must be a string.".into(),
                version: "5.5.0".into(),
            });
            return false;
        };

        if !matches!(
            pattern_properties.get(&key("title")),
            Some(Value::String(_))
        ) {
            notices.push(DoingItWrong {
                function: "WP_Block_Patterns_Registry::register".into(),
                message: "Pattern title must be a string.".into(),
                version: "5.5.0".into(),
            });
            return false;
        }

        let has_file_path = pattern_properties
            .get(&key("filePath"))
            .is_some_and(|v| *v != Value::Null);
        if !has_file_path
            && !matches!(
                pattern_properties.get(&key("content")),
                Some(Value::String(_))
            )
        {
            notices.push(DoingItWrong {
                function: "WP_Block_Patterns_Registry::register".into(),
                message: "Pattern content must be a string.".into(),
                version: "5.5.0".into(),
            });
            return false;
        }

        let mut name_arr = PhpArray::new();
        name_arr.insert(key("name"), Value::String(name_bytes.clone()));
        let pattern = php_array_merge(pattern_properties, &name_arr);

        let k = key_bytes(name_bytes);
        self.registered_patterns
            .insert(k.clone(), Value::Array(pattern.clone()));

        if let Some(action) = ctx.hooks().current_action()
            && !action.is_empty()
            && action != "init"
        {
            self.registered_patterns_outside_init
                .insert(k, Value::Array(pattern));
        }
        true
    }

    /// `WP_Block_Patterns_Registry::unregister( $pattern_name )`
    pub fn unregister(&mut self, pattern_name: &Value, notices: &mut Vec<DoingItWrong>) -> bool {
        if !self.is_registered(pattern_name) {
            let pn = String::from_utf8_lossy(&pattern_name.to_string_bytes()).into_owned();
            notices.push(DoingItWrong {
                function: "WP_Block_Patterns_Registry::unregister".into(),
                message: format!("Pattern \"{pn}\" not found."),
                version: "5.5.0".into(),
            });
            return false;
        }
        if let Some(k) = lookup_key(pattern_name) {
            self.registered_patterns.remove(&k);
            self.registered_patterns_outside_init.remove(&k);
        }
        true
    }

    /// `WP_Block_Patterns_Registry::get_content( $pattern_name, $outside_init_only = false )`
    pub fn get_content(&mut self, pattern_name: &Value, outside_init_only: bool) -> Value {
        let Some(k) = lookup_key(pattern_name) else {
            return Value::Null;
        };
        let patterns = if outside_init_only {
            &mut self.registered_patterns_outside_init
        } else {
            &mut self.registered_patterns
        };
        let Some(Value::Array(entry)) = patterns.get_mut(&k) else {
            return Value::Null;
        };

        let has_content = entry
            .get(&key("content"))
            .is_some_and(|v| *v != Value::Null);
        if !has_content
            && let Some(Value::String(fp_bytes)) = entry.get(&key("filePath")).cloned()
            && let Ok(fp_str) = std::str::from_utf8(&fp_bytes)
            && let Ok(real) = std::fs::canonicalize(fp_str)
            && let Some(real_str) = real.to_str()
            && (real_str.ends_with(".html") || real_str.ends_with(".php"))
            && Path::new(real_str).is_file()
            && let Ok(bytes) = std::fs::read(&real)
        {
            entry.insert(key("content"), Value::String(bytes));
            entry.remove(&key("filePath"));
        }

        entry.get(&key("content")).cloned().unwrap_or(Value::Null)
    }

    /// `WP_Block_Patterns_Registry::get_registered( $pattern_name )`
    pub fn get_registered<C: HookContext + 'static>(
        &mut self,
        ctx: &mut C,
        pattern_name: &Value,
    ) -> Value {
        if !self.is_registered(pattern_name) {
            return Value::Null;
        }
        let Some(k) = lookup_key(pattern_name) else {
            return Value::Null;
        };
        // PHP copies `$pattern = $this->registered_patterns[$pattern_name]`
        // BEFORE `$this->get_content($pattern_name)` mutates it!
        let Some(Value::Array(mut pattern)) = self.registered_patterns.get(&k).cloned() else {
            return Value::Null;
        };
        let content = self.get_content(pattern_name, false);
        let content_bytes = content.to_string_bytes();
        let context = Value::Array(pattern.clone());
        let hooked = apply_block_hooks_to_content(
            ctx,
            &content_bytes,
            &context,
            HookCallback::InsertHookedBlocksAndSetIgnoredHookedBlocksMetadata,
            b"",
        )
        .unwrap_or(content_bytes);
        pattern.insert(key("content"), Value::String(hooked));
        Value::Array(pattern)
    }

    /// `WP_Block_Patterns_Registry::get_all_registered( $outside_init_only = false )`
    pub fn get_all_registered<C: HookContext + 'static>(
        &mut self,
        ctx: &mut C,
        outside_init_only: bool,
    ) -> PhpArray {
        let mut patterns = if outside_init_only {
            self.registered_patterns_outside_init.clone()
        } else {
            self.registered_patterns.clone()
        };
        let entries: Vec<(Key, Value)> = patterns
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (idx, pat_val) in entries {
            if let Value::Array(mut pat) = pat_val {
                let pat_name = pat.get(&key("name")).cloned().unwrap_or(Value::Null);
                let content = self.get_content(&pat_name, outside_init_only);
                let content_bytes = content.to_string_bytes();
                let context = Value::Array(pat.clone());
                let hooked = apply_block_hooks_to_content(
                    ctx,
                    &content_bytes,
                    &context,
                    HookCallback::InsertHookedBlocksAndSetIgnoredHookedBlocksMetadata,
                    b"",
                )
                .unwrap_or(content_bytes);
                pat.insert(key("content"), Value::String(hooked));
                patterns.insert(idx, Value::Array(pat));
            }
        }
        php_array_values(&patterns)
    }

    /// `WP_Block_Patterns_Registry::is_registered( $pattern_name )`
    pub fn is_registered(&self, pattern_name: &Value) -> bool {
        let Some(k) = lookup_key(pattern_name) else {
            return false;
        };
        self.registered_patterns
            .get(&k)
            .is_some_and(|v| *v != Value::Null)
    }

    /// `WP_Block_Patterns_Registry::__wakeup()`
    pub fn wakeup(
        raw_registered_patterns: &Value,
        existing_outside_init: PhpArray,
    ) -> Result<Self, PhpException> {
        if !raw_registered_patterns.to_bool() {
            return Ok(Self {
                registered_patterns: PhpArray::new(),
                registered_patterns_outside_init: existing_outside_init,
            });
        }
        let Value::Array(arr) = raw_registered_patterns else {
            return Err(PhpException {
                class: "UnexpectedValueException".into(),
                message: String::new(),
            });
        };
        for (_, v) in arr.iter() {
            if !matches!(v, Value::Array(_)) {
                return Err(PhpException {
                    class: "UnexpectedValueException".into(),
                    message: String::new(),
                });
            }
        }
        Ok(Self {
            registered_patterns: arr.clone(),
            registered_patterns_outside_init: PhpArray::new(),
        })
    }
}

/// `block-patterns.php::register_block_pattern`
pub fn register_block_pattern<C: HookContext>(
    registry: &mut BlockPatternsRegistry,
    ctx: &mut C,
    pattern_name: &Value,
    pattern_properties: &PhpArray,
    notices: &mut Vec<DoingItWrong>,
) -> bool {
    registry.register(ctx, pattern_name, pattern_properties, notices)
}

/// `block-patterns.php::unregister_block_pattern`
pub fn unregister_block_pattern(
    registry: &mut BlockPatternsRegistry,
    pattern_name: &Value,
    notices: &mut Vec<DoingItWrong>,
) -> bool {
    registry.unregister(pattern_name, notices)
}

// ============================================================================
// 4. WP_Block_Bindings_Source & WP_Block_Bindings_Registry & block-bindings.php
// ============================================================================

/// `wp-includes/class-wp-block-bindings-source.php`
#[derive(Debug, Clone, PartialEq)]
pub struct BlockBindingsSource {
    pub name: Vec<u8>,
    pub label: Value,
    pub get_value_callback: Value,
    pub uses_context: Value,
}

impl BlockBindingsSource {
    /// `WP_Block_Bindings_Source::__construct( string $name, array $source_properties )`
    pub fn new(name: Vec<u8>, source_properties: &PhpArray) -> Self {
        let mut s = Self {
            name,
            label: Value::Null,
            get_value_callback: Value::Null,
            uses_context: Value::Null,
        };
        for (k, v) in source_properties.iter() {
            if let Key::String(prop) = k {
                match prop.as_slice() {
                    b"label" => s.label = v.clone(),
                    b"get_value_callback" => s.get_value_callback = v.clone(),
                    b"uses_context" => s.uses_context = v.clone(),
                    b"name" => s.name = v.to_string_bytes(),
                    _ => {}
                }
            }
        }
        s
    }

    /// `WP_Block_Bindings_Source::get_value( array $source_args, $block_instance, string $attribute_name )`
    pub fn get_value<C, F>(
        &self,
        ctx: &mut C,
        source_args: &PhpArray,
        block_instance: &Value,
        attribute_name: &[u8],
        mut invoke: F,
    ) -> Value
    where
        C: HookContext,
        F: FnMut(&Value, &PhpArray, &Value, &[u8]) -> Value,
    {
        let value = invoke(
            &self.get_value_callback,
            source_args,
            block_instance,
            attribute_name,
        );
        apply_filters(
            ctx,
            "block_bindings_source_value",
            value,
            &[
                Value::String(self.name.clone()),
                Value::Array(source_args.clone()),
                block_instance.clone(),
                Value::String(attribute_name.to_vec()),
            ],
        )
    }

    /// `WP_Block_Bindings_Source::__wakeup()`
    pub fn wakeup() -> Result<(), PhpException> {
        Err(PhpException {
            class: "LogicException".into(),
            message: "WP_Block_Bindings_Source should never be unserialized".into(),
        })
    }
}

/// `wp-includes/class-wp-block-bindings-registry.php`
#[derive(Debug, Default, Clone)]
pub struct BlockBindingsRegistry {
    sources: Vec<(Vec<u8>, BlockBindingsSource)>,
}

const ALLOWED_BINDING_PROPERTIES: &[&[u8]] = &[b"label", b"get_value_callback", b"uses_context"];

impl BlockBindingsRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Block_Bindings_Registry::register( string $source_name, array $source_properties )`
    pub fn register<F>(
        &mut self,
        source_name: &[u8],
        source_properties: &PhpArray,
        mut is_callable: F,
        notices: &mut Vec<DoingItWrong>,
    ) -> Option<BlockBindingsSource>
    where
        F: FnMut(&Value) -> bool,
    {
        if has_ascii_uppercase(source_name) {
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: "Block bindings source names must not contain uppercase characters."
                    .into(),
                version: "6.5.0".into(),
            });
            return None;
        }
        if !is_valid_namespaced_name(source_name) {
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: "Block bindings source names must contain a namespace prefix. Example: my-plugin/my-custom-source".into(),
                version: "6.5.0".into(),
            });
            return None;
        }
        if self.is_registered_bytes(Some(source_name)) {
            let sn = String::from_utf8_lossy(source_name);
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: format!("Block bindings source \"{sn}\" already registered."),
                version: "6.5.0".into(),
            });
            return None;
        }
        if source_properties
            .get(&key("label"))
            .is_none_or(|v| *v == Value::Null)
        {
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: "The $source_properties must contain a \"label\".".into(),
                version: "6.5.0".into(),
            });
            return None;
        }
        let Some(cb) = source_properties
            .get(&key("get_value_callback"))
            .filter(|v| **v != Value::Null)
        else {
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: "The $source_properties must contain a \"get_value_callback\".".into(),
                version: "6.5.0".into(),
            });
            return None;
        };
        if !is_callable(cb) {
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: "The \"get_value_callback\" parameter must be a valid callback.".into(),
                version: "6.5.0".into(),
            });
            return None;
        }
        if let Some(uc) = source_properties.get(&key("uses_context"))
            && *uc != Value::Null
            && !matches!(uc, Value::Array(_))
        {
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: "The \"uses_context\" parameter must be an array.".into(),
                version: "6.5.0".into(),
            });
            return None;
        }
        let has_invalid = source_properties.iter().any(|(k, _)| {
            let k_bytes = match k {
                Key::String(s) => s.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            !ALLOWED_BINDING_PROPERTIES.contains(&k_bytes.as_slice())
        });
        if has_invalid {
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::register".into(),
                message: "The $source_properties array contains invalid properties.".into(),
                version: "6.5.0".into(),
            });
            return None;
        }

        let source = BlockBindingsSource::new(source_name.to_vec(), source_properties);
        self.sources.push((source_name.to_vec(), source.clone()));
        Some(source)
    }

    /// `WP_Block_Bindings_Registry::unregister( string $source_name )`
    pub fn unregister(
        &mut self,
        source_name: &[u8],
        notices: &mut Vec<DoingItWrong>,
    ) -> Option<BlockBindingsSource> {
        let Some(pos) = self.sources.iter().position(|(k, _)| k == source_name) else {
            let sn = String::from_utf8_lossy(source_name);
            notices.push(DoingItWrong {
                function: "WP_Block_Bindings_Registry::unregister".into(),
                message: format!("Block binding \"{sn}\" not found."),
                version: "6.5.0".into(),
            });
            return None;
        };
        Some(self.sources.remove(pos).1)
    }

    /// `WP_Block_Bindings_Registry::get_all_registered()`
    pub fn get_all_registered(&self) -> &[(Vec<u8>, BlockBindingsSource)] {
        &self.sources
    }

    /// `WP_Block_Bindings_Registry::get_registered( string $source_name )`
    pub fn get_registered(&self, source_name: &[u8]) -> Option<&BlockBindingsSource> {
        self.sources
            .iter()
            .find(|(k, _)| k == source_name)
            .map(|(_, s)| s)
    }

    /// `WP_Block_Bindings_Registry::is_registered( $source_name )`
    pub fn is_registered_bytes(&self, source_name: Option<&[u8]>) -> bool {
        let Some(name) = source_name else {
            return false;
        };
        self.sources.iter().any(|(k, _)| k == name)
    }

    /// `WP_Block_Bindings_Registry::__wakeup()`
    pub fn wakeup(raw_sources: &Value) -> Result<(), PhpException> {
        if !raw_sources.to_bool() {
            return Ok(());
        }
        let Value::Array(arr) = raw_sources else {
            return Err(PhpException {
                class: "UnexpectedValueException".into(),
                message: String::new(),
            });
        };
        for (_, v) in arr.iter() {
            let ok = matches!(
                v,
                Value::Object { class, .. } if class == "WP_Block_Bindings_Source"
            );
            if !ok {
                return Err(PhpException {
                    class: "UnexpectedValueException".into(),
                    message: String::new(),
                });
            }
        }
        Ok(())
    }
}

/// `block-bindings.php::get_block_bindings_supported_attributes( $block_type )`
pub fn get_block_bindings_supported_attributes<C: HookContext>(
    ctx: &mut C,
    block_type: &Value,
) -> Value {
    let default: &[&str] = match block_type {
        Value::String(b) => match b.as_slice() {
            b"core/paragraph" | b"core/heading" | b"core/list-item" => &["content"],
            b"core/image" => &["id", "url", "title", "alt", "caption"],
            b"core/button" => &["url", "text", "linkTarget", "rel"],
            b"core/post-date" => &["datetime"],
            b"core/navigation-link" | b"core/navigation-submenu" => &["url"],
            _ => &[],
        },
        _ => &[],
    };
    let mut supported = PhpArray::new();
    for (i, attr) in default.iter().enumerate() {
        supported.insert(Key::Int(i as i64), Value::String(attr.as_bytes().to_vec()));
    }
    let filtered = apply_filters(
        ctx,
        "block_bindings_supported_attributes",
        Value::Array(supported),
        std::slice::from_ref(block_type),
    );
    let suffix = String::from_utf8_lossy(&block_type.to_string_bytes()).into_owned();
    apply_filters(
        ctx,
        &format!("block_bindings_supported_attributes_{suffix}"),
        filtered,
        &[],
    )
}

// ============================================================================
// 5. WP_Block_Editor_Context
// ============================================================================

/// `wp-includes/class-wp-block-editor-context.php`
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEditorContext {
    pub name: Value,
    pub post: Value,
}

impl BlockEditorContext {
    /// `WP_Block_Editor_Context::__construct( array $settings = array() )`
    pub fn new(settings: &PhpArray) -> Self {
        let mut out = Self {
            name: Value::String(b"core/edit-post".to_vec()),
            post: Value::Null,
        };
        if let Some(name) = settings.get(&key("name"))
            && *name != Value::Null
        {
            out.name = name.clone();
        }
        if let Some(post) = settings.get(&key("post"))
            && *post != Value::Null
        {
            out.post = post.clone();
        }
        out
    }
}

// ============================================================================
// 6. WP_Block_Type & WP_Block_Type_Registry & register/unregister_block_type
// ============================================================================

const DEPRECATED_BLOCK_TYPE_PROPS: &[&str] = &[
    "editor_script",
    "script",
    "view_script",
    "editor_style",
    "style",
];

const PUBLIC_BLOCK_TYPE_PROPS: &[&str] = &[
    "api_version",
    "name",
    "title",
    "category",
    "parent",
    "ancestor",
    "allowed_blocks",
    "icon",
    "description",
    "keywords",
    "textdomain",
    "styles",
    "variation_callback",
    "selectors",
    "supports",
    "example",
    "render_callback",
    "attributes",
    "provides_context",
    "block_hooks",
    "editor_script_handles",
    "script_handles",
    "view_script_handles",
    "view_script_module_ids",
    "editor_style_handles",
    "style_handles",
    "view_style_handles",
];

/// `wp-includes/class-wp-block-type.php`
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicBlockType {
    /// All public declared properties + any dynamic properties set via `__set`.
    pub props: PhpArray,
    /// Private `$variations` (`None` before first `get_variations()` unless set in `set_props`).
    variations: Option<Value>,
    /// Private `$uses_context` (default empty array).
    uses_context: Value,
}

impl DynamicBlockType {
    fn default_props(name: Value) -> PhpArray {
        let mut p = PhpArray::new();
        p.insert(key("api_version"), Value::Int(1));
        p.insert(key("name"), name);
        p.insert(key("title"), Value::String(Vec::new()));
        p.insert(key("category"), Value::Null);
        p.insert(key("parent"), Value::Null);
        p.insert(key("ancestor"), Value::Null);
        p.insert(key("allowed_blocks"), Value::Null);
        p.insert(key("icon"), Value::Null);
        p.insert(key("description"), Value::String(Vec::new()));
        p.insert(key("keywords"), Value::Array(PhpArray::new()));
        p.insert(key("textdomain"), Value::Null);
        p.insert(key("styles"), Value::Array(PhpArray::new()));
        p.insert(key("variation_callback"), Value::Null);
        p.insert(key("selectors"), Value::Array(PhpArray::new()));
        p.insert(key("supports"), Value::Null);
        p.insert(key("example"), Value::Null);
        p.insert(key("render_callback"), Value::Null);
        p.insert(key("attributes"), Value::Null);
        p.insert(key("provides_context"), Value::Null);
        p.insert(key("block_hooks"), Value::Array(PhpArray::new()));
        p.insert(key("editor_script_handles"), Value::Array(PhpArray::new()));
        p.insert(key("script_handles"), Value::Array(PhpArray::new()));
        p.insert(key("view_script_handles"), Value::Array(PhpArray::new()));
        p.insert(key("view_script_module_ids"), Value::Array(PhpArray::new()));
        p.insert(key("editor_style_handles"), Value::Array(PhpArray::new()));
        p.insert(key("style_handles"), Value::Array(PhpArray::new()));
        p.insert(key("view_style_handles"), Value::Array(PhpArray::new()));
        p
    }

    /// `WP_Block_Type::__construct( $block_type, $args = array() )`
    pub fn new<C: HookContext>(
        ctx: &mut C,
        block_type: Value,
        args: &Value,
        notices: &mut Vec<DoingItWrong>,
    ) -> Self {
        let mut bt = Self {
            props: Self::default_props(block_type),
            variations: None,
            uses_context: Value::Array(PhpArray::new()),
        };
        bt.set_props(ctx, args, notices);
        bt
    }

    pub fn name(&self) -> Value {
        self.props.get(&key("name")).cloned().unwrap_or(Value::Null)
    }

    /// `WP_Block_Type::set_props( $args )`
    pub fn set_props<C: HookContext>(
        &mut self,
        ctx: &mut C,
        args: &Value,
        notices: &mut Vec<DoingItWrong>,
    ) {
        let parsed_input = match args {
            Value::Array(a) => a.clone(),
            Value::String(s) => wprs_php::functions::parse_str_arrays(s),
            _ => PhpArray::new(),
        };
        let mut defaults = PhpArray::new();
        defaults.insert(key("render_callback"), Value::Null);
        let mut merged = php_array_merge(&defaults, &parsed_input);
        let name = self.name();
        merged.insert(key("name"), name.clone());

        if !matches!(merged.get(&key("attributes")), Some(Value::Array(_))) {
            merged.insert(key("attributes"), Value::Array(PhpArray::new()));
        }
        if let Some(Value::Array(attrs)) = merged.get_mut(&key("attributes")) {
            for attr_key in ["lock", "metadata"] {
                if attrs.get(&key(attr_key)).is_none() {
                    let mut schema = PhpArray::new();
                    schema.insert(key("type"), Value::String(b"object".to_vec()));
                    attrs.insert(key(attr_key), Value::Array(schema));
                }
            }
        }

        let filtered = apply_filters(
            ctx,
            "register_block_type_args",
            Value::Array(merged),
            &[name],
        );
        if let Value::Array(final_args) = filtered {
            for (k, v) in final_args.iter() {
                let prop = match k {
                    Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                    Key::Int(n) => n.to_string(),
                };
                if prop == "variations" {
                    self.variations = if *v == Value::Null {
                        None
                    } else {
                        Some(v.clone())
                    };
                } else if prop == "uses_context" {
                    self.uses_context = v.clone();
                } else if DEPRECATED_BLOCK_TYPE_PROPS.contains(&prop.as_str()) {
                    self.magic_set(&prop, v.clone(), notices);
                } else {
                    self.props.insert(key(&prop), v.clone());
                }
            }
        }
    }

    /// External `$block_type->$name = $value`.
    pub fn set_property(&mut self, name: &str, value: Value, notices: &mut Vec<DoingItWrong>) {
        if PUBLIC_BLOCK_TYPE_PROPS.contains(&name) {
            self.props.insert(key(name), value);
        } else {
            self.magic_set(name, value, notices);
        }
    }

    /// `WP_Block_Type::__set( $name, $value )`
    pub fn magic_set(&mut self, name: &str, value: Value, notices: &mut Vec<DoingItWrong>) {
        if !DEPRECATED_BLOCK_TYPE_PROPS.contains(&name) {
            if name == "variations" {
                self.variations = if value == Value::Null {
                    None
                } else {
                    Some(value)
                };
            } else if name == "uses_context" {
                self.uses_context = value;
            } else {
                self.props.insert(key(name), value);
            }
            return;
        }
        let new_name = format!("{name}_handles");
        if let Value::Array(arr) = value {
            let mut filtered = PhpArray::new();
            let mut next = 0i64;
            for (_, v) in arr.iter() {
                if matches!(v, Value::String(_)) {
                    filtered.insert(Key::Int(next), v.clone());
                    next += 1;
                }
            }
            if (next as usize) != arr.iter().count() {
                notices.push(DoingItWrong {
                    function: "WP_Block_Type::__set".into(),
                    message: "The <code>$value</code> argument must be a string or a string array."
                        .into(),
                    version: "6.1.0".into(),
                });
            }
            self.props.insert(key(&new_name), Value::Array(filtered));
            return;
        }
        if !matches!(value, Value::String(_)) {
            return;
        }
        let mut single = PhpArray::new();
        single.insert(Key::Int(0), value);
        self.props.insert(key(&new_name), Value::Array(single));
    }

    /// External `$block_type->$name`.
    pub fn get_property<C, F>(&mut self, ctx: &mut C, name: &str, invoke_variation_cb: F) -> Value
    where
        C: HookContext,
        F: FnMut(&Value) -> Option<Value>,
    {
        if let Some(v) = self.props.get(&key(name)) {
            return v.clone();
        }
        self.magic_get(ctx, name, invoke_variation_cb)
    }

    /// `WP_Block_Type::__get( $name )`
    pub fn magic_get<C, F>(&mut self, ctx: &mut C, name: &str, invoke_variation_cb: F) -> Value
    where
        C: HookContext,
        F: FnMut(&Value) -> Option<Value>,
    {
        if name == "variations" {
            return self.get_variations(ctx, invoke_variation_cb);
        }
        if name == "uses_context" {
            return self.get_uses_context(ctx);
        }
        if !DEPRECATED_BLOCK_TYPE_PROPS.contains(&name) {
            return Value::Null;
        }
        let new_name = format!("{name}_handles");
        let Some(Value::Array(handles)) = self.props.get(&key(&new_name)) else {
            return Value::Null;
        };
        if handles.iter().count() > 1 {
            return Value::Array(handles.clone());
        }
        handles.get(&Key::Int(0)).cloned().unwrap_or(Value::Null)
    }

    /// External `isset( $block_type->$name )`.
    pub fn isset_property(&self, name: &str) -> bool {
        if let Some(v) = self.props.get(&key(name)) {
            return *v != Value::Null;
        }
        self.magic_isset(name)
    }

    /// `WP_Block_Type::__isset( $name )`
    pub fn magic_isset(&self, name: &str) -> bool {
        if name == "variations" || name == "uses_context" {
            return true;
        }
        if !DEPRECATED_BLOCK_TYPE_PROPS.contains(&name) {
            return false;
        }
        let new_name = format!("{name}_handles");
        match self.props.get(&key(&new_name)) {
            Some(Value::Array(handles)) => {
                handles.get(&Key::Int(0)).is_some_and(|v| *v != Value::Null)
            }
            _ => false,
        }
    }

    /// `WP_Block_Type::is_dynamic()`
    pub fn is_dynamic<F>(&self, is_callable: F) -> bool
    where
        F: FnMut(&Value) -> bool,
    {
        self.props
            .get(&key("render_callback"))
            .is_some_and(is_callable)
    }

    /// `WP_Block_Type::get_attributes()`
    pub fn get_attributes(&self) -> PhpArray {
        match self.props.get(&key("attributes")) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        }
    }

    /// `WP_Block_Type::get_variations()`
    pub fn get_variations<C, F>(&mut self, ctx: &mut C, mut invoke_variation_cb: F) -> Value
    where
        C: HookContext,
        F: FnMut(&Value) -> Option<Value>,
    {
        if self.variations.is_none() {
            let cb = self
                .props
                .get(&key("variation_callback"))
                .cloned()
                .unwrap_or(Value::Null);
            let computed =
                invoke_variation_cb(&cb).unwrap_or_else(|| Value::Array(PhpArray::new()));
            self.variations = Some(computed);
        }
        let variations = self
            .variations
            .clone()
            .unwrap_or_else(|| Value::Array(PhpArray::new()));
        let this_marker = Value::String(self.name().to_string_bytes());
        apply_filters(ctx, "get_block_type_variations", variations, &[this_marker])
    }

    /// `WP_Block_Type::get_uses_context()`
    pub fn get_uses_context<C: HookContext>(&self, ctx: &mut C) -> Value {
        let this_marker = Value::String(self.name().to_string_bytes());
        apply_filters(
            ctx,
            "get_block_type_uses_context",
            self.uses_context.clone(),
            &[this_marker],
        )
    }

    /// `WP_Block_Type::prepare_attributes_for_render( $attributes )`
    pub fn prepare_attributes_for_render<V>(
        &self,
        attributes: &PhpArray,
        mut validate: V,
    ) -> PhpArray
    where
        V: FnMut(&Value, &Value, &[u8]) -> bool,
    {
        let Some(Value::Array(schemas)) = self.props.get(&key("attributes")) else {
            return attributes.clone();
        };
        let mut out = attributes.clone();
        let entries: Vec<(Key, Value)> = attributes
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (attr_key, val) in entries {
            let Some(schema) = schemas.get(&attr_key).filter(|s| **s != Value::Null) else {
                continue;
            };
            let param = match &attr_key {
                Key::String(s) => s.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            if !validate(&val, schema, &param) {
                out.remove(&attr_key);
            }
        }
        for (attr_key, schema) in schemas.iter() {
            if out.get(attr_key).is_none()
                && let Value::Array(schema_arr) = schema
                && let Some(default) = schema_arr.get(&key("default"))
                && *default != Value::Null
            {
                out.insert(attr_key.clone(), default.clone());
            }
        }
        out
    }

    /// `WP_Block_Type::render( $attributes = array(), $content = '' )`
    pub fn render<C, V, R>(
        &self,
        attributes: &PhpArray,
        content: &[u8],
        is_callable: C,
        validate: V,
        mut invoke_render: R,
    ) -> Vec<u8>
    where
        C: FnMut(&Value) -> bool,
        V: FnMut(&Value, &Value, &[u8]) -> bool,
        R: FnMut(&Value, &PhpArray, &[u8]) -> Value,
    {
        if !self.is_dynamic(is_callable) {
            return Vec::new();
        }
        let prepared = self.prepare_attributes_for_render(attributes, validate);
        let cb = self
            .props
            .get(&key("render_callback"))
            .cloned()
            .unwrap_or(Value::Null);
        invoke_render(&cb, &prepared, content).to_string_bytes()
    }
}

/// `wp-includes/class-wp-block-type-registry.php`
#[derive(Debug, Default, Clone)]
pub struct DynamicBlockTypeRegistry {
    registered_block_types: Vec<(Vec<u8>, DynamicBlockType)>,
}

impl DynamicBlockTypeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `WP_Block_Type_Registry::register( $name, $args = array() )`
    pub fn register<C: HookContext>(
        &mut self,
        ctx: &mut C,
        name_or_type: Result<DynamicBlockType, Value>,
        args: &Value,
        notices: &mut Vec<DoingItWrong>,
    ) -> Option<DynamicBlockType> {
        let (existing_type, name_val) = match name_or_type {
            Ok(bt) => {
                let n = bt.name();
                (Some(bt), n)
            }
            Err(v) => (None, v),
        };
        let Value::String(name_bytes) = name_val else {
            notices.push(DoingItWrong {
                function: "WP_Block_Type_Registry::register".into(),
                message: format!(
                    "Block type names must be strings, received {}.",
                    php_gettype(&name_val)
                ),
                version: "5.0.0".into(),
            });
            return None;
        };
        if has_ascii_uppercase(&name_bytes) {
            notices.push(DoingItWrong {
                function: "WP_Block_Type_Registry::register".into(),
                message: format!(
                    "Block type names must not contain uppercase characters. \"{}\" was given.",
                    esc_html_simple(&name_bytes)
                ),
                version: "5.0.0".into(),
            });
            return None;
        }
        if !is_valid_namespaced_name(&name_bytes) {
            notices.push(DoingItWrong {
                function: "WP_Block_Type_Registry::register".into(),
                message: format!(
                    "Block type names must contain a namespace prefix. Example: my-plugin/my-custom-block-type. \"{}\" was given.",
                    esc_html_simple(&name_bytes)
                ),
                version: "5.0.0".into(),
            });
            return None;
        }
        if self.is_registered(&Value::String(name_bytes.clone())) {
            let ns = String::from_utf8_lossy(&name_bytes);
            notices.push(DoingItWrong {
                function: "WP_Block_Type_Registry::register".into(),
                message: format!("Block type \"{ns}\" is already registered."),
                version: "5.0.0".into(),
            });
            return None;
        }
        let bt = existing_type.unwrap_or_else(|| {
            DynamicBlockType::new(ctx, Value::String(name_bytes.clone()), args, notices)
        });
        self.registered_block_types.push((name_bytes, bt.clone()));
        Some(bt)
    }

    /// `WP_Block_Type_Registry::unregister( $name )`
    pub fn unregister(
        &mut self,
        name_or_type: Result<&DynamicBlockType, &Value>,
        notices: &mut Vec<DoingItWrong>,
    ) -> Option<DynamicBlockType> {
        let name_val = match name_or_type {
            Ok(bt) => bt.name(),
            Err(v) => v.clone(),
        };
        if !self.is_registered(&name_val) {
            let ns = String::from_utf8_lossy(&name_val.to_string_bytes()).into_owned();
            notices.push(DoingItWrong {
                function: "WP_Block_Type_Registry::unregister".into(),
                message: format!("Block type \"{ns}\" is not registered."),
                version: "5.0.0".into(),
            });
            return None;
        }
        let bytes = name_val.to_string_bytes();
        let pos = self
            .registered_block_types
            .iter()
            .position(|(k, _)| *k == bytes)?;
        Some(self.registered_block_types.remove(pos).1)
    }

    /// `WP_Block_Type_Registry::get_registered( $name )`
    pub fn get_registered(&self, name: &Value) -> Option<&DynamicBlockType> {
        let Value::String(bytes) = name else {
            return None;
        };
        self.registered_block_types
            .iter()
            .find(|(k, _)| k == bytes)
            .map(|(_, bt)| bt)
    }

    /// `WP_Block_Type_Registry::get_all_registered()`
    pub fn get_all_registered(&self) -> &[(Vec<u8>, DynamicBlockType)] {
        &self.registered_block_types
    }

    /// `WP_Block_Type_Registry::is_registered( $name )`
    pub fn is_registered(&self, name: &Value) -> bool {
        let Value::String(bytes) = name else {
            return false;
        };
        self.registered_block_types.iter().any(|(k, _)| k == bytes)
    }

    /// `WP_Block_Type_Registry::__wakeup()`
    pub fn wakeup(raw_types: &Value) -> Result<(), PhpException> {
        if !raw_types.to_bool() {
            return Ok(());
        }
        let Value::Array(arr) = raw_types else {
            return Err(PhpException {
                class: "UnexpectedValueException".into(),
                message: String::new(),
            });
        };
        for (_, v) in arr.iter() {
            let ok = matches!(v, Value::Object { class, .. } if class == "WP_Block_Type");
            if !ok {
                return Err(PhpException {
                    class: "UnexpectedValueException".into(),
                    message: String::new(),
                });
            }
        }
        Ok(())
    }
}

/// `blocks.php::register_block_type( $block_type, $args = array() )`
/// (non-filesystem branch; filesystem paths go through `register_block_type_from_metadata`).
pub fn register_block_type<C: HookContext>(
    registry: &mut DynamicBlockTypeRegistry,
    ctx: &mut C,
    block_type: Result<DynamicBlockType, Value>,
    args: &Value,
    notices: &mut Vec<DoingItWrong>,
) -> Option<DynamicBlockType> {
    registry.register(ctx, block_type, args, notices)
}

/// `blocks.php::unregister_block_type( $name )`
pub fn unregister_block_type(
    registry: &mut DynamicBlockTypeRegistry,
    name: Result<&DynamicBlockType, &Value>,
    notices: &mut Vec<DoingItWrong>,
) -> Option<DynamicBlockType> {
    registry.unregister(name, notices)
}
