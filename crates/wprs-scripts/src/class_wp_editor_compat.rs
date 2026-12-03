//! Remaining `_WP_Editors` methods (`wp-includes/class-wp-editor.php`):
//! `__construct`, `editor`, `editor_settings`, `enqueue_scripts`,
//! `enqueue_default_editor`, `force_uncompressed_tinymce`, `editor_js`, `wp_link_query`.

use std::collections::BTreeMap;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

/// Lightweight state & methods for `_WP_Editors` (`wp-includes/class-wp-editor.php`).
#[derive(Debug, Clone, Default)]
pub struct WpEditorsCompat {
    pub has_tinymce: bool,
    pub has_quicktags: bool,
    pub has_medialib: bool,
    pub plugins: Vec<String>,
    pub qt_buttons: Vec<String>,
    pub mce_settings: BTreeMap<String, BTreeMap<String, String>>,
    pub qt_settings: BTreeMap<String, BTreeMap<String, String>>,
    pub enqueued_scripts: Vec<&'static str>,
    pub enqueued_styles: Vec<&'static str>,
    pub forced_uncompressed: bool,
}

impl WpEditorsCompat {
    /// `_WP_Editors::__construct()` (private in PHP; non-instantiable utility class)
    pub fn new() -> Self {
        Self::default()
    }

    /// `_WP_Editors::enqueue_scripts( $default_scripts = false )`
    pub fn enqueue_scripts<C: HookContext>(&mut self, ctx: &mut C, default_scripts: bool) {
        self.enqueued_scripts.clear();
        self.enqueued_styles.clear();

        if default_scripts || self.has_tinymce {
            self.enqueued_scripts.push("editor");
        }
        if default_scripts || self.has_quicktags {
            self.enqueued_scripts.push("quicktags");
            self.enqueued_styles.push("buttons");
        }
        if default_scripts
            || self.plugins.iter().any(|p| p == "wplink")
            || self.qt_buttons.iter().any(|b| b == "link")
        {
            self.enqueued_scripts.push("wplink");
            self.enqueued_scripts.push("jquery-ui-autocomplete");
        }
        if self.has_medialib {
            self.enqueued_scripts.push("thickbox");
            self.enqueued_scripts.push("media-upload");
            self.enqueued_scripts.push("wp-embed");
        } else if default_scripts {
            self.enqueued_scripts.push("media-upload");
        }

        let mut to_load = PhpArray::new();
        to_load.insert(
            Key::from_bytes(b"tinymce".to_vec()),
            Value::Bool(default_scripts || self.has_tinymce),
        );
        to_load.insert(
            Key::from_bytes(b"quicktags".to_vec()),
            Value::Bool(default_scripts || self.has_quicktags),
        );
        do_action(ctx, "wp_enqueue_editor", &[Value::Array(to_load)]);
    }

    /// `_WP_Editors::enqueue_default_editor()`
    pub fn enqueue_default_editor<C: HookContext>(
        &mut self,
        ctx: &mut C,
        is_admin: bool,
    ) -> Vec<(&'static str, &'static str, i64)> {
        if ctx.hooks().did_action("wp_enqueue_editor") > 0 {
            return Vec::new();
        }
        self.enqueue_scripts(ctx, true);
        self.enqueued_styles.push("editor-buttons");
        let hook = if is_admin {
            "admin_print_footer_scripts"
        } else {
            "wp_print_footer_scripts"
        };
        vec![
            (hook, "_WP_Editors::force_uncompressed_tinymce", 1),
            (hook, "_WP_Editors::print_default_editor_scripts", 45),
        ]
    }

    /// `_WP_Editors::force_uncompressed_tinymce()`
    pub fn force_uncompressed_tinymce(&mut self) -> bool {
        let has_custom_theme = self
            .mce_settings
            .values()
            .any(|init| init.get("theme_url").is_some_and(|u| !u.is_empty()));
        if !has_custom_theme {
            return false;
        }
        self.forced_uncompressed = true;
        true
    }

    /// `_WP_Editors::editor_settings( $editor_id, $set )`
    pub fn editor_settings<C: HookContext>(
        &mut self,
        ctx: &mut C,
        editor_id: &str,
        tinymce: bool,
        quicktags: bool,
    ) {
        if tinymce {
            let mut init = BTreeMap::new();
            init.insert("selector".to_string(), format!("#{editor_id}"));
            let _ = apply_filters(
                ctx,
                "tiny_mce_before_init",
                Value::Array(PhpArray::new()),
                &[Value::String(editor_id.as_bytes().to_vec())],
            );
            self.mce_settings.insert(editor_id.to_string(), init);
        }
        if quicktags {
            let mut qt = BTreeMap::new();
            qt.insert("id".to_string(), editor_id.to_string());
            let _ = apply_filters(
                ctx,
                "quicktags_settings",
                Value::Array(PhpArray::new()),
                &[Value::String(editor_id.as_bytes().to_vec())],
            );
            self.qt_settings.insert(editor_id.to_string(), qt);
        }
    }

    /// `_WP_Editors::editor( $content, $editor_id, $settings = array() )`
    ///
    /// Renders the minimal textarea-mode editor wrapper matching WP's HTML structure
    /// when both `tinymce` and `quicktags` are disabled.
    pub fn editor<C: HookContext>(
        &mut self,
        ctx: &mut C,
        content: &str,
        editor_id: &str,
        textarea_rows: usize,
        textarea_name: &str,
    ) -> String {
        let filtered_content = apply_filters(
            ctx,
            "the_editor_content",
            Value::String(content.as_bytes().to_vec()),
            &[Value::String(b"html".to_vec())],
        );
        let content_str = String::from_utf8_lossy(&filtered_content.to_string_bytes()).into_owned();
        let textarea = format!(
            "<textarea class=\"wp-editor-area\" rows=\"{textarea_rows}\" autocomplete=\"off\" cols=\"40\" name=\"{textarea_name}\" id=\"{editor_id}\">{content_str}</textarea>"
        );
        let editor_html = format!(
            "<div id=\"wp-{editor_id}-wrap\" class=\"wp-core-ui wp-editor-wrap html-active\"><div id=\"wp-{editor_id}-editor-container\" class=\"wp-editor-container\">{textarea}</div>\n</div>\n\n"
        );
        let filtered = apply_filters(
            ctx,
            "the_editor",
            Value::String(editor_html.into_bytes()),
            &[],
        );
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }

    /// `_WP_Editors::editor_js()`
    pub fn editor_js<C: HookContext>(&self, ctx: &mut C) -> String {
        let mut out = String::new();
        if !self.mce_settings.is_empty() {
            do_action(ctx, "before_wp_tiny_mce", &[Value::Array(PhpArray::new())]);
            out.push_str("<script type=\"text/javascript\">\n");
            out.push_str("tinyMCEPreInit = {\n");
            out.push_str("};\n</script>\n");
            do_action(ctx, "after_wp_tiny_mce", &[Value::Array(PhpArray::new())]);
        }
        out
    }

    /// `_WP_Editors::wp_link_query( $args = array() )`
    pub fn wp_link_query<C: HookContext>(
        ctx: &mut C,
        search: Option<&str>,
        pagenum: usize,
        candidates: &[(i64, String, String, String)],
    ) -> Option<Vec<(i64, String, String, String)>> {
        let page = pagenum.max(1);
        let offset = if page > 1 { 20 * (page - 1) } else { 0 };
        let mut query = PhpArray::new();
        query.insert(
            Key::from_bytes(b"post_status".to_vec()),
            Value::String(b"publish".to_vec()),
        );
        query.insert(Key::from_bytes(b"posts_per_page".to_vec()), Value::Int(20));
        query.insert(
            Key::from_bytes(b"offset".to_vec()),
            Value::Int(offset as i64),
        );
        if let Some(s) = search {
            query.insert(
                Key::from_bytes(b"s".to_vec()),
                Value::String(s.as_bytes().to_vec()),
            );
        }
        let filtered_q = apply_filters(ctx, "wp_link_query_args", Value::Array(query), &[]);

        let mut results: Vec<(i64, String, String, String)> = candidates
            .iter()
            .filter(|(_, title, _, _)| match search {
                Some(s) if !s.is_empty() => {
                    title.to_ascii_lowercase().contains(&s.to_ascii_lowercase())
                }
                _ => true,
            })
            .skip(offset)
            .take(20)
            .cloned()
            .collect();

        let _ = apply_filters(
            ctx,
            "wp_link_query",
            Value::Array(PhpArray::new()),
            &[filtered_q],
        );

        if results.is_empty() {
            None
        } else {
            results.truncate(20);
            Some(results)
        }
    }
}
