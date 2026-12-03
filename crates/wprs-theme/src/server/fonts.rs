//! Ports of the Font Library classes:
//! - `wp-includes/fonts/class-wp-font-utils.php` (`WP_Font_Utils`)
//! - `wp-includes/fonts/class-wp-font-face.php` (`WP_Font_Face`)
//! - `wp-includes/fonts/class-wp-font-collection.php` (`WP_Font_Collection`)
//! - `wp-includes/fonts/class-wp-font-library.php` (`WP_Font_Library`)
//! - `wp-includes/fonts/class-wp-font-face-resolver.php` (`WP_Font_Face_Resolver`, the parsing half)
//!
//! `_doing_it_wrong()` notices are collected in a caller-owned list. HTTP, transients and the
//! theme file URI reach the classes through the small traits and closures below, the way the
//! pinned code reaches `wp_safe_remote_get()`, `get_site_transient()` and `get_theme_file_uri()`.

use wprs_blocks::registries::DoingItWrong;
use wprs_formatting::escaping::EscapeContext;
use wprs_formatting::query_arg::wp_parse_args;
use wprs_formatting::slug::sanitize_title;
use wprs_formatting::text::{sanitize_text_field, strip_all_tags};
use wprs_formatting::url::{UrlContext, sanitize_url};
use wprs_hooks::HookContext;
use wprs_html::tag_processor::TagProcessor;
use wprs_php::functions_php::{_wp_to_kebab_case, json_decode_bytes, wp_is_numeric_array};
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn s(v: &str) -> Value {
    Value::String(v.as_bytes().to_vec())
}

/// PHP `empty( $v )`.
pub fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        other => !other.to_bool(),
    }
}

/// PHP `trim( $s, $chars )` over bytes; `None` is the default `" \n\r\t\v\0"` set.
fn trim_bytes(input: &[u8], chars: Option<&[u8]>) -> Vec<u8> {
    let set: &[u8] = chars.unwrap_or(b" \n\r\t\x0b\0");
    let start = input
        .iter()
        .position(|b| !set.contains(b))
        .unwrap_or(input.len());
    let end = input
        .iter()
        .rposition(|b| !set.contains(b))
        .map_or(start, |i| i + 1);
    input[start..end].to_vec()
}

fn warn(notices: &mut Vec<DoingItWrong>, function: &str, message: String, version: &str) {
    notices.push(DoingItWrong {
        function: function.to_string(),
        message,
        version: version.to_string(),
    });
}

/// `WP_Error` as far as the Font Library uses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontError {
    pub code: String,
    pub message: String,
}

impl FontError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

// =========================================================================
// WP_Font_Utils
// =========================================================================

/// A sanitizer a schema leaf may name. PHP holds a callable; the pinned code only ever names
/// these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sanitizer {
    SanitizeTextField,
    SanitizeTitle,
    SanitizeUrl,
    /// `static function ( $value ) { return _wp_to_kebab_case( sanitize_title( $value ) ); }`
    KebabSlug,
    /// `WP_Font_Utils::sanitize_font_family`
    FontFamily,
    /// The `src` closure: `array_map( 'sanitize_text_field', $value )` for arrays.
    Src,
    /// `strtoupper`, for exercising `sanitize_from_schema()` with other schemas.
    Strtoupper,
}

/// A sanitization schema: `null`, a callable, or an array of sub-schemas.
#[derive(Debug, Clone, PartialEq)]
pub enum Schema {
    Null,
    Func(Sanitizer),
    Arr(Vec<(Key, Schema)>),
}

impl Schema {
    fn get(&self, k: &Key) -> Option<&Schema> {
        match self {
            Self::Arr(entries) => entries.iter().find(|(key, _)| key == k).map(|(_, v)| v),
            _ => None,
        }
    }
}

pub struct FontUtils;

impl FontUtils {
    /// `WP_Font_Utils::maybe_add_quotes( $item )`
    pub fn maybe_add_quotes(item: &[u8]) -> Vec<u8> {
        let item = trim_bytes(item, None);
        // /^(?!generic\([a-zA-Z\-]+\)$)(?!^[a-zA-Z\-]+$).+/ : `.` does not match "\n", and `$`
        // also matches before a final "\n", which trim() has already removed.
        let alpha_dash = |b: &u8| b.is_ascii_alphabetic() || *b == b'-';
        let is_generic = item.starts_with(b"generic(")
            && item.ends_with(b")")
            && item.len() > 9
            && item[8..item.len() - 1].iter().all(alpha_dash);
        let is_plain = !item.is_empty() && item.iter().all(alpha_dash);
        let first_line_nonempty = item.first().is_some_and(|b| *b != b'\n');
        if !is_generic && !is_plain && first_line_nonempty {
            let inner = trim_bytes(&item, Some(b"\"'"));
            let mut out = vec![b'"'];
            out.extend_from_slice(&inner);
            out.push(b'"');
            return out;
        }
        item
    }

    /// `WP_Font_Utils::sanitize_font_family( $font_family )`
    pub fn sanitize_font_family<C: HookContext + EscapeContext>(
        ctx: &mut C,
        font_family: &Value,
    ) -> Vec<u8> {
        if !font_family.to_bool() {
            return Vec::new();
        }
        let output = sanitize_text_field(ctx, font_family.clone())
            .unwrap_or_else(|_| Value::String(Vec::new()))
            .to_string_bytes();
        if output.contains(&b',') {
            let mut formatted: Vec<Vec<u8>> = Vec::new();
            for item in output.split(|b| *b == b',') {
                let formatted_item = Self::maybe_add_quotes(item);
                if !(formatted_item.is_empty() || formatted_item == b"0") {
                    formatted.push(formatted_item);
                }
            }
            return formatted.join(&b", "[..]);
        }
        Self::maybe_add_quotes(&output)
    }

    /// `WP_Font_Utils::get_font_face_slug( $settings )`
    pub fn get_font_face_slug<C: HookContext + EscapeContext>(
        ctx: &mut C,
        settings: &Value,
    ) -> Vec<u8> {
        let mut defaults = PhpArray::new();
        defaults.insert(key("fontFamily"), s(""));
        defaults.insert(key("fontStyle"), s("normal"));
        defaults.insert(key("fontWeight"), s("400"));
        defaults.insert(key("fontStretch"), s("100%"));
        defaults.insert(key("unicodeRange"), s("U+0-10FFFF"));
        let settings = wp_parse_args(ctx, settings, &Value::Array(defaults));
        let field = |name: &str| {
            settings
                .get(&key(name))
                .map_or_else(Vec::new, Value::to_string_bytes)
        };
        let font_family = mb_strtolower(&field("fontFamily"));
        let font_style = field("fontStyle").to_ascii_lowercase();
        let font_weight = field("fontWeight").to_ascii_lowercase();
        let font_stretch = field("fontStretch").to_ascii_lowercase();
        let unicode_range = field("unicodeRange").to_ascii_uppercase();

        let font_weight = replace_all(
            &replace_all(&font_weight, b"normal", b"400"),
            b"bold",
            b"700",
        );
        let stretch_map: [(&[u8], &[u8]); 9] = [
            (b"ultra-condensed", b"50%"),
            (b"extra-condensed", b"62.5%"),
            (b"condensed", b"75%"),
            (b"semi-condensed", b"87.5%"),
            (b"normal", b"100%"),
            (b"semi-expanded", b"112.5%"),
            (b"expanded", b"125%"),
            (b"extra-expanded", b"150%"),
            (b"ultra-expanded", b"200%"),
        ];
        let mut font_stretch = font_stretch;
        for (from, to) in stretch_map {
            font_stretch = replace_all(&font_stretch, from, to);
        }
        let elements = [
            font_family,
            font_style,
            font_weight,
            font_stretch,
            unicode_range,
        ];
        let cleaned: Vec<Vec<u8>> = elements
            .iter()
            .map(|elem| {
                let stripped: Vec<u8> = elem
                    .iter()
                    .copied()
                    .filter(|b| !matches!(*b, b'"' | b'\'' | b';'))
                    .collect();
                let trimmed = trim_bytes(&stripped, None);
                comma_space_collapse(&trimmed)
            })
            .collect();
        let slug = cleaned.join(&b';');
        sanitize_text_field(ctx, Value::String(slug))
            .unwrap_or_else(|_| Value::String(Vec::new()))
            .to_string_bytes()
    }

    /// `WP_Font_Utils::sanitize_from_schema( $tree, $schema )`
    pub fn sanitize_from_schema<C: HookContext + EscapeContext + UrlContext>(
        ctx: &mut C,
        tree: &Value,
        schema: &Schema,
    ) -> Value {
        let (Value::Array(tree), Schema::Arr(_)) = (tree, schema) else {
            return Value::Array(PhpArray::new());
        };
        let mut tree = tree.clone();
        let keys: Vec<Key> = tree.iter().map(|(k, _)| k.clone()).collect();
        for k in keys {
            let value = tree.get(&k).cloned().unwrap_or(Value::Null);
            let Some(sub) = schema.get(&k) else {
                tree.remove(&k);
                continue;
            };
            let is_value_array = matches!(value, Value::Array(_));
            let is_schema_array = matches!(sub, Schema::Arr(_));
            if is_value_array && is_schema_array {
                if wp_is_numeric_array(&value) {
                    let Value::Array(items) = &value else {
                        unreachable!()
                    };
                    let first = sub.get(&Key::Int(0));
                    let mut rebuilt = items.clone();
                    for (item_key, item_value) in items.iter() {
                        let new = match first {
                            Some(inner @ Schema::Arr(_)) => {
                                Self::sanitize_from_schema(ctx, item_value, inner)
                            }
                            Some(other) => Self::apply_sanitizer(ctx, item_value, other),
                            None => Self::apply_sanitizer(ctx, item_value, &Schema::Null),
                        };
                        rebuilt.insert(item_key.clone(), new);
                    }
                    tree.insert(k.clone(), Value::Array(rebuilt));
                } else {
                    let nested = Self::sanitize_from_schema(ctx, &value, sub);
                    tree.insert(k.clone(), nested);
                }
            } else if !is_value_array && is_schema_array {
                tree.remove(&k);
            } else if !is_schema_array {
                let new = Self::apply_sanitizer(ctx, &value, sub);
                tree.insert(k.clone(), new);
            }
            if tree.get(&k).is_none_or(php_empty) {
                tree.remove(&k);
            }
        }
        Value::Array(tree)
    }

    /// `WP_Font_Utils::apply_sanitizer( $value, $sanitizer )`
    pub fn apply_sanitizer<C: HookContext + EscapeContext + UrlContext>(
        ctx: &mut C,
        value: &Value,
        sanitizer: &Schema,
    ) -> Value {
        let Schema::Func(func) = sanitizer else {
            return value.clone();
        };
        match func {
            Sanitizer::SanitizeTextField => text_field(ctx, value),
            Sanitizer::SanitizeTitle => title(ctx, value),
            Sanitizer::SanitizeUrl => {
                sanitize_url(ctx, value.clone(), Value::Null).unwrap_or(Value::String(Vec::new()))
            }
            Sanitizer::KebabSlug => {
                let slug = title(ctx, value).to_string_bytes();
                _wp_to_kebab_case(&slug).map_or(Value::Null, Value::String)
            }
            Sanitizer::FontFamily => Value::String(Self::sanitize_font_family(ctx, value)),
            Sanitizer::Src => match value {
                Value::Array(items) => {
                    let mut out = PhpArray::new();
                    for (k, item) in items.iter() {
                        out.insert(k.clone(), text_field(ctx, item));
                    }
                    Value::Array(out)
                }
                other => text_field(ctx, other),
            },
            Sanitizer::Strtoupper => Value::String(value.to_string_bytes().to_ascii_uppercase()),
        }
    }

    /// `WP_Font_Utils::get_allowed_font_mime_types()` on the pinned PHP 8.3.
    pub fn get_allowed_font_mime_types() -> PhpArray {
        let mut mimes = PhpArray::new();
        mimes.insert(key("otf"), s("application/vnd.ms-opentype"));
        mimes.insert(key("ttf"), s("font/sfnt"));
        mimes.insert(key("woff"), s("font/woff"));
        mimes.insert(key("woff2"), s("font/woff2"));
        mimes
    }
}

fn text_field<C: HookContext + EscapeContext>(ctx: &mut C, value: &Value) -> Value {
    sanitize_text_field(ctx, value.clone()).unwrap_or_else(|_| Value::String(Vec::new()))
}

fn title<C: HookContext + EscapeContext>(ctx: &mut C, value: &Value) -> Value {
    let bytes = value.to_string_bytes();
    sanitize_title::<C, ()>(ctx, &bytes, b"")
        .map_or_else(|_| Value::String(Vec::new()), Value::String)
}

fn replace_all(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i < haystack.len() {
        if haystack[i..].starts_with(needle) {
            out.extend_from_slice(replacement);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out
}

/// `mb_strtolower()` for UTF-8 input; invalid UTF-8 falls back to the byte-wise ASCII form.
fn mb_strtolower(input: &[u8]) -> Vec<u8> {
    match std::str::from_utf8(input) {
        Ok(text) => text.to_lowercase().into_bytes(),
        Err(_) => input.to_ascii_lowercase(),
    }
}

/// `preg_replace( '/,\s+/', ',', $elem )`
fn comma_space_collapse(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        out.push(input[i]);
        if input[i] == b',' {
            let mut j = i + 1;
            while j < input.len() && matches!(input[j], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
            {
                j += 1;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

// =========================================================================
// WP_Font_Face
// =========================================================================

const VALID_FONT_FACE_PROPERTIES: [&str; 14] = [
    "ascent-override",
    "descent-override",
    "font-display",
    "font-family",
    "font-stretch",
    "font-style",
    "font-weight",
    "font-variant",
    "font-feature-settings",
    "font-variation-settings",
    "line-gap-override",
    "size-adjust",
    "src",
    "unicode-range",
];

const VALID_FONT_DISPLAY: [&str; 5] = ["auto", "block", "fallback", "swap", "optional"];

pub struct FontFace;

impl FontFace {
    fn property_defaults() -> PhpArray {
        let mut defaults = PhpArray::new();
        defaults.insert(key("font-family"), s(""));
        defaults.insert(key("font-style"), s("normal"));
        defaults.insert(key("font-weight"), s("400"));
        defaults.insert(key("font-display"), s("fallback"));
        defaults
    }

    /// `WP_Font_Face::generate_and_print( array $fonts )`; returns what the method echoes.
    pub fn generate_and_print<C: HookContext + EscapeContext>(
        ctx: &mut C,
        fonts: &PhpArray,
        notices: &mut Vec<DoingItWrong>,
    ) -> Vec<u8> {
        let fonts = Self::validate_fonts(ctx, fonts, notices);
        if fonts.is_empty() {
            return Vec::new();
        }
        let css = Self::get_css(&fonts);
        let css = strip_all_tags::<()>(&Value::String(css), false).unwrap_or_default();
        if css.is_empty() || css == b"0" {
            return Vec::new();
        }
        let mut processor = TagProcessor::new(b"<style class=\"wp-fonts-local\"></style>".to_vec());
        processor.next_tag(None);
        let mut text = b"\n".to_vec();
        text.extend_from_slice(&css);
        text.push(b'\n');
        processor.set_modifiable_text(&text);
        let mut out = processor.get_updated_html();
        out.push(b'\n');
        out
    }

    /// `WP_Font_Face::validate_fonts( array $fonts )`
    pub fn validate_fonts<C: HookContext>(
        ctx: &mut C,
        fonts: &PhpArray,
        notices: &mut Vec<DoingItWrong>,
    ) -> PhpArray {
        let mut validated = PhpArray::new();
        let mut index = 0i64;
        for (_, font_faces) in fonts.iter() {
            let Value::Array(font_faces) = font_faces else {
                continue;
            };
            for (_, font_face) in font_faces.iter() {
                let Value::Array(face) = font_face else {
                    continue;
                };
                let Some(face) = Self::validate_font_face_declarations(ctx, face, notices) else {
                    continue;
                };
                validated.insert(Key::Int(index), Value::Array(face));
                index += 1;
            }
        }
        validated
    }

    /// `WP_Font_Face::validate_font_face_declarations( array $font_face )`; `None` is `false`.
    pub fn validate_font_face_declarations<C: HookContext>(
        ctx: &mut C,
        font_face: &PhpArray,
        notices: &mut Vec<DoingItWrong>,
    ) -> Option<PhpArray> {
        const METHOD: &str = "WP_Font_Face::validate_font_face_declarations";
        let mut face = wp_parse_args(
            ctx,
            &Value::Array(font_face.clone()),
            &Value::Array(Self::property_defaults()),
        );
        let family = face
            .get(&key("font-family"))
            .cloned()
            .unwrap_or(Value::Null);
        if php_empty(&family) || !matches!(family, Value::String(_)) {
            warn(
                notices,
                METHOD,
                "Font font-family must be a non-empty string.".into(),
                "6.4.0",
            );
            return None;
        }
        let src = face.get(&key("src")).cloned().unwrap_or(Value::Null);
        if php_empty(&src) || !matches!(src, Value::String(_) | Value::Array(_)) {
            warn(
                notices,
                METHOD,
                "Font src must be a non-empty string or an array of strings.".into(),
                "6.4.0",
            );
            return None;
        }
        let sources: Vec<Value> = match &src {
            Value::Array(items) => items.iter().map(|(_, v)| v.clone()).collect(),
            other => vec![other.clone()],
        };
        for item in &sources {
            if php_empty(item) || !matches!(item, Value::String(_)) {
                warn(
                    notices,
                    METHOD,
                    "Each font src must be a non-empty string.".into(),
                    "6.4.0",
                );
                return None;
            }
        }
        let weight = face
            .get(&key("font-weight"))
            .cloned()
            .unwrap_or(Value::Null);
        if !matches!(weight, Value::String(_) | Value::Int(_)) {
            warn(
                notices,
                METHOD,
                "Font font-weight must be a properly formatted string or integer.".into(),
                "6.4.0",
            );
            return None;
        }
        let display_valid = match face.get(&key("font-display")) {
            Some(Value::String(d)) => VALID_FONT_DISPLAY
                .iter()
                .any(|v| v.as_bytes() == d.as_slice()),
            _ => false,
        };
        if !display_valid {
            face.insert(key("font-display"), s("fallback"));
        }
        let keys: Vec<Key> = face.iter().map(|(k, _)| k.clone()).collect();
        for k in keys {
            let valid = matches!(&k, Key::String(name)
                if VALID_FONT_FACE_PROPERTIES.iter().any(|p| p.as_bytes() == name.as_slice()));
            if !valid {
                face.remove(&k);
            }
        }
        Some(face)
    }

    /// `WP_Font_Face::get_css( $font_faces )`
    pub fn get_css(font_faces: &PhpArray) -> Vec<u8> {
        let mut css = Vec::new();
        for (_, face) in font_faces.iter() {
            let Value::Array(face) = face else {
                continue;
            };
            let face = Self::order_src(face);
            css.extend_from_slice(b"@font-face{");
            css.extend_from_slice(&Self::build_font_face_css(&face));
            css.extend_from_slice(b"}\n");
        }
        while css.last() == Some(&b'\n') {
            css.pop();
        }
        css
    }

    /// `WP_Font_Face::order_src( array $font_face )`
    pub fn order_src(font_face: &PhpArray) -> PhpArray {
        let mut face = font_face.clone();
        let urls: Vec<Value> = match face.get(&key("src")) {
            Some(Value::Array(items)) => items.iter().map(|(_, v)| v.clone()).collect(),
            Some(other) => vec![other.clone()],
            None => Vec::new(),
        };
        let mut by_format: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut ordered: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        for url in urls {
            let url = url.to_string_bytes();
            if trim_bytes(&url, None).starts_with(b"data:") {
                ordered.push((url, b"data".to_vec()));
                continue;
            }
            let format = pathinfo_extension(&url);
            if let Some(slot) = by_format.iter_mut().find(|(f, _)| *f == format) {
                slot.1 = url;
            } else {
                by_format.push((format, url));
            }
        }
        for (ext, format) in [
            (&b"woff2"[..], &b"woff2"[..]),
            (b"woff", b"woff"),
            (b"ttf", b"truetype"),
            (b"eot", b"embedded-opentype"),
            (b"otf", b"opentype"),
        ] {
            if let Some((_, url)) = by_format.iter().find(|(f, _)| f == ext)
                && !(url.is_empty() || url == b"0")
            {
                ordered.push((url.clone(), format.to_vec()));
            }
        }
        let mut list = PhpArray::new();
        for (i, (url, format)) in ordered.into_iter().enumerate() {
            let mut entry = PhpArray::new();
            entry.insert(key("url"), Value::String(url));
            entry.insert(key("format"), Value::String(format));
            list.insert(Key::Int(i as i64), Value::Array(entry));
        }
        face.insert(key("src"), Value::Array(list));
        face
    }

    /// `WP_Font_Face::build_font_face_css( array $font_face )`
    pub fn build_font_face_css(font_face: &PhpArray) -> Vec<u8> {
        let mut face = font_face.clone();
        let family = face
            .get(&key("font-family"))
            .map_or_else(Vec::new, Value::to_string_bytes);
        if family.contains(&b' ') && !family.contains(&b'"') && !family.contains(&b'\'') {
            let mut quoted = vec![b'"'];
            quoted.extend_from_slice(&family);
            quoted.push(b'"');
            face.insert(key("font-family"), Value::String(quoted));
        }
        let mut css = Vec::new();
        for (k, value) in face.iter() {
            let name = match k {
                Key::String(name) => name.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            let mut value = value.clone();
            if name == b"src"
                && let Value::Array(items) = &value
            {
                value = Value::String(Self::compile_src(items));
            }
            if name == b"font-variation-settings"
                && let Value::Array(items) = &value
            {
                value = Value::String(Self::compile_variations(items));
            }
            if !php_empty(&value) {
                css.extend_from_slice(&name);
                css.push(b':');
                css.extend_from_slice(&value.to_string_bytes());
                css.push(b';');
            }
        }
        css
    }

    /// `WP_Font_Face::compile_src( array $value )`
    pub fn compile_src(value: &PhpArray) -> Vec<u8> {
        let mut src = Vec::new();
        for (_, item) in value.iter() {
            let field = |name: &str| match item {
                Value::Array(a) => a
                    .get(&key(name))
                    .map_or_else(Vec::new, Value::to_string_bytes),
                _ => Vec::new(),
            };
            let (url, format) = (field("url"), field("format"));
            if format == b"data" {
                src.extend_from_slice(b", url(");
                src.extend_from_slice(&url);
                src.push(b')');
            } else {
                src.extend_from_slice(b", url('");
                src.extend_from_slice(&url);
                src.extend_from_slice(b"') format('");
                src.extend_from_slice(&format);
                src.extend_from_slice(b"')");
            }
        }
        // ltrim( $src, ', ' )
        let start = src
            .iter()
            .position(|b| *b != b',' && *b != b' ')
            .unwrap_or(src.len());
        src[start..].to_vec()
    }

    /// `WP_Font_Face::compile_variations( array $font_variation_settings )`
    pub fn compile_variations(settings: &PhpArray) -> Vec<u8> {
        let mut out = Vec::new();
        for (k, value) in settings.iter() {
            match k {
                Key::String(name) => out.extend_from_slice(name),
                Key::Int(n) => out.extend_from_slice(n.to_string().as_bytes()),
            }
            out.push(b' ');
            out.extend_from_slice(&value.to_string_bytes());
        }
        out
    }
}

/// `pathinfo( $path, PATHINFO_EXTENSION )`
fn pathinfo_extension(path: &[u8]) -> Vec<u8> {
    let mut end = path.len();
    while end > 0 && path[end - 1] == b'/' {
        end -= 1;
    }
    let trimmed = &path[..end];
    let base_start = trimmed
        .iter()
        .rposition(|b| *b == b'/')
        .map_or(0, |i| i + 1);
    let base = &trimmed[base_start..];
    base.iter()
        .rposition(|b| *b == b'.')
        .map_or_else(Vec::new, |i| base[i + 1..].to_vec())
}

// =========================================================================
// WP_Font_Collection
// =========================================================================

/// What `WP_Font_Collection` reaches out to: URL validation, HTTP and the site transient.
pub trait CollectionEnv {
    /// `wp_http_validate_url( $url )`; `None` is `false`.
    fn validate_url(&mut self, url: &[u8]) -> Option<Vec<u8>>;
    /// `wp_safe_remote_get( $url )` reduced to the status code and body; `None` is a `WP_Error`.
    fn safe_remote_get(&mut self, url: &[u8]) -> Option<(i64, Vec<u8>)>;
    /// `get_site_transient( $key )`; `None` is `false`.
    fn get_site_transient(&mut self, key: &[u8]) -> Option<Value>;
    /// `set_site_transient( $key, $value, $expiration )`
    fn set_site_transient(&mut self, key: &[u8], value: &Value, expiration: i64);
}

#[derive(Debug, Clone, PartialEq)]
pub enum CollectionData {
    Data(PhpArray),
    Error(FontError),
}

#[derive(Debug, Clone)]
pub struct FontCollection {
    pub slug: Vec<u8>,
    data: CollectionData,
    src: Option<Vec<u8>>,
}

fn collection_schema() -> Schema {
    use Sanitizer::*;
    let func = |f| Schema::Func(f);
    let arr = |entries: Vec<(&str, Schema)>| {
        Schema::Arr(entries.into_iter().map(|(k, v)| (key(k), v)).collect())
    };
    let list = |inner: Schema| Schema::Arr(vec![(Key::Int(0), inner)]);
    let font_face = arr(vec![
        ("fontFamily", func(SanitizeTextField)),
        ("fontStyle", func(SanitizeTextField)),
        ("fontWeight", func(SanitizeTextField)),
        ("src", func(Src)),
        ("preview", func(SanitizeUrl)),
        ("fontDisplay", func(SanitizeTextField)),
        ("fontStretch", func(SanitizeTextField)),
        ("ascentOverride", func(SanitizeTextField)),
        ("descentOverride", func(SanitizeTextField)),
        ("fontVariant", func(SanitizeTextField)),
        ("fontFeatureSettings", func(SanitizeTextField)),
        ("fontVariationSettings", func(SanitizeTextField)),
        ("lineGapOverride", func(SanitizeTextField)),
        ("sizeAdjust", func(SanitizeTextField)),
        ("unicodeRange", func(SanitizeTextField)),
    ]);
    let family_settings = arr(vec![
        ("name", func(SanitizeTextField)),
        ("slug", func(KebabSlug)),
        ("fontFamily", func(FontFamily)),
        ("preview", func(SanitizeUrl)),
        ("fontFace", list(font_face)),
    ]);
    let family = arr(vec![
        ("font_family_settings", family_settings),
        ("categories", list(func(SanitizeTitle))),
    ]);
    arr(vec![
        ("name", func(SanitizeTextField)),
        ("description", func(SanitizeTextField)),
        ("font_families", list(family)),
        (
            "categories",
            list(arr(vec![
                ("name", func(SanitizeTextField)),
                ("slug", func(SanitizeTitle)),
            ])),
        ),
    ])
}

impl FontCollection {
    /// `WP_Font_Collection::__construct( string $slug, array $args )`
    pub fn new<C: HookContext + EscapeContext + UrlContext>(
        ctx: &mut C,
        slug: &[u8],
        args: &PhpArray,
        notices: &mut Vec<DoingItWrong>,
    ) -> Self {
        let clean = title(ctx, &Value::String(slug.to_vec())).to_string_bytes();
        let mut this = Self {
            slug: clean,
            data: CollectionData::Data(PhpArray::new()),
            src: None,
        };
        if this.slug != slug {
            warn(
                notices,
                "WP_Font_Collection::__construct",
                format!(
                    "Font collection slug \"{}\" is not valid. Slugs must use only alphanumeric characters, dashes, and underscores.",
                    String::from_utf8_lossy(slug)
                ),
                "6.5.0",
            );
        }
        let mut args = args.clone();
        let mut required: Vec<&str> = vec!["name", "font_families"];
        if let Some(Value::String(src)) = args.get(&key("font_families")).cloned() {
            this.src = Some(src);
            args.remove(&key("font_families"));
            required = vec!["name"];
        }
        this.data = this.sanitize_and_validate_data(ctx, &Value::Array(args), &required, notices);
        this
    }

    /// `WP_Font_Collection::get_data()`
    pub fn get_data<C: HookContext + EscapeContext + UrlContext, E: CollectionEnv>(
        &mut self,
        ctx: &mut C,
        env: &mut E,
        notices: &mut Vec<DoingItWrong>,
    ) -> CollectionData {
        if let CollectionData::Error(e) = &self.data {
            return CollectionData::Error(e.clone());
        }
        if let Some(src) = self.src.clone() {
            self.data = self.load_from_json(ctx, env, &src, notices);
        }
        let CollectionData::Data(data) = &self.data else {
            return self.data.clone();
        };
        let mut defaults = PhpArray::new();
        defaults.insert(key("description"), s(""));
        defaults.insert(key("categories"), Value::Array(PhpArray::new()));
        CollectionData::Data(wp_parse_args(
            ctx,
            &Value::Array(data.clone()),
            &Value::Array(defaults),
        ))
    }

    /// `WP_Font_Collection::load_from_json( $file_or_url )`
    pub fn load_from_json<C: HookContext + EscapeContext + UrlContext, E: CollectionEnv>(
        &mut self,
        ctx: &mut C,
        env: &mut E,
        file_or_url: &[u8],
        notices: &mut Vec<DoingItWrong>,
    ) -> CollectionData {
        let url = env.validate_url(file_or_url);
        let file = std::str::from_utf8(file_or_url)
            .ok()
            .filter(|p| !p.is_empty() && std::fs::metadata(p).is_ok())
            .and_then(|p| std::fs::canonicalize(p).ok())
            .and_then(|p| p.to_str().map(|v| v.as_bytes().to_vec()))
            .map(|b| wprs_php::functions_php::wp_normalize_path(&b));
        if url.is_none() && file.is_none() {
            let message = "Font collection JSON file is invalid or does not exist.";
            warn(
                notices,
                "WP_Font_Collection::load_from_json",
                message.into(),
                "6.5.0",
            );
            return CollectionData::Error(FontError::new("font_collection_json_missing", message));
        }
        let loaded = match (&url, &file) {
            (Some(url), _) => self.load_from_url(ctx, env, url, notices),
            (None, Some(file)) => self.load_from_file(ctx, file, notices),
            (None, None) => unreachable!(),
        };
        let CollectionData::Data(loaded) = loaded else {
            return loaded;
        };
        let current = match &self.data {
            CollectionData::Data(d) => d.clone(),
            CollectionData::Error(_) => PhpArray::new(),
        };
        let mut data = PhpArray::new();
        data.insert(
            key("name"),
            current.get(&key("name")).cloned().unwrap_or(Value::Null),
        );
        data.insert(
            key("font_families"),
            loaded
                .get(&key("font_families"))
                .cloned()
                .unwrap_or(Value::Null),
        );
        for field in ["description", "categories"] {
            if let Some(v) = current.get(&key(field))
                && *v != Value::Null
            {
                data.insert(key(field), v.clone());
            }
        }
        CollectionData::Data(data)
    }

    /// `WP_Font_Collection::load_from_file( $file )`
    pub fn load_from_file<C: HookContext + EscapeContext + UrlContext>(
        &mut self,
        ctx: &mut C,
        file: &[u8],
        notices: &mut Vec<DoingItWrong>,
    ) -> CollectionData {
        let decoded = std::str::from_utf8(file)
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| json_decode_bytes(&bytes, true).ok())
            .unwrap_or(Value::Null);
        if php_empty(&decoded) {
            return CollectionData::Error(FontError::new(
                "font_collection_decode_error",
                "Error decoding the font collection JSON file contents.",
            ));
        }
        self.sanitize_and_validate_data(ctx, &decoded, &["font_families"], notices)
    }

    /// `WP_Font_Collection::load_from_url( $url )`
    pub fn load_from_url<C: HookContext + EscapeContext + UrlContext, E: CollectionEnv>(
        &mut self,
        ctx: &mut C,
        env: &mut E,
        url: &[u8],
        notices: &mut Vec<DoingItWrong>,
    ) -> CollectionData {
        let mut transient_key = b"wp_font_collection_url_".to_vec();
        transient_key.extend_from_slice(url);
        transient_key.truncate(167);
        if let Some(cached) = env.get_site_transient(&transient_key) {
            return match cached {
                Value::Array(a) => CollectionData::Data(a),
                _ => CollectionData::Data(PhpArray::new()),
            };
        }
        let Some((code, body)) = env.safe_remote_get(url) else {
            return CollectionData::Error(request_error(url));
        };
        if code != 200 {
            return CollectionData::Error(request_error(url));
        }
        let decoded = json_decode_bytes(&body, true).unwrap_or(Value::Null);
        if php_empty(&decoded) {
            return CollectionData::Error(FontError::new(
                "font_collection_decode_error",
                "Error decoding the font collection data from the HTTP response JSON.",
            ));
        }
        let data = self.sanitize_and_validate_data(ctx, &decoded, &["font_families"], notices);
        if let CollectionData::Data(d) = &data {
            env.set_site_transient(&transient_key, &Value::Array(d.clone()), 86400);
        }
        data
    }

    /// `WP_Font_Collection::sanitize_and_validate_data( $data, $required_properties )`
    pub fn sanitize_and_validate_data<C: HookContext + EscapeContext + UrlContext>(
        &self,
        ctx: &mut C,
        data: &Value,
        required_properties: &[&str],
        notices: &mut Vec<DoingItWrong>,
    ) -> CollectionData {
        let schema = Self::get_sanitization_schema();
        let sanitized = FontUtils::sanitize_from_schema(ctx, data, &schema);
        let Value::Array(sanitized) = sanitized else {
            return CollectionData::Data(PhpArray::new());
        };
        for property in required_properties {
            if sanitized.get(&key(property)).is_none_or(php_empty) {
                let message = format!(
                    "Font collection \"{}\" has missing or empty property: \"{}\".",
                    String::from_utf8_lossy(&self.slug),
                    property
                );
                warn(
                    notices,
                    "WP_Font_Collection::sanitize_and_validate_data",
                    message.clone(),
                    "6.5.0",
                );
                return CollectionData::Error(FontError::new(
                    "font_collection_missing_property",
                    message,
                ));
            }
        }
        CollectionData::Data(sanitized)
    }

    /// `WP_Font_Collection::get_sanitization_schema()`
    pub fn get_sanitization_schema() -> Schema {
        collection_schema()
    }
}

fn request_error(url: &[u8]) -> FontError {
    FontError::new(
        "font_collection_request_error",
        format!(
            "Error fetching the font collection data from \"{}\".",
            String::from_utf8_lossy(url)
        ),
    )
}

// =========================================================================
// WP_Font_Library
// =========================================================================

#[derive(Debug, Default)]
pub struct FontLibrary {
    collections: Vec<(Vec<u8>, FontCollection)>,
}

impl FontLibrary {
    /// `WP_Font_Library::get_instance()` over the request's singleton slot.
    pub fn get_instance(slot: &mut Option<FontLibrary>) -> &mut FontLibrary {
        slot.get_or_insert_with(FontLibrary::default)
    }

    /// `WP_Font_Library::register_font_collection( string $slug, array $args )`
    pub fn register_font_collection<C: HookContext + EscapeContext + UrlContext>(
        &mut self,
        ctx: &mut C,
        slug: &[u8],
        args: &PhpArray,
        notices: &mut Vec<DoingItWrong>,
    ) -> Result<&FontCollection, FontError> {
        let new_collection = FontCollection::new(ctx, slug, args, notices);
        if self.is_collection_registered(&new_collection.slug) {
            let message = format!(
                "Font collection with slug: \"{}\" is already registered.",
                String::from_utf8_lossy(&new_collection.slug)
            );
            warn(
                notices,
                "WP_Font_Library::register_font_collection",
                message.clone(),
                "6.5.0",
            );
            return Err(FontError::new(
                "font_collection_registration_error",
                message,
            ));
        }
        let slug = new_collection.slug.clone();
        if let Some(slot) = self.collections.iter_mut().find(|(k, _)| *k == slug) {
            slot.1 = new_collection;
        } else {
            self.collections.push((slug.clone(), new_collection));
        }
        Ok(&self
            .collections
            .iter()
            .find(|(k, _)| *k == slug)
            .expect("just registered")
            .1)
    }

    /// `WP_Font_Library::unregister_font_collection( string $slug )`
    pub fn unregister_font_collection(
        &mut self,
        slug: &[u8],
        notices: &mut Vec<DoingItWrong>,
    ) -> bool {
        if !self.is_collection_registered(slug) {
            warn(
                notices,
                "WP_Font_Library::unregister_font_collection",
                format!(
                    "Font collection \"{}\" not found.",
                    String::from_utf8_lossy(slug)
                ),
                "6.5.0",
            );
            return false;
        }
        self.collections.retain(|(k, _)| k != slug);
        true
    }

    /// `WP_Font_Library::is_collection_registered( string $slug )`
    pub fn is_collection_registered(&self, slug: &[u8]) -> bool {
        self.collections.iter().any(|(k, _)| k == slug)
    }

    /// `WP_Font_Library::get_font_collections()`
    pub fn get_font_collections(&self) -> &[(Vec<u8>, FontCollection)] {
        &self.collections
    }

    /// `WP_Font_Library::get_font_collection( string $slug )`
    pub fn get_font_collection(&mut self, slug: &[u8]) -> Option<&mut FontCollection> {
        self.collections
            .iter_mut()
            .find(|(k, _)| k == slug)
            .map(|(_, c)| c)
    }
}

// =========================================================================
// WP_Font_Face_Resolver (settings parsing)
// =========================================================================

pub struct FontFaceResolver;

impl FontFaceResolver {
    /// `WP_Font_Face_Resolver::parse_settings( array $settings )`
    pub fn parse_settings(
        settings: &PhpArray,
        mut get_theme_file_uri: impl FnMut(&[u8]) -> Vec<u8>,
    ) -> PhpArray {
        let mut fonts = PhpArray::new();
        let mut index = 0i64;
        let families = match settings.get(&key("typography")) {
            Some(Value::Array(t)) => match t.get(&key("fontFamilies")) {
                Some(Value::Array(f)) => f.clone(),
                _ => PhpArray::new(),
            },
            _ => PhpArray::new(),
        };
        for (_, font_families) in families.iter() {
            let Value::Array(font_families) = font_families else {
                continue;
            };
            for (_, definition) in font_families.iter() {
                let Value::Array(definition) = definition else {
                    continue;
                };
                let face = definition
                    .get(&key("fontFace"))
                    .cloned()
                    .unwrap_or(Value::Null);
                if php_empty(&face) {
                    continue;
                }
                let family = definition
                    .get(&key("fontFamily"))
                    .cloned()
                    .unwrap_or(Value::Null);
                if php_empty(&family) {
                    continue;
                }
                let name =
                    Self::maybe_parse_name_from_comma_separated_list(&family.to_string_bytes());
                if name.is_empty() || name == b"0" {
                    continue;
                }
                let Value::Array(face) = face else {
                    continue;
                };
                let converted =
                    Self::convert_font_face_properties(&face, &name, &mut get_theme_file_uri);
                fonts.insert(Key::Int(index), Value::Array(converted));
                index += 1;
            }
        }
        fonts
    }

    /// `WP_Font_Face_Resolver::maybe_parse_name_from_comma_separated_list( $font_family )`
    pub fn maybe_parse_name_from_comma_separated_list(font_family: &[u8]) -> Vec<u8> {
        let first = if font_family.contains(&b',') {
            font_family.split(|b| *b == b',').next().unwrap_or(b"")
        } else {
            font_family
        };
        trim_bytes(first, Some(b"\"'"))
    }

    /// `WP_Font_Face_Resolver::convert_font_face_properties( array $font_face_definition, $font_family_property )`
    pub fn convert_font_face_properties(
        font_face_definition: &PhpArray,
        font_family_property: &[u8],
        get_theme_file_uri: &mut impl FnMut(&[u8]) -> Vec<u8>,
    ) -> PhpArray {
        let mut converted = PhpArray::new();
        let mut index = 0i64;
        for (_, font_face) in font_face_definition.iter() {
            let Value::Array(face) = font_face else {
                continue;
            };
            let mut face = face.clone();
            face.insert(
                key("font-family"),
                Value::String(font_family_property.to_vec()),
            );
            if let Some(src) = face.get(&key("src")).cloned()
                && !php_empty(&src)
            {
                let src_list = match src {
                    Value::Array(a) => a,
                    other => {
                        let mut a = PhpArray::new();
                        a.insert(Key::Int(0), other);
                        a
                    }
                };
                face.insert(
                    key("src"),
                    Value::Array(Self::to_theme_file_uri(&src_list, get_theme_file_uri)),
                );
            }
            let face = Self::to_kebab_case(&face);
            converted.insert(Key::Int(index), Value::Array(face));
            index += 1;
        }
        converted
    }

    /// `WP_Font_Face_Resolver::to_theme_file_uri( array $src )`
    pub fn to_theme_file_uri(
        src: &PhpArray,
        get_theme_file_uri: &mut impl FnMut(&[u8]) -> Vec<u8>,
    ) -> PhpArray {
        let placeholder = b"file:./";
        let mut out = src.clone();
        for (k, url) in src.iter() {
            let url = url.to_string_bytes();
            if !url.starts_with(placeholder) {
                continue;
            }
            let file = replace_all(&url, placeholder, b"");
            out.insert(k.clone(), Value::String(get_theme_file_uri(&file)));
        }
        out
    }

    /// `WP_Font_Face_Resolver::to_kebab_case( array $data )`
    pub fn to_kebab_case(data: &PhpArray) -> PhpArray {
        let mut out = data.clone();
        for (k, value) in data.iter() {
            let name = match k {
                Key::String(name) => name.clone(),
                Key::Int(n) => n.to_string().into_bytes(),
            };
            let kebab = _wp_to_kebab_case(&name).unwrap_or_default();
            let kebab_key = Key::from_bytes(kebab.clone());
            out.insert(kebab_key.clone(), value.clone());
            if kebab != name {
                out.remove(k);
            }
        }
        out
    }
}
