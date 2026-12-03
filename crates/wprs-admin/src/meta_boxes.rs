//! `wp-admin/includes/meta-boxes.php` remaining functions and hooks.
//!
//! Ported from pinned WordPress 7.1.4 (26 symbols):
//! - Functions (13): `post_comment_meta_box_thead`, `post_excerpt_meta_box`,
//!   `post_trackback_meta_box`, `post_comment_status_meta_box`,
//!   `post_slug_meta_box`, `post_format_meta_box`, `post_author_meta_box`,
//!   `post_revisions_meta_box`, `post_custom_meta_box`,
//!   `post_comment_meta_box`, `page_attributes_meta_box`,
//!   `post_submit_meta_box`, `register_and_do_post_meta_boxes`.
//! - Hooks (13): `add_meta_boxes`, `dbx_post_advanced`,
//!   `default_page_template_title`, `do_meta_boxes`, `editable_slug`,
//!   `page_attributes_dropdown_pages_args`, `page_attributes_meta_box_template`,
//!   `page_attributes_misc_attributes`, `post_comment_status_meta_box-options`,
//!   `post_submitbox_minor_actions`, `post_submitbox_misc_actions`,
//!   `post_submitbox_start`, `submitlink_box`.

use crate::template::{MetaRowInput, list_meta, meta_form};
use crate::upgrade_helpers::UpgradeDbContext;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn val_str(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn esc_html_basic(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn checked_attr(actual: &str, expected: &str) -> &'static str {
    if actual == expected {
        " checked='checked'"
    } else {
        ""
    }
}

fn checked_bool(cond: bool) -> &'static str {
    if cond { " checked='checked'" } else { "" }
}

fn selected_attr(actual: &str, expected: &str) -> &'static str {
    if actual == expected {
        " selected='selected'"
    } else {
        ""
    }
}

fn get_post_format_string(slug: &str) -> &'static str {
    match slug {
        "" | "standard" => "Standard",
        "aside" => "Aside",
        "chat" => "Chat",
        "gallery" => "Gallery",
        "link" => "Link",
        "image" => "Image",
        "quote" => "Quote",
        "status" => "Status",
        "video" => "Video",
        "audio" => "Audio",
        _ => "",
    }
}

/// `wp-admin/includes/meta-boxes.php::post_comment_meta_box_thead()`.
pub fn post_comment_meta_box_thead(mut result: PhpArray) -> PhpArray {
    result.remove(&key("cb"));
    result.remove(&key("response"));
    result
}

/// `wp-admin/includes/meta-boxes.php::post_excerpt_meta_box()`.
pub fn post_excerpt_meta_box(post_excerpt: &str) -> String {
    format!(
        "<label class=\"screen-reader-text\" for=\"excerpt\">\n\
\tExcerpt</label><textarea rows=\"1\" cols=\"40\" name=\"excerpt\" id=\"excerpt\">{post_excerpt}</textarea>\n\
<p>\n\
\tExcerpts are optional hand-crafted summaries of your content that can be used in your theme. <a href=\"https://wordpress.org/documentation/article/what-is-an-excerpt-classic-editor/\">Learn more about manual excerpts</a>.</p>\n\
\t"
    )
}

/// `wp-admin/includes/meta-boxes.php::post_trackback_meta_box()`.
pub fn post_trackback_meta_box(to_ping: &str, pinged: &str) -> String {
    let to_ping_val = esc_html_basic(&to_ping.replace('\n', " "));
    let form_trackback = format!(
        "<input type=\"text\" name=\"trackback_url\" id=\"trackback_url\" class=\"code\" value=\"{to_ping_val}\" aria-describedby=\"trackback-url-desc\" />"
    );
    let mut pings = String::new();
    if !pinged.is_empty() {
        pings.push_str("<p>Already pinged:</p><ul>");
        for url in pinged.trim().split('\n') {
            pings.push_str(&format!("\n\t<li>{}</li>", esc_html_basic(url)));
        }
        pings.push_str("</ul>");
    }
    format!(
        "<p>\n\
\t<label for=\"trackback_url\">Send trackbacks to:</label>\n\
\t{form_trackback}</p>\n\
<p id=\"trackback-url-desc\" class=\"howto\">Separate multiple URLs with spaces</p>\n\
<p>\n\
\tTrackbacks are a way to notify legacy blog systems that you&#8217;ve linked to them. If you link other WordPress sites, they&#8217;ll be notified automatically using <a href=\"https://wordpress.org/documentation/article/introduction-to-blogging/#comments\">pingbacks</a>, no other action necessary.</p>\n\
\t{pings}"
    )
}

/// `wp-admin/includes/meta-boxes.php::post_comment_status_meta_box()`.
///
/// Dispatches `post_comment_status_meta_box-options`.
pub fn post_comment_status_meta_box<C: UpgradeDbContext>(
    ctx: &mut C,
    comment_status: &str,
    ping_status: &str,
    post_val: &Value,
) -> String {
    let cs = checked_attr(comment_status, "open");
    let ps = checked_attr(ping_status, "open");
    do_action(
        ctx,
        "post_comment_status_meta_box-options",
        std::slice::from_ref(post_val),
    );
    format!(
        "<input name=\"advanced_view\" type=\"hidden\" value=\"1\" />\n\
<p class=\"meta-options\">\n\
\t<label for=\"comment_status\" class=\"selectit\"><input name=\"comment_status\" type=\"checkbox\" id=\"comment_status\" value=\"open\" {cs} /> Allow comments</label><br />\n\
\t<label for=\"ping_status\" class=\"selectit\"><input name=\"ping_status\" type=\"checkbox\" id=\"ping_status\" value=\"open\" {ps} />\n\
\t\tAllow <a href=\"https://wordpress.org/documentation/article/introduction-to-blogging/#managing-comments\">trackbacks and pingbacks</a>\t</label>\n\
\t</p>\n\
\t"
    )
}

/// `wp-admin/includes/meta-boxes.php::post_slug_meta_box()`.
///
/// Dispatches `editable_slug`.
pub fn post_slug_meta_box<C: UpgradeDbContext>(
    ctx: &mut C,
    post_name: &str,
    post_val: &Value,
) -> String {
    let editable_slug = val_str(&apply_filters(
        ctx,
        "editable_slug",
        str_val(post_name),
        std::slice::from_ref(post_val),
    ));
    format!(
        "<label class=\"screen-reader-text\" for=\"post_name\">\n\
\tSlug</label><input name=\"post_name\" type=\"text\" class=\"large-text\" id=\"post_name\" value=\"{}\" />\n\
\t",
        esc_html_basic(&editable_slug)
    )
}

/// `wp-admin/includes/meta-boxes.php::post_format_meta_box()`.
pub fn post_format_meta_box(theme_formats: &[&str], current_format: Option<&str>) -> String {
    let post_format = match current_format {
        Some(f) if !f.is_empty() => f,
        _ => "0",
    };
    let mut formats: Vec<&str> = theme_formats.to_vec();
    if post_format != "0" && !formats.contains(&post_format) {
        formats.push(post_format);
    }

    let mut out = String::new();
    out.push_str(
        "\t\t<div id=\"post-formats-select\">\n\
\t\t<fieldset>\n\
\t\t\t<legend class=\"screen-reader-text\">\n\
\t\t\t\tPost Formats\t\t\t</legend>\n\
\t\t\t<input type=\"radio\" name=\"post_format\" class=\"post-format\" id=\"post-format-0\" value=\"0\" ",
    );
    out.push_str(checked_attr(post_format, "0"));
    out.push_str(" /> <label for=\"post-format-0\" class=\"post-format-icon post-format-standard\">Standard</label>\n\t\t\t");
    for fmt in formats {
        let f_esc = esc_html_basic(fmt);
        let label = esc_html_basic(get_post_format_string(fmt));
        out.push_str(&format!(
            "\t\t\t<br /><input type=\"radio\" name=\"post_format\" class=\"post-format\" id=\"post-format-{f_esc}\" value=\"{f_esc}\" {} /> <label for=\"post-format-{f_esc}\" class=\"post-format-icon post-format-{f_esc}\">{label}</label>\n\t\t\t",
            checked_attr(post_format, fmt),
        ));
    }
    out.push_str("\t\t</fieldset>\n\t</div>\n\t\t\t");
    out
}

/// `wp-admin/includes/meta-boxes.php::post_author_meta_box()`.
pub fn post_author_meta_box(users_dropdown_html: &str) -> String {
    format!(
        "<label class=\"screen-reader-text\" for=\"post_author_override\">\n\
\tAuthor</label>\n\
\t{users_dropdown_html}"
    )
}

/// `wp-admin/includes/meta-boxes.php::post_revisions_meta_box()`.
pub fn post_revisions_meta_box(revisions_list_html: &str) -> String {
    revisions_list_html.to_owned()
}

/// `wp-admin/includes/meta-boxes.php::post_custom_meta_box()`.
pub fn post_custom_meta_box<C: UpgradeDbContext>(
    ctx: &mut C,
    meta_rows: &[MetaRowInput],
    update_nonce: &str,
    change_nonce: &str,
    post_val: &Value,
    can_add_meta: bool,
) -> Result<String, ModelError> {
    let lm = list_meta(meta_rows, update_nonce, change_nonce);
    let mf = meta_form(ctx, post_val, can_add_meta, update_nonce)?;
    Ok(format!(
        "<div id=\"postcustomstuff\">\n\
<div id=\"ajax-response\"></div>\n\
\t{lm}{mf}</div>\n\
<p>\n\
\tCustom fields can be used to add extra metadata to a post that you can <a href=\"https://wordpress.org/documentation/article/assign-custom-fields/\">use in your theme</a>.</p>\n\
\t"
    ))
}

/// `wp-admin/includes/meta-boxes.php::post_comment_meta_box()`.
pub fn post_comment_meta_box(
    post_id: i64,
    add_comment_nonce: &str,
    total_comments: i64,
    list_table_html: &str,
    commentsdiv_hidden: bool,
    trashnotice_html: &str,
) -> String {
    let mut out = format!(
        "<input type=\"hidden\" id=\"add_comment_nonce\" name=\"add_comment_nonce\" value=\"{}\" />\t<p class=\"hide-if-no-js\" id=\"add-new-comment\"><button type=\"button\" class=\"button\" onclick=\"window.commentReply && commentReply.addcomment({post_id});\">Add Comment</button></p>\n\t{list_table_html}",
        esc_html_basic(add_comment_nonce)
    );
    if total_comments < 1 {
        out.push_str("<p id=\"no-comments\">No comments yet.</p>");
    } else {
        if !commentsdiv_hidden {
            out.push_str(&format!(
                "\t\t\t<script>jQuery(function(){{commentsBox.get({total_comments}, 10);}});</script>\n\t\t\t"
            ));
        }
        out.push_str(&format!(
            "\t\t<p class=\"hide-if-no-js\" id=\"show-comments\"><a href=\"#commentstatusdiv\" onclick=\"commentsBox.load({total_comments});return false;\">Show comments</a> <span class=\"spinner\"></span></p>\n\t\t"
        ));
    }
    out.push_str(trashnotice_html);
    out
}

/// Input for `page_attributes_meta_box()`.
#[derive(Clone, Debug)]
pub struct PageAttributesInput {
    pub post_id: i64,
    pub post_type: String,
    pub post_parent: i64,
    pub hierarchical: bool,
    pub pages_dropdown_html: String,
    pub page_templates: Vec<(String, String)>,
    pub page_template: String,
    pub is_posts_page: bool,
    pub supports_page_attributes: bool,
    pub menu_order: i64,
    pub has_help_tabs: bool,
}

/// `wp-admin/includes/meta-boxes.php::page_attributes_meta_box()`.
///
/// Dispatches `page_attributes_dropdown_pages_args`, `page_attributes_meta_box_template`,
/// `default_page_template_title`, and `page_attributes_misc_attributes`.
pub fn page_attributes_meta_box<C: UpgradeDbContext>(
    ctx: &mut C,
    input: &PageAttributesInput,
    post_val: &Value,
) -> String {
    let mut out = String::new();
    if input.hierarchical {
        let mut dargs = PhpArray::new();
        dargs.insert(key("post_type"), str_val(&input.post_type));
        dargs.insert(key("exclude_tree"), Value::Int(input.post_id));
        dargs.insert(key("selected"), Value::Int(input.post_parent));
        dargs.insert(key("name"), str_val("parent_id"));
        dargs.insert(key("show_option_none"), str_val("(no parent)"));
        dargs.insert(key("sort_column"), str_val("menu_order, post_title"));
        dargs.insert(key("echo"), Value::Int(0));
        let _ = apply_filters(
            ctx,
            "page_attributes_dropdown_pages_args",
            Value::Array(dargs),
            std::slice::from_ref(post_val),
        );
        if !input.pages_dropdown_html.is_empty() {
            out.push_str(
                "<p class=\"post-attributes-label-wrapper parent-id-label-wrapper\"><label class=\"post-attributes-label\" for=\"parent_id\">Parent</label></p>\n\t\t\t",
            );
            out.push_str(&input.pages_dropdown_html);
            out.push_str("\t\t\t");
        }
    }

    if !input.page_templates.is_empty() && !input.is_posts_page {
        let tpl_val = if input.page_template.is_empty() {
            Value::Bool(false)
        } else {
            str_val(&input.page_template)
        };
        out.push_str("<p class=\"post-attributes-label-wrapper page-template-label-wrapper\"><label class=\"post-attributes-label\" for=\"page_template\">Template</label>\n\t\t");
        do_action(
            ctx,
            "page_attributes_meta_box_template",
            &[tpl_val, post_val.clone()],
        );
        out.push_str("</p>\n<select name=\"page_template\" id=\"page_template\">\n\t\t");
        let default_title = val_str(&apply_filters(
            ctx,
            "default_page_template_title",
            str_val("Default template"),
            &[str_val("meta-box")],
        ));
        out.push_str(&format!(
            "<option value=\"default\">{}</option>\n\t\t",
            esc_html_basic(&default_title)
        ));
        for (label, file) in &input.page_templates {
            let sel = selected_attr(&input.page_template, file);
            out.push_str(&format!(
                "\n\t<option value='{}' {sel}>{}</option>",
                esc_html_basic(file),
                esc_html_basic(label)
            ));
        }
        out.push_str("</select>\n");
    }

    if input.supports_page_attributes {
        out.push_str(&format!(
            "\t<p class=\"post-attributes-label-wrapper menu-order-label-wrapper\"><label class=\"post-attributes-label\" for=\"menu_order\">Order</label></p>\n\
<input name=\"menu_order\" type=\"text\" size=\"4\" id=\"menu_order\" value=\"{}\" />\n\t\t",
            input.menu_order
        ));
        do_action(
            ctx,
            "page_attributes_misc_attributes",
            std::slice::from_ref(post_val),
        );
        out.push_str("\t\t");
        if input.post_type == "page" && input.has_help_tabs {
            out.push_str(
                "<p class=\"post-attributes-help-text\">Need help? Use the Help tab above the screen title.</p>\n\t\t\t",
            );
        }
    }
    out
}

/// Input for `post_submit_meta_box()` core hook dispatch and rendering.
#[derive(Clone, Debug)]
pub struct PostSubmitInput {
    pub post_id: i64,
    pub post_type: String,
    pub post_status: String,
    pub post_password: String,
    pub is_sticky: bool,
    pub can_publish: bool,
    pub can_edit_others: bool,
    pub can_delete: bool,
    pub viewable: bool,
    pub preview_link: String,
    pub delete_link: String,
    pub stamp_html: String,
    pub touch_time_html: String,
}

/// `wp-admin/includes/meta-boxes.php::post_submit_meta_box()`.
///
/// Dispatches `post_submitbox_minor_actions`, `post_submitbox_misc_actions`,
/// and `post_submitbox_start`.
pub fn post_submit_meta_box<C: UpgradeDbContext>(
    ctx: &mut C,
    input: &PostSubmitInput,
    post_val: &Value,
) -> String {
    let mut out = String::new();
    out.push_str("<div class=\"submitbox\" id=\"submitpost\">\n\n<div id=\"minor-publishing\">\n\n\t<div style=\"display:none;\">\n\t\t<p class=\"submit\"><input type=\"submit\" name=\"save\" id=\"save\" class=\"button\" value=\"Save\"  /></p>\t</div>\n\n\t<div id=\"minor-publishing-actions\">\n\t\t<div id=\"save-action\">\n\t\t\t");
    if !matches!(input.post_status.as_str(), "publish" | "future" | "pending") {
        let pstyle = if input.post_status == "private" {
            "style=\"display:none\""
        } else {
            ""
        };
        out.push_str(&format!(
            "\t\t\t\t<input {pstyle} type=\"submit\" name=\"save\" id=\"save-post\" value=\"Save Draft\" class=\"button\" />\n\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t"
        ));
    } else if input.post_status == "pending" && input.can_publish {
        out.push_str("\t\t\t\t<input type=\"submit\" name=\"save\" id=\"save-post\" value=\"Save as Pending\" class=\"button\" />\n\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t");
    }
    out.push_str("</div>\n\n\t\t");
    if input.viewable {
        let btn_text = if input.post_status == "publish" {
            "Preview Changes"
        } else {
            "Preview"
        };
        out.push_str(&format!(
            "\t\t\t<div id=\"preview-action\">\n\t\t\t\t<a class=\"preview button\" href=\"{}\" target=\"wp-preview-{}\" id=\"post-preview\">{btn_text}<span class=\"screen-reader-text\"> (opens in a new tab)</span></a>\n\t\t\t\t<input type=\"hidden\" name=\"wp-preview\" id=\"wp-preview\" value=\"\" />\n\t\t\t</div>\n\t\t\t",
            input.preview_link, input.post_id
        ));
    }
    do_action(
        ctx,
        "post_submitbox_minor_actions",
        std::slice::from_ref(post_val),
    );
    out.push_str("<div class=\"clear\"></div>\n\t</div>\n\n\t<div id=\"misc-publishing-actions\">\n\t\t<div class=\"misc-pub-section misc-pub-post-status\">\n\t\t\tStatus:\t\t\t<span id=\"post-status-display\">\n\t\t\t\t");
    let status_label = match input.post_status.as_str() {
        "private" => "Privately Published",
        "publish" => "Published",
        "future" => "Scheduled",
        "pending" => "Pending Review",
        "draft" | "auto-draft" => "Draft",
        _ => "",
    };
    out.push_str(status_label);
    out.push_str("\t\t\t</span>\n\n\t\t\t");
    if input.post_status == "publish" || input.post_status == "private" || input.can_publish {
        let pstyle = if input.post_status == "private" {
            "style=\"display:none\""
        } else {
            ""
        };
        let hidden_st = if input.post_status == "auto-draft" {
            "draft"
        } else {
            input.post_status.as_str()
        };
        out.push_str(&format!(
            "\t\t\t\t<a href=\"#post_status\" {pstyle} class=\"edit-post-status hide-if-no-js\" role=\"button\"><span aria-hidden=\"true\">Edit</span> <span class=\"screen-reader-text\">\n\t\t\t\t\tEdit status\t\t\t\t</span></a>\n\n\t\t\t\t<div id=\"post-status-select\" class=\"hide-if-js\">\n\t\t\t\t\t<input type=\"hidden\" name=\"hidden_post_status\" id=\"hidden_post_status\" value=\"{}\" />\n\t\t\t\t\t<label for=\"post_status\" class=\"screen-reader-text\">\n\t\t\t\t\t\tSet status\t\t\t\t\t</label>\n\t\t\t\t\t<select name=\"post_status\" id=\"post_status\">\n\t\t\t\t\t\t",
            esc_html_basic(hidden_st)
        ));
        if input.post_status == "publish" {
            out.push_str(
                "<option selected='selected' value='publish'>Published</option>\n\t\t\t\t\t\t",
            );
        } else if input.post_status == "private" {
            out.push_str("<option selected='selected' value='publish'>Privately Published</option>\n\t\t\t\t\t\t");
        } else if input.post_status == "future" {
            out.push_str(
                "<option selected='selected' value='future'>Scheduled</option>\n\t\t\t\t\t\t",
            );
        }
        out.push_str(&format!(
            "<option{} value='pending'>Pending Review</option>\n\t\t\t\t\t\t",
            selected_attr(&input.post_status, "pending")
        ));
        if input.post_status == "auto-draft" {
            out.push_str("<option selected='selected' value='draft'>Draft</option>\n\t\t\t\t\t\t");
        } else {
            out.push_str(&format!(
                "<option{} value='draft'>Draft</option>\n\t\t\t\t\t\t",
                selected_attr(&input.post_status, "draft")
            ));
        }
        out.push_str("</select>\n\t\t\t\t\t<a href=\"#post_status\" class=\"save-post-status hide-if-no-js button\">OK</a>\n\t\t\t\t\t<a href=\"#post_status\" class=\"cancel-post-status hide-if-no-js button-cancel\">Cancel</a>\n\t\t\t\t</div>\n\t\t\t\t");
    }
    out.push_str("</div>\n\n\t\t<div class=\"misc-pub-section misc-pub-visibility\" id=\"visibility\">\n\t\t\tVisibility:\t\t\t<span id=\"post-visibility-display\">\n\t\t\t\t");
    let (vis, vis_label, eff_pass) = if input.post_status == "private" {
        ("private", "Private", "")
    } else if !input.post_password.is_empty() {
        (
            "password",
            "Password protected",
            input.post_password.as_str(),
        )
    } else if input.post_type == "post" && input.is_sticky {
        ("public", "Public, Sticky", "")
    } else {
        ("public", "Public", "")
    };
    out.push_str(vis_label);
    out.push_str("\t\t\t</span>\n\n\t\t\t");
    if input.can_publish {
        out.push_str(&format!(
            "\t\t\t\t<a href=\"#visibility\" class=\"edit-visibility hide-if-no-js\" role=\"button\"><span aria-hidden=\"true\">Edit</span> <span class=\"screen-reader-text\">\n\t\t\t\t\tEdit visibility\t\t\t\t</span></a>\n\n\t\t\t\t<div id=\"post-visibility-select\" class=\"hide-if-js\">\n\t\t\t\t\t<input type=\"hidden\" name=\"hidden_post_password\" id=\"hidden-post-password\" value=\"{}\" />\n\t\t\t\t\t",
            esc_html_basic(eff_pass)
        ));
        if input.post_type == "post" {
            out.push_str(&format!(
                "<input type=\"checkbox\" style=\"display:none\" name=\"hidden_post_sticky\" id=\"hidden-post-sticky\" value=\"sticky\" {} />\n\t\t\t\t\t",
                checked_bool(input.is_sticky)
            ));
        }
        out.push_str(&format!(
            "\n\t\t\t\t\t<input type=\"hidden\" name=\"hidden_post_visibility\" id=\"hidden-post-visibility\" value=\"{vis}\" />\n\t\t\t\t\t<input type=\"radio\" name=\"visibility\" id=\"visibility-radio-public\" value=\"public\" {} /> <label for=\"visibility-radio-public\" class=\"selectit\">Public</label><br />\n\n\t\t\t\t\t",
            checked_attr(vis, "public")
        ));
        if input.post_type == "post" && input.can_edit_others {
            out.push_str(&format!(
                "<span id=\"sticky-span\"><input id=\"sticky\" name=\"sticky\" type=\"checkbox\" value=\"sticky\" {} /> <label for=\"sticky\" class=\"selectit\">Stick this post to the front page</label><br /></span>\n\t\t\t\t\t",
                checked_bool(input.is_sticky)
            ));
        }
        out.push_str(&format!(
            "\n\t\t\t\t\t<input type=\"radio\" name=\"visibility\" id=\"visibility-radio-password\" value=\"password\" {} /> <label for=\"visibility-radio-password\" class=\"selectit\">Password protected</label><br />\n\t\t\t\t\t<span id=\"password-span\"><label for=\"post_password\">Password:</label> <input type=\"text\" name=\"post_password\" id=\"post_password\" class=\"ltr\" value=\"{}\"  maxlength=\"255\" /><br /></span>\n\n\t\t\t\t\t<input type=\"radio\" name=\"visibility\" id=\"visibility-radio-private\" value=\"private\" {} /> <label for=\"visibility-radio-private\" class=\"selectit\">Private</label><br />\n\n\t\t\t\t\t<p>\n\t\t\t\t\t\t<a href=\"#visibility\" class=\"save-post-visibility hide-if-no-js button\">OK</a>\n\t\t\t\t\t\t<a href=\"#visibility\" class=\"cancel-post-visibility hide-if-no-js button-cancel\">Cancel</a>\n\t\t\t\t\t</p>\n\t\t\t\t</div>\n\t\t\t",
            checked_attr(vis, "password"),
            esc_html_basic(eff_pass),
            checked_attr(vis, "private"),
        ));
    }
    out.push_str("</div>\n\n\t\t");
    if input.can_publish {
        out.push_str(&format!(
            "\t\t\t<div class=\"misc-pub-section curtime misc-pub-curtime\">\n\t\t\t\t<span id=\"timestamp\">\n\t\t\t\t\t{}\t\t\t\t</span>\n\t\t\t\t<a href=\"#edit_timestamp\" class=\"edit-timestamp hide-if-no-js\" role=\"button\">\n\t\t\t\t\t<span aria-hidden=\"true\">Edit</span>\n\t\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\t\t\tEdit date and time\t\t\t\t\t</span>\n\t\t\t\t</a>\n\t\t\t\t<fieldset id=\"timestampdiv\" class=\"hide-if-js\">\n\t\t\t\t\t<legend class=\"screen-reader-text\">\n\t\t\t\t\t\tDate and time\t\t\t\t\t</legend>\n\t\t\t\t\t{}</fieldset>\n\t\t\t</div>\n\t\t\t",
            input.stamp_html, input.touch_time_html
        ));
    }
    do_action(
        ctx,
        "post_submitbox_misc_actions",
        std::slice::from_ref(post_val),
    );
    out.push_str("</div>\n\t<div class=\"clear\"></div>\n</div>\n\n<div id=\"major-publishing-actions\">\n\t");
    do_action(ctx, "post_submitbox_start", std::slice::from_ref(post_val));
    out.push_str("<div id=\"delete-action\">\n\t\t");
    if input.can_delete {
        out.push_str(&format!(
            "\t\t\t<a class=\"submitdelete deletion\" href=\"{}\">Move to Trash</a>\n\t\t\t",
            input.delete_link
        ));
    }
    out.push_str(
        "</div>\n\n\t<div id=\"publishing-action\">\n\t\t<span class=\"spinner\"></span>\n\t\t",
    );
    if !matches!(input.post_status.as_str(), "publish" | "future" | "private") || input.post_id == 0
    {
        if input.can_publish {
            out.push_str("<input name=\"original_publish\" type=\"hidden\" id=\"original_publish\" value=\"Publish\" />\n\t\t\t\t\t<input type=\"submit\" name=\"publish\" id=\"publish\" class=\"button button-primary button-large\" value=\"Publish\"  />");
        } else {
            out.push_str("<input name=\"original_publish\" type=\"hidden\" id=\"original_publish\" value=\"Submit for Review\" />\n\t\t\t\t<input type=\"submit\" name=\"publish\" id=\"publish\" class=\"button button-primary button-large\" value=\"Submit for Review\"  />");
        }
    } else {
        out.push_str("\t\t\t<input name=\"original_publish\" type=\"hidden\" id=\"original_publish\" value=\"Update\" />\n\t\t\t<input type=\"submit\" name=\"save\" id=\"publish\" class=\"button button-primary button-large\" value=\"Update\"  />\t\t\t");
    }
    out.push_str("</div>\n\t<div class=\"clear\"></div>\n</div>\n\n</div>\n\t");
    out
}

/// Capabilities/supports summary for `register_and_do_post_meta_boxes()`.
#[derive(Clone, Debug)]
pub struct RegisterPostMetaBoxesInput {
    pub post_type: String,
    pub post_status: String,
    pub has_revisions: bool,
    pub supports_formats: bool,
    pub taxonomies: Vec<(String, bool)>,
    pub supports_page_attributes: bool,
    pub supports_thumbnail: bool,
    pub supports_excerpt: bool,
    pub supports_trackbacks: bool,
    pub supports_custom_fields: bool,
    pub supports_comments: bool,
    pub comments_open: bool,
    pub pings_open: bool,
    pub comment_count: i64,
    pub is_public_or_private: bool,
    pub can_publish: bool,
    pub supports_author: bool,
    pub can_edit_others: bool,
}

/// `wp-admin/includes/meta-boxes.php::register_and_do_post_meta_boxes()`.
///
/// Returns registered meta box IDs and dispatches `dbx_post_advanced`,
/// `add_meta_boxes`, `add_meta_boxes_{post_type}`, and `do_meta_boxes`
/// for `normal`, `advanced`, and `side`.
pub fn register_and_do_post_meta_boxes<C: UpgradeDbContext>(
    ctx: &mut C,
    input: &RegisterPostMetaBoxesInput,
    post_val: &Value,
) -> Vec<String> {
    let mut boxes = Vec::new();
    if input.has_revisions && input.post_status != "auto-draft" {
        boxes.push("revisionsdiv".to_owned());
    }
    boxes.push("submitdiv".to_owned());
    if input.supports_formats {
        boxes.push("formatdiv".to_owned());
    }
    for (tax_name, hierarchical) in &input.taxonomies {
        if *hierarchical {
            boxes.push(format!("{tax_name}div"));
        } else {
            boxes.push(format!("tagsdiv-{tax_name}"));
        }
    }
    if input.supports_page_attributes {
        boxes.push("pageparentdiv".to_owned());
    }
    if input.supports_thumbnail {
        boxes.push("postimagediv".to_owned());
    }
    if input.supports_excerpt {
        boxes.push("postexcerpt".to_owned());
    }
    if input.supports_trackbacks {
        boxes.push("trackbacksdiv".to_owned());
    }
    if input.supports_custom_fields {
        boxes.push("postcustom".to_owned());
    }
    do_action(ctx, "dbx_post_advanced", std::slice::from_ref(post_val));
    if input.comments_open || input.pings_open || input.supports_comments {
        boxes.push("commentstatusdiv".to_owned());
    }
    if input.is_public_or_private
        && (input.comments_open
            || input.pings_open
            || input.comment_count > 0
            || input.supports_comments)
    {
        boxes.push("commentsdiv".to_owned());
    }
    if !(input.post_status == "pending" && !input.can_publish) {
        boxes.push("slugdiv".to_owned());
    }
    if input.supports_author && input.can_edit_others {
        boxes.push("authordiv".to_owned());
    }

    do_action(
        ctx,
        "add_meta_boxes",
        &[str_val(&input.post_type), post_val.clone()],
    );
    do_action(
        ctx,
        &format!("add_meta_boxes_{}", input.post_type),
        std::slice::from_ref(post_val),
    );
    for context in ["normal", "advanced", "side"] {
        do_action(
            ctx,
            "do_meta_boxes",
            &[
                str_val(&input.post_type),
                str_val(context),
                post_val.clone(),
            ],
        );
    }
    boxes
}

/// `wp-admin/includes/meta-boxes.php::link_submit_meta_box()` — dispatches `post_submitbox_start` and `submitlink_box`.
pub fn dispatch_submitlink_box<C: UpgradeDbContext>(ctx: &mut C) {
    do_action(ctx, "post_submitbox_start", &[Value::Null]);
    do_action(ctx, "submitlink_box", &[]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_comment_meta_box_thead_strips_cb_and_response() {
        let mut arr = PhpArray::new();
        arr.insert(key("cb"), str_val("CB"));
        arr.insert(key("author"), str_val("Author"));
        arr.insert(key("response"), str_val("In response to"));
        arr.insert(key("comment"), str_val("Comment"));
        let out = post_comment_meta_box_thead(arr);
        assert!(out.get(&key("cb")).is_none());
        assert!(out.get(&key("response")).is_none());
        assert!(out.get(&key("author")).is_some());
        assert!(out.get(&key("comment")).is_some());
    }
}
