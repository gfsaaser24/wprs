//! Port of the 9 remaining functions in `wp-includes/fonts.php`.

use std::collections::BTreeMap;
use wprs_hooks::{HookContext, apply_filters};
use wprs_php::{Key, PhpArray, Value};

use crate::class_wp_font_face_resolver::get_fonts_from_style_variations;
use crate::{ThemeContext, ThemeError};

/// Font directory info returned by `wp_font_dir()` / `wp_get_font_dir()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontDir {
    pub path: String,
    pub url: String,
    pub subdir: String,
    pub basedir: String,
    pub baseurl: String,
    pub error: bool,
}

impl FontDir {
    pub fn to_php_array(&self) -> PhpArray {
        let mut a = PhpArray::new();
        for (k, v) in [
            ("path", self.path.as_str()),
            ("url", self.url.as_str()),
            ("subdir", self.subdir.as_str()),
            ("basedir", self.basedir.as_str()),
            ("baseurl", self.baseurl.as_str()),
        ] {
            a.insert(
                Key::from_bytes(k.as_bytes().to_vec()),
                Value::String(v.as_bytes().to_vec()),
            );
        }
        a.insert(Key::from_bytes(b"error".to_vec()), Value::Bool(self.error));
        a
    }

    pub fn from_php_array(a: &PhpArray) -> Self {
        let get_s = |k: &str| -> String {
            a.get(&Key::from_bytes(k.as_bytes().to_vec()))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default()
        };
        let err = a
            .get(&Key::from_bytes(b"error".to_vec()))
            .is_some_and(Value::to_bool);
        Self {
            path: get_s("path"),
            url: get_s("url"),
            subdir: get_s("subdir"),
            basedir: get_s("basedir"),
            baseurl: get_s("baseurl"),
            error: err,
        }
    }
}

/// `_wp_filter_font_directory( $font_dir )`
pub fn filter_font_directory<C: HookContext>(
    ctx: &mut C,
    upload_basedir: &str,
    upload_baseurl: &str,
) -> FontDir {
    let base_dir = upload_basedir.trim_end_matches('/');
    let base_url = upload_baseurl.trim_end_matches('/');
    let dir = FontDir {
        path: format!("{base_dir}/fonts"),
        url: format!("{base_url}/fonts"),
        subdir: String::new(),
        basedir: format!("{base_dir}/fonts"),
        baseurl: format!("{base_url}/fonts"),
        error: false,
    };
    if ctx.hooks().doing_action(Some("font_dir")) {
        return dir;
    }
    let filtered = apply_filters(ctx, "font_dir", Value::Array(dir.to_php_array()), &[]);
    if let Value::Array(arr) = filtered {
        FontDir::from_php_array(&arr)
    } else {
        dir
    }
}

/// `wp_font_dir( $create_dir = true )`
pub fn wp_font_dir<C: HookContext>(
    ctx: &mut C,
    upload_basedir: &str,
    upload_baseurl: &str,
    _create_dir: bool,
) -> FontDir {
    filter_font_directory(ctx, upload_basedir, upload_baseurl)
}

/// `wp_get_font_dir()`
pub fn wp_get_font_dir<C: HookContext>(
    ctx: &mut C,
    upload_basedir: &str,
    upload_baseurl: &str,
) -> FontDir {
    wp_font_dir(ctx, upload_basedir, upload_baseurl, false)
}

/// Registered font collection metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontCollectionEntry {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub categories: Vec<(String, String)>,
}

/// Simple Font Library collection registry backing `wp_register_font_collection` /
/// `wp_unregister_font_collection` / `_wp_register_default_font_collections`.
#[derive(Debug, Clone, Default)]
pub struct FontCollectionRegistry {
    collections: BTreeMap<String, FontCollectionEntry>,
}

impl FontCollectionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// `wp_register_font_collection( string $slug, array $args )`
    pub fn register_font_collection(
        &mut self,
        slug: &str,
        name: &str,
        description: &str,
        categories: Vec<(String, String)>,
    ) -> Result<&FontCollectionEntry, String> {
        if slug.is_empty() || name.is_empty() {
            return Err("Font collection slug and name must be non-empty.".to_string());
        }
        if self.collections.contains_key(slug) {
            return Err(format!("Font collection '{slug}' is already registered."));
        }
        self.collections.insert(
            slug.to_string(),
            FontCollectionEntry {
                slug: slug.to_string(),
                name: name.to_string(),
                description: description.to_string(),
                categories,
            },
        );
        Ok(&self.collections[slug])
    }

    /// `wp_unregister_font_collection( string $slug )`
    pub fn unregister_font_collection(&mut self, slug: &str) -> bool {
        self.collections.remove(slug).is_some()
    }

    pub fn get(&self, slug: &str) -> Option<&FontCollectionEntry> {
        self.collections.get(slug)
    }

    /// `_wp_register_default_font_collections()`
    pub fn register_default_font_collections(&mut self) {
        let _ = self.register_font_collection(
            "google-fonts",
            "Google Fonts",
            "Install from Google Fonts. Fonts are copied to and served from your site.",
            vec![
                ("Sans Serif".to_string(), "sans-serif".to_string()),
                ("Display".to_string(), "display".to_string()),
                ("Serif".to_string(), "serif".to_string()),
                ("Handwriting".to_string(), "handwriting".to_string()),
                ("Monospace".to_string(), "monospace".to_string()),
            ],
        );
    }
}

/// `wp_print_font_faces_from_style_variations()` — resolves variation fonts from active theme.
pub fn get_style_variation_fonts<C: ThemeContext>(ctx: &mut C) -> Result<Value, ThemeError> {
    Ok(Value::Array(get_fonts_from_style_variations(ctx)?))
}

/// `_wp_after_delete_font_family( $post_id, $post )` — returns child font face IDs to delete.
pub fn after_delete_font_family_targets(post_type: &str, child_face_ids: &[u64]) -> Vec<u64> {
    if post_type != "wp_font_family" {
        return Vec::new();
    }
    child_face_ids.to_vec()
}

/// `_wp_before_delete_font_face( $post_id, $post )` — returns font file paths to unlink.
pub fn before_delete_font_face_paths(
    post_type: &str,
    font_basedir: &str,
    font_files: &[&str],
) -> Vec<String> {
    if post_type != "wp_font_face" {
        return Vec::new();
    }
    let dir = font_basedir.trim_end_matches('/');
    font_files.iter().map(|f| format!("{dir}/{f}")).collect()
}
