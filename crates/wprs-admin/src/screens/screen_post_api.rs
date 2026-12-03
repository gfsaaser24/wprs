//! Ports of remaining `WP_Screen` methods (`wp-admin/includes/class-wp-screen.php`),
//! `wp-admin/includes/post.php` helpers, `wp-admin/includes/template.php` helpers,
//! and `wp-admin/includes/misc.php` helpers.

use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::query_arg::add_query_arg;
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

use crate::admin::list_table::number as number_format_i18n;
use crate::admin::plugin_api::php_push;

const REMOVABLE_QUERY_ARGS: &[&str] = &[
    "activate",
    "activated",
    "admin_email_remind_later",
    "approved",
    "core-major-auto-updates-saved",
    "deactivate",
    "delete_count",
    "deleted",
    "disabled",
    "doing_wp_cron",
    "enabled",
    "error",
    "hotkeys_highlight_first",
    "hotkeys_highlight_last",
    "ids",
    "locked",
    "message",
    "same",
    "saved",
    "settings-updated",
    "skipped",
    "spammed",
    "trashed",
    "unspammed",
    "untrashed",
    "update",
    "updated",
    "wp-post-new-reload",
];

fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

fn esc_url_str<C: UrlContext + HookContext>(ctx: &mut C, s: &str) -> String {
    esc_url(
        ctx,
        Value::String(s.as_bytes().to_vec()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|b| php_string(&b))
    .unwrap_or_else(|_| s.to_owned())
}

fn rawurlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn strip_tags_simple(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_owned()
}

fn checked_attr(helper: &str, current: &str) -> &'static str {
    if helper == current {
        " checked='checked'"
    } else {
        ""
    }
}

/// Port of remaining `WP_Screen` methods (`wp-admin/includes/class-wp-screen.php`).
#[derive(Debug, Default)]
pub(crate) struct WpScreenExt {
    pub id: String,
    pub base: String,
    pub post_type: String,
    pub taxonomy: String,
    pub columns: i64,
    pub options: PhpArray,
    pub screen_settings: String,
    pub show_screen_options_cache: Option<bool>,
    pub old_compat_help: PhpArray,
    // Environment / globals
    pub column_headers: PhpArray,
    pub hidden_columns: PhpArray,
    pub has_meta_boxes: bool,
    pub meta_boxes_html: String,
    pub user_options: PhpArray,
    pub editor_expand: String,
    pub posts_list_mode: String,
    pub view_mode_post_types: Vec<String>,
    pub current_screen_set: bool,
    pub typenow: String,
    pub taxnow: String,
}

impl WpScreenExt {
    /// Port of `WP_Screen::__construct`.
    pub(crate) fn construct() -> Self {
        Self {
            editor_expand: "on".to_owned(),
            posts_list_mode: "list".to_owned(),
            view_mode_post_types: vec![
                "post".to_owned(),
                "page".to_owned(),
                "attachment".to_owned(),
            ],
            ..Default::default()
        }
    }

    /// Port of `WP_Screen::set_current_screen`.
    pub(crate) fn set_current_screen(&mut self) {
        self.current_screen_set = true;
        self.typenow = self.post_type.clone();
        self.taxnow = self.taxonomy.clone();
    }

    /// Port of `WP_Screen::add_old_compat_help`.
    pub(crate) fn add_old_compat_help(&mut self, screen_id: &str, help: &str) {
        self.old_compat_help.insert(
            Key::String(screen_id.as_bytes().to_vec()),
            Value::String(help.as_bytes().to_vec()),
        );
    }

    /// Port of `WP_Screen::get_columns`.
    pub(crate) fn get_columns(&self) -> i64 {
        self.columns
    }

    fn get_opt(&self, option: &str, key: Option<&str>) -> Option<Value> {
        let val = self.options.get(&Key::String(option.as_bytes().to_vec()))?;
        match key {
            None => Some(val.clone()),
            Some(k) => {
                if let Value::Array(arr) = val {
                    arr.get(&Key::String(k.as_bytes().to_vec())).cloned()
                } else {
                    None
                }
            }
        }
    }

    /// Port of `WP_Screen::show_screen_options`.
    pub(crate) fn show_screen_options(&mut self) -> bool {
        if let Some(cached) = self.show_screen_options_cache {
            return cached;
        }
        let mut show = self.has_meta_boxes
            || !self.column_headers.is_empty()
            || self.get_opt("per_page", None).is_some();

        self.screen_settings.clear();
        if self.base == "post" {
            let chk = checked_attr(&self.editor_expand, "on");
            self.screen_settings = format!(
                "<fieldset class=\"editor-expand hidden\"><legend>Additional settings</legend><label for=\"editor-expand-toggle\"><input type=\"checkbox\" id=\"editor-expand-toggle\"{chk} />Enable full-height editor and distraction-free functionality.</label></fieldset>"
            );
        }

        if !self.screen_settings.is_empty() || !self.options.is_empty() {
            show = true;
        }

        self.show_screen_options_cache = Some(show);
        show
    }

    /// Port of `WP_Screen::render_meta_boxes_preferences`.
    pub(crate) fn render_meta_boxes_preferences(&self) -> String {
        if !self.has_meta_boxes {
            return String::new();
        }
        format!(
            "\t\t<fieldset class=\"metabox-prefs\">\n\t\t<legend>Screen elements</legend>\n\t\t<p>\n\t\t\tSome screen elements can be shown or hidden by using the checkboxes.\t\t\tExpand or collapse the elements by clicking on their headings, and arrange them by dragging their headings or by clicking on the up and down arrows.\t\t</p>\n\t\t<div class=\"metabox-prefs-container\">\n\t\t{}\t\t</div>\n\t\t</fieldset>\n\t\t",
            self.meta_boxes_html
        )
    }

    /// Port of `WP_Screen::render_list_table_columns_preferences`.
    pub(crate) fn render_list_table_columns_preferences(&self) -> String {
        if self.column_headers.is_empty() {
            return String::new();
        }
        let legend = self
            .column_headers
            .get(&Key::String(b"_title".to_vec()))
            .filter(|v| v.to_bool())
            .map(php_string)
            .unwrap_or_else(|| "Columns".to_owned());

        let special = [
            "_title", "cb", "comment", "media", "name", "title", "username", "blogname",
        ];
        let hidden: Vec<String> = self
            .hidden_columns
            .iter()
            .map(|(_, v)| php_string(v))
            .collect();

        let mut out =
            format!("\t\t<fieldset class=\"metabox-prefs\">\n\t\t<legend>{legend}</legend>\n\t\t");
        for (k, v) in self.column_headers.iter() {
            let col = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            if special.contains(&col.as_str()) {
                continue;
            }
            let raw_title = php_string(v);
            if raw_title.is_empty() {
                continue;
            }
            let title = strip_tags_simple(&raw_title);
            let id = format!("{col}-hide");
            let chk = if !hidden.contains(&col) {
                " checked='checked'"
            } else {
                ""
            };
            out.push_str(&format!(
                "<label><input class=\"hide-column-tog\" name=\"{id}\" type=\"checkbox\" id=\"{id}\" value=\"{col}\"{chk} />{title}</label>\n"
            ));
        }
        out.push_str("\t\t</fieldset>\n\t\t");
        out
    }

    /// Port of `WP_Screen::render_screen_layout`.
    pub(crate) fn render_screen_layout<C: EscapeContext>(&self, ctx: &mut C) -> String {
        if self.get_opt("layout_columns", None).is_none() {
            return String::new();
        }
        let screen_layout_columns = self.get_columns();
        let num = self
            .get_opt("layout_columns", Some("max"))
            .map(|v| v.to_int())
            .unwrap_or(0);

        let mut out = String::from(
            "\t\t<fieldset class='columns-prefs'>\n\t\t<legend class=\"screen-layout\">Layout</legend>\n\t\t",
        );
        for i in 1..=num {
            let i_str = i.to_string();
            let i_esc = esc_attr_str(ctx, &i_str);
            let chk = if screen_layout_columns == i {
                " checked='checked'"
            } else {
                ""
            };
            let label = if i == 1 {
                format!("{} column", number_format_i18n(i))
            } else {
                format!("{} columns", number_format_i18n(i))
            };
            out.push_str(&format!(
                "\t\t\t<label class=\"columns-prefs-{i}\">\n\t\t\t<input type='radio' name='screen_columns' value='{i_esc}' {chk} />\n\t\t\t{label}\t\t\t</label>\n\t\t"
            ));
        }
        out.push_str("\t\t</fieldset>\n\t\t");
        out
    }

    /// Port of `WP_Screen::render_per_page_options`.
    pub(crate) fn render_per_page_options<C: EscapeContext>(&self, ctx: &mut C) -> String {
        if self.get_opt("per_page", None).is_none() {
            return String::new();
        }
        let per_page_label = self
            .get_opt("per_page", Some("label"))
            .map(|v| php_string(&v))
            .unwrap_or_else(|| "Number of items per page:".to_owned());

        let option = self
            .get_opt("per_page", Some("option"))
            .filter(|v| v.to_bool())
            .map(|v| php_string(&v))
            .unwrap_or_else(|| format!("{}_per_page", self.id).replace('-', "_"));

        let mut per_page = self
            .user_options
            .get(&Key::String(option.as_bytes().to_vec()))
            .map(|v| v.to_int())
            .unwrap_or(0);
        if per_page < 1 {
            per_page = self
                .get_opt("per_page", Some("default"))
                .map(|v| v.to_int())
                .unwrap_or(0);
            if per_page == 0 {
                per_page = 20;
            }
        }

        let opt_esc = esc_attr_str(ctx, &option);
        let pp_esc = esc_attr_str(ctx, &per_page.to_string());
        let mut out = String::from(
            "\t\t<fieldset class=\"screen-options\">\n\t\t<legend>Pagination</legend>\n\t\t\t",
        );
        if !per_page_label.is_empty() {
            out.push_str(&format!(
                "\t\t\t\t<label for=\"{opt_esc}\">{per_page_label}</label>\n\t\t\t\t<input type=\"number\" step=\"1\" min=\"1\" max=\"999\" class=\"screen-per-page small-text\" name=\"wp_screen_options[value]\"\n\t\t\t\t\tid=\"{opt_esc}\"\n\t\t\t\t\tvalue=\"{pp_esc}\" />\n\t\t\t"
            ));
        }
        out.push_str(&format!(
            "\t\t\t\t<input type=\"hidden\" name=\"wp_screen_options[option]\" value=\"{opt_esc}\" />\n\t\t</fieldset>\n\t\t"
        ));
        out
    }

    /// Port of `WP_Screen::render_view_mode`.
    pub(crate) fn render_view_mode(&self) -> String {
        if self.base != "edit" && self.base != "edit-comments" {
            return String::new();
        }
        if self.base == "edit" && !self.view_mode_post_types.contains(&self.post_type) {
            return String::new();
        }
        let mode = if self.posts_list_mode.is_empty() {
            "list"
        } else {
            self.posts_list_mode.as_str()
        };
        let list_chk = checked_attr("list", mode);
        let excerpt_chk = checked_attr("excerpt", mode);
        format!(
            "\t\t<fieldset class=\"metabox-prefs view-mode\">\n\t\t\t<legend>View mode</legend>\n\t\t\t<label for=\"list-view-mode\">\n\t\t\t\t<input id=\"list-view-mode\" type=\"radio\" name=\"mode\" value=\"list\" {list_chk} />\n\t\t\t\tCompact view\t\t\t</label>\n\t\t\t<label for=\"excerpt-view-mode\">\n\t\t\t\t<input id=\"excerpt-view-mode\" type=\"radio\" name=\"mode\" value=\"excerpt\" {excerpt_chk} />\n\t\t\t\tExtended view\t\t\t</label>\n\t\t</fieldset>\n\t\t"
        )
    }

    /// Port of `WP_Screen::render_screen_options` (when `base == "widgets"`, no nonce form).
    pub(crate) fn render_screen_options<C: EscapeContext>(
        &self,
        ctx: &mut C,
        wrap: bool,
    ) -> String {
        let (wrapper_start, wrapper_end) = if wrap {
            (
                format!(
                    "<div id=\"screen-options-wrap\" class=\"hidden\" tabindex=\"-1\" aria-label=\"{}\">",
                    esc_attr_str(ctx, "Screen Options Tab")
                ),
                "</div>",
            )
        } else {
            (String::new(), "")
        };

        let mut out = wrapper_start;
        out.push_str(&self.render_meta_boxes_preferences());
        out.push_str(&self.render_list_table_columns_preferences());
        out.push_str(&self.render_screen_layout(ctx));
        let per_page_html = self.render_per_page_options(ctx);
        let view_mode_html = self.render_view_mode();
        out.push_str(&per_page_html);
        out.push_str(&view_mode_html);
        out.push_str(&self.screen_settings);
        if !per_page_html.is_empty() || !view_mode_html.is_empty() {
            out.push_str(
                "<p class=\"submit\"><input type=\"submit\" name=\"screen-options-apply\" id=\"screen-options-apply\" class=\"button button-primary\" value=\"Apply\"  /></p>",
            );
        }
        out.push_str(wrapper_end);
        out
    }
}

// ---------------------------------------------------------------------------
// wp-admin/includes/post.php helpers
// ---------------------------------------------------------------------------

/// Port of `wp-admin/includes/post.php::_wp_get_allowed_postdata`.
pub(crate) fn wp_get_allowed_postdata(post_data: &PhpArray) -> PhpArray {
    let disallowed = [
        b"meta_input".as_slice(),
        b"file".as_slice(),
        b"guid".as_slice(),
    ];
    let mut out = PhpArray::new();
    for (k, v) in post_data.iter() {
        if let Key::String(b) = k
            && disallowed.contains(&b.as_slice())
        {
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    out
}

/// Port of `wp-admin/includes/post.php::postbox_classes`.
pub(crate) fn postbox_classes(
    box_id: &str,
    screen_id: &str,
    get_edit: Option<&str>,
    closed_boxes: Option<&[String]>,
) -> String {
    if get_edit == Some(box_id) {
        return String::new();
    }
    if let Some(closed) = closed_boxes
        && closed.iter().any(|c| c == box_id)
    {
        return "closed".to_owned();
    }
    let _ = screen_id;
    String::new()
}

/// Port of `wp-admin/includes/post.php::taxonomy_meta_box_sanitize_cb_checkboxes`.
pub(crate) fn taxonomy_meta_box_sanitize_cb_checkboxes(
    _taxonomy: &str,
    terms: &PhpArray,
) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in terms.iter() {
        out.insert(k.clone(), Value::Int(v.to_int()));
    }
    out
}

/// Port of `wp-admin/includes/post.php::taxonomy_meta_box_sanitize_cb_input`.
pub(crate) fn taxonomy_meta_box_sanitize_cb_input(
    _taxonomy: &str,
    terms: &Value,
    existing_terms: &[(String, i64)],
) -> PhpArray {
    let list: Vec<String> = match terms {
        Value::Array(arr) => arr.iter().map(|(_, v)| php_string(v)).collect(),
        other => {
            let s = php_string(other);
            let trimmed = s.trim_matches(|c: char| {
                matches!(c, ' ' | '\n' | '\t' | '\r' | '\0' | '\x0B' | ',')
            });
            trimmed.split(',').map(str::to_owned).collect()
        }
    };

    let mut clean = PhpArray::new();
    for term in list {
        if term.is_empty() || term == "0" {
            continue;
        }
        if let Some((_, id)) = existing_terms.iter().find(|(name, _)| name == &term) {
            php_push(&mut clean, Value::Int(*id));
        } else {
            php_push(&mut clean, Value::String(term.into_bytes()));
        }
    }
    clean
}

/// Port of `wp-admin/includes/post.php::_disable_block_editor_for_navigation_post_type`.
pub(crate) fn disable_block_editor_for_navigation_post_type(value: bool, post_type: &str) -> bool {
    if post_type == "wp_navigation" {
        return false;
    }
    value
}

/// Port of `wp-admin/includes/post.php::_disable_content_editor_for_navigation_post_type`.
pub(crate) fn disable_content_editor_for_navigation_post_type(
    post_type: &str,
    editor_supported: &mut bool,
) {
    if post_type == "wp_navigation" {
        *editor_supported = false;
    }
}

/// Port of `wp-admin/includes/post.php::_enable_content_editor_for_navigation_post_type`.
pub(crate) fn enable_content_editor_for_navigation_post_type(
    post_type: &str,
    editor_supported: &mut bool,
) {
    if post_type == "wp_navigation" {
        *editor_supported = true;
    }
}

/// Port of `wp-admin/includes/post.php::wp_edit_attachments_query_vars`.
pub(crate) fn wp_edit_attachments_query_vars(
    q_in: &PhpArray,
    can_read_private: bool,
    upload_per_page: i64,
    current_user_id: i64,
) -> PhpArray {
    let mut q = q_in.clone();
    let m = q
        .get(&Key::String(b"m".to_vec()))
        .map(|v| v.to_int())
        .unwrap_or(0);
    q.insert(Key::String(b"m".to_vec()), Value::Int(m));
    let cat = q
        .get(&Key::String(b"cat".to_vec()))
        .map(|v| v.to_int())
        .unwrap_or(0);
    q.insert(Key::String(b"cat".to_vec()), Value::Int(cat));
    q.insert(
        Key::String(b"post_type".to_vec()),
        Value::String(b"attachment".to_vec()),
    );

    let states = if can_read_private {
        "inherit,private"
    } else {
        "inherit"
    };
    let att_filter = q
        .get(&Key::String(b"attachment-filter".to_vec()))
        .map(php_string);
    let post_status = if att_filter.as_deref() == Some("trash") {
        "trash"
    } else {
        states
    };
    q.insert(
        Key::String(b"post_status".to_vec()),
        Value::String(post_status.as_bytes().to_vec()),
    );

    let per_page = if upload_per_page < 1 {
        20
    } else {
        upload_per_page
    };
    q.insert(
        Key::String(b"posts_per_page".to_vec()),
        Value::Int(per_page),
    );

    let valid_mimes = ["image", "audio", "video"];
    if let Some(pmt) = q.get(&Key::String(b"post_mime_type".to_vec())) {
        let pmt_str = php_string(pmt);
        if !valid_mimes.contains(&pmt_str.as_str()) {
            q.remove(&Key::String(b"post_mime_type".to_vec()));
        }
    }

    if let Some(ref af) = att_filter {
        for mt in valid_mimes {
            if af == &format!("post_mime_type:{mt}") {
                q.insert(
                    Key::String(b"post_mime_type".to_vec()),
                    Value::String(mt.as_bytes().to_vec()),
                );
                break;
            }
        }
    }

    if q.get(&Key::String(b"detached".to_vec())).is_some()
        || att_filter.as_deref() == Some("detached")
    {
        q.insert(Key::String(b"post_parent".to_vec()), Value::Int(0));
    }

    if q.get(&Key::String(b"mine".to_vec())).is_some() || att_filter.as_deref() == Some("mine") {
        q.insert(Key::String(b"author".to_vec()), Value::Int(current_user_id));
    }

    q
}

// ---------------------------------------------------------------------------
// wp-admin/includes/template.php helpers
// ---------------------------------------------------------------------------

/// Port of `wp-admin/includes/template.php::_wp_admin_html_begin`.
pub(crate) fn wp_admin_html_begin(
    admin_bar_showing: bool,
    lang_attrs: &str,
    html_type: &str,
    charset: &str,
) -> String {
    let cls = if admin_bar_showing { "wp-toolbar" } else { "" };
    format!(
        "<!DOCTYPE html>\n<html class=\"{cls}\"\n\t{lang_attrs}>\n<head>\n<meta http-equiv=\"Content-Type\" content=\"{html_type}; charset={charset}\" />\n\t"
    )
}

/// Port of `wp-admin/includes/template.php::_wp_block_editor_posts_page_notice`.
pub(crate) fn wp_block_editor_posts_page_notice() -> String {
    "wp.data.dispatch( \"core/notices\" ).createWarningNotice( \"You are currently editing the page that shows your latest posts.\", { isDismissible: false } )".to_owned()
}

/// Port of `wp-admin/includes/template.php::do_block_editor_incompatible_meta_box`.
pub(crate) fn do_block_editor_incompatible_meta_box(plugin_name: Option<&str>) -> String {
    match plugin_name {
        Some(name) => format!(
            "<p>This meta box, from the <strong>{name}</strong> plugin, is not compatible with the block editor.</p>"
        ),
        None => "<p>This meta box is not compatible with the block editor.</p>".to_owned(),
    }
}

/// Port of `wp-admin/includes/template.php::_post_states`.
pub(crate) fn post_states_html(states: &PhpArray) -> String {
    let count = states.iter().count();
    if count == 0 {
        return String::new();
    }
    let mut out = String::from(" &mdash; ");
    for (i, (_, v)) in states.iter().enumerate() {
        let suffix = if i + 1 < count { ", " } else { "" };
        out.push_str(&format!(
            "<span class='post-state'>{}{}</span>",
            php_string(v),
            suffix
        ));
    }
    out
}

/// Port of `wp-admin/includes/template.php::get_media_states`.
pub(crate) fn get_media_states(post_id: i64, site_icon_id: i64, custom_logo_id: i64) -> PhpArray {
    let mut states = PhpArray::new();
    if site_icon_id == post_id {
        php_push(&mut states, Value::String(b"Site Icon".to_vec()));
    }
    if custom_logo_id == post_id {
        php_push(&mut states, Value::String(b"Logo".to_vec()));
    }
    states
}

/// Port of `wp-admin/includes/template.php::_media_states`.
pub(crate) fn media_states_html(post_id: i64, site_icon_id: i64, custom_logo_id: i64) -> String {
    let states = get_media_states(post_id, site_icon_id, custom_logo_id);
    post_states_html(&states)
}

// ---------------------------------------------------------------------------
// wp-admin/includes/misc.php helpers
// ---------------------------------------------------------------------------

/// Port of `wp-admin/includes/misc.php::wp_admin_canonical_url`.
pub(crate) fn wp_admin_canonical_url<C: UrlContext + HookContext>(
    ctx: &mut C,
    http_host: &str,
    request_uri: &str,
) -> String {
    let current_url = format!("http://{http_host}{request_uri}");
    let removals: Vec<(Vec<u8>, Value)> = REMOVABLE_QUERY_ARGS
        .iter()
        .map(|k| (k.as_bytes().to_vec(), Value::Bool(false)))
        .collect();
    let filtered = add_query_arg(ctx, &removals, current_url.as_bytes())
        .unwrap_or_else(|_| current_url.into_bytes());
    let href = esc_url_str(ctx, &String::from_utf8_lossy(&filtered));
    format!(
        "\t<link id=\"wp-admin-canonical\" rel=\"canonical\" href=\"{href}\" />\n\t<script>\n\t\tif ( window.history.replaceState ) {{\n\t\t\twindow.history.replaceState( null, null, document.getElementById( 'wp-admin-canonical' ).href + window.location.hash );\n\t\t}}\n\t</script>\n\t"
    )
}

/// Port of `wp-admin/includes/misc.php::wp_print_theme_file_tree`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn wp_print_theme_file_tree<C: EscapeContext + UrlContext + HookContext>(
    ctx: &mut C,
    admin_url_base: &str,
    relative_file: &str,
    stylesheet: &str,
    tree: &Value,
    level: i64,
    size: i64,
    index: i64,
    out: &mut String,
) {
    if let Value::Array(arr) = tree {
        let mut idx: i64 = 0;
        let sz = arr.iter().count() as i64;
        for (k, v) in arr.iter() {
            idx += 1;
            if !matches!(v, Value::Array(_)) {
                wp_print_theme_file_tree(
                    ctx,
                    admin_url_base,
                    relative_file,
                    stylesheet,
                    v,
                    level,
                    idx,
                    sz,
                    out,
                );
                continue;
            }
            let label = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            out.push_str(&format!(
                "\t\t\t<li role=\"treeitem\" aria-expanded=\"true\" tabindex=\"-1\"\n\t\t\t\taria-level=\"{}\"\n\t\t\t\taria-setsize=\"{}\"\n\t\t\t\taria-posinset=\"{}\">\n\t\t\t\t<span class=\"folder-label\">{} <span class=\"screen-reader-text\">\n\t\t\t\t\tfolder\t\t\t\t</span><span aria-hidden=\"true\" class=\"icon\"></span></span>\n\t\t\t\t<ul role=\"group\" class=\"tree-folder\">",
                esc_attr_str(ctx, &level.to_string()),
                esc_attr_str(ctx, &sz.to_string()),
                esc_attr_str(ctx, &idx.to_string()),
                esc_html_str(ctx, &label),
            ));
            wp_print_theme_file_tree(
                ctx,
                admin_url_base,
                relative_file,
                stylesheet,
                v,
                level + 1,
                idx,
                sz,
                out,
            );
            out.push_str("</ul>\n\t\t\t</li>\n\t\t\t");
        }
    } else {
        let filename = php_string(tree);
        let editor_url = format!("{}theme-editor.php", admin_url_base);
        let url_bytes = add_query_arg(
            ctx,
            &[
                (
                    b"file".to_vec(),
                    Value::String(rawurlencode(&filename).into_bytes()),
                ),
                (
                    b"theme".to_vec(),
                    Value::String(rawurlencode(stylesheet).into_bytes()),
                ),
            ],
            editor_url.as_bytes(),
        )
        .unwrap_or_else(|_| editor_url.into_bytes());
        let href = esc_url_str(ctx, &String::from_utf8_lossy(&url_bytes));
        let is_cur = relative_file == filename;
        let cls = if is_cur { "current-file" } else { "" };
        let tab = if is_cur { "0" } else { "-1" };
        let base = filename.rsplit('/').next().unwrap_or(&filename);
        let desc = esc_html_str(ctx, base);
        let inner = if is_cur {
            format!("<span class=\"notice notice-info\">{desc}</span>")
        } else {
            desc
        };
        out.push_str(&format!(
            "\t\t<li role=\"none\" class=\"{cls}\">\n\t\t\t<a role=\"treeitem\" tabindex=\"{tab}\"\n\t\t\t\thref=\"{href}\"\n\t\t\t\taria-level=\"{}\"\n\t\t\t\taria-setsize=\"{}\"\n\t\t\t\taria-posinset=\"{}\">\n\t\t\t\t{inner}\t\t\t</a>\n\t\t</li>\n\t\t",
            esc_attr_str(ctx, &level.to_string()),
            esc_attr_str(ctx, &size.to_string()),
            esc_attr_str(ctx, &index.to_string()),
        ));
    }
}
