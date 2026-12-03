//! Ported `Custom_Background` (`wp-admin/includes/class-custom-background.php`).

use crate::Ctx;
use wprs_hooks::{Callback, HookContext, apply_filters};
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext as _;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn esc_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            _ => out.push(c),
        }
    }
    out
}

fn maybe_hash_hex_color(color: &str) -> String {
    let trimmed = color.trim_start_matches('#');
    if (trimmed.len() == 3 || trimmed.len() == 6) && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
    {
        format!("#{trimmed}")
    } else {
        String::new()
    }
}

fn checked_attr(a: &str, b: &str) -> &'static str {
    if a == b { " checked='checked'" } else { "" }
}

fn selected_attr(a: &str, b: &str) -> &'static str {
    if a == b { " selected='selected'" } else { "" }
}

/// Port of `wp-admin/includes/class-custom-background.php::Custom_Background`.
#[derive(Debug, Clone, Default)]
pub(crate) struct CustomBackground {
    pub admin_header_callback: String,
    pub admin_image_div_callback: String,
    pub updated: bool,
}

/// Options for rendering `Custom_Background::admin_page()`.
#[derive(Debug, Clone, Default)]
pub(crate) struct AdminPageOptions {
    pub can_customize: bool,
    pub can_upload_files: bool,
    pub default_image: String,
    pub default_color: String,
    pub default_position_x: String,
    pub default_position_y: String,
    pub default_size: String,
    pub default_repeat: String,
    pub default_attachment: String,
    pub custom_image_div_html: Option<String>,
}

/// Result of `Custom_Background::take_action()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TakeActionOutcome {
    Noop,
    Updated,
    Redirect(String),
}

/// Result of `Custom_Background::handle_upload()`.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct HandleUploadResult {
    pub updated: bool,
    pub error: Option<String>,
    pub attachment_id: i64,
    pub filtered_file: String,
    pub background_image: String,
    pub background_image_thumb: String,
}

impl CustomBackground {
    /// `Custom_Background::__construct( $admin_header_callback = '', $admin_image_div_callback = '' )`
    pub(crate) fn new(
        ctx: &mut Ctx,
        admin_header_callback: &str,
        admin_image_div_callback: &str,
    ) -> Self {
        let noop = || Callback {
            accepted_args: 0,
            function: std::sync::Arc::new(|_, _| Value::Null),
        };
        ctx.hooks()
            .add("admin_menu", "Custom_Background::init", 10, noop());
        ctx.hooks().add(
            "wp_ajax_custom-background-add",
            "Custom_Background::ajax_background_add",
            10,
            noop(),
        );
        ctx.hooks().add(
            "wp_ajax_set-background-image",
            "Custom_Background::wp_set_background_image",
            10,
            noop(),
        );
        Self {
            admin_header_callback: admin_header_callback.to_string(),
            admin_image_div_callback: admin_image_div_callback.to_string(),
            updated: false,
        }
    }

    /// `Custom_Background::init()`
    pub(crate) fn init(&self, ctx: &mut Ctx, can_edit_theme_options: bool) -> Option<String> {
        if !can_edit_theme_options {
            return None;
        }
        let page = "appearance_page_custom-background".to_string();
        let noop = || Callback {
            accepted_args: 0,
            function: std::sync::Arc::new(|_, _| Value::Null),
        };
        let load_hook = format!("load-{page}");
        ctx.hooks()
            .add(&load_hook, "Custom_Background::admin_load", 10, noop());
        ctx.hooks()
            .add(&load_hook, "Custom_Background::take_action", 49, noop());
        ctx.hooks()
            .add(&load_hook, "Custom_Background::handle_upload", 49, noop());
        if !self.admin_header_callback.is_empty() {
            let head_hook = format!("admin_head-{page}");
            ctx.hooks()
                .add(&head_hook, &self.admin_header_callback, 51, noop());
        }
        Some(page)
    }

    /// `Custom_Background::admin_load()`
    pub(crate) fn admin_load() -> Value {
        let mut tab = PhpArray::new();
        tab.insert(key("id"), text("overview"));
        tab.insert(key("title"), text("Overview"));
        tab.insert(
            key("content"),
            text(concat!(
                "<p>You can customize the look of your site without touching any of your theme&#8217;s code by using a custom background. Your background can be an image or a color.</p>",
                "<p>To use a background image, simply upload it or choose an image that has already been uploaded to your Media Library by clicking the &#8220;Choose Image&#8221; button. You can display a single instance of your image, or tile it to fill the screen. You can have your background fixed in place, so your site content moves on top of it, or you can have it scroll with your site.</p>",
                "<p>You can also choose a background color by clicking the Select Color button and either typing in a legitimate HTML hex value, e.g. &#8220;#ff0000&#8221; for red, or by choosing a color using the color picker.</p>",
                "<p>Do not forget to click on the Save Changes button when you are finished.</p>"
            )),
        );

        let sidebar = concat!(
            "<p><strong>For more information:</strong></p>",
            "<p><a href=\"https://codex.wordpress.org/Appearance_Background_Screen\">Documentation on Custom Background</a></p>",
            "<p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>"
        );

        let mut scripts = PhpArray::new();
        scripts.insert(Key::Int(0), text("custom-background"));

        let mut styles = PhpArray::new();
        styles.insert(Key::Int(0), text("wp-color-picker"));

        let mut out = PhpArray::new();
        out.insert(key("help_tab"), Value::Array(tab));
        out.insert(key("help_sidebar"), text(sidebar));
        out.insert(key("enqueued_media"), Value::Bool(true));
        out.insert(key("scripts"), Value::Array(scripts));
        out.insert(key("styles"), Value::Array(styles));
        Value::Array(out)
    }

    /// `Custom_Background::take_action()`
    pub(crate) fn take_action(&mut self, ctx: &mut Ctx, post: &PhpArray) -> TakeActionOutcome {
        if post.is_empty() {
            return TakeActionOutcome::Noop;
        }

        if post.get(&key("reset-background")).is_some() {
            let _ = crate::theme_functions::remove_theme_mod(ctx, "background_image");
            let _ = crate::theme_functions::remove_theme_mod(ctx, "background_image_thumb");
            self.updated = true;
            return TakeActionOutcome::Updated;
        }

        if post.get(&key("remove-background")).is_some() {
            let _ = crate::theme_functions::set_theme_mod(ctx, "background_image", text(""));
            let _ = crate::theme_functions::set_theme_mod(ctx, "background_image_thumb", text(""));
            self.updated = true;
            let referer = post
                .get(&key("_wp_http_referer"))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_default();
            return TakeActionOutcome::Redirect(referer);
        }

        if let Some(val) = post.get(&key("background-preset")) {
            let raw = String::from_utf8_lossy(&val.to_string_bytes()).into_owned();
            let preset = match raw.as_str() {
                "default" | "fill" | "fit" | "repeat" | "custom" => raw.as_str(),
                _ => "default",
            };
            let _ = crate::theme_functions::set_theme_mod(ctx, "background_preset", text(preset));
        }

        if let Some(val) = post.get(&key("background-position")) {
            let raw = String::from_utf8_lossy(&val.to_string_bytes()).into_owned();
            let mut parts = raw.split(' ');
            let px_raw = parts.next().unwrap_or("");
            let py_raw = parts.next().unwrap_or("");
            let pos_x = match px_raw {
                "left" | "center" | "right" => px_raw,
                _ => "left",
            };
            let pos_y = match py_raw {
                "top" | "center" | "bottom" => py_raw,
                _ => "top",
            };
            let _ =
                crate::theme_functions::set_theme_mod(ctx, "background_position_x", text(pos_x));
            let _ =
                crate::theme_functions::set_theme_mod(ctx, "background_position_y", text(pos_y));
        }

        if let Some(val) = post.get(&key("background-size")) {
            let raw = String::from_utf8_lossy(&val.to_string_bytes()).into_owned();
            let size = match raw.as_str() {
                "auto" | "contain" | "cover" => raw.as_str(),
                _ => "auto",
            };
            let _ = crate::theme_functions::set_theme_mod(ctx, "background_size", text(size));
        }

        if let Some(val) = post.get(&key("background-repeat")) {
            let raw = String::from_utf8_lossy(&val.to_string_bytes()).into_owned();
            let repeat = if raw == "no-repeat" {
                "no-repeat"
            } else {
                "repeat"
            };
            let _ = crate::theme_functions::set_theme_mod(ctx, "background_repeat", text(repeat));
        }

        if let Some(val) = post.get(&key("background-attachment")) {
            let raw = String::from_utf8_lossy(&val.to_string_bytes()).into_owned();
            let attachment = if raw == "fixed" { "fixed" } else { "scroll" };
            let _ = crate::theme_functions::set_theme_mod(
                ctx,
                "background_attachment",
                text(attachment),
            );
        }

        if let Some(val) = post.get(&key("background-color")) {
            let raw = String::from_utf8_lossy(&val.to_string_bytes()).into_owned();
            let color: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
            let stored = if color.len() == 6 || color.len() == 3 {
                color.as_str()
            } else {
                ""
            };
            let _ = crate::theme_functions::set_theme_mod(ctx, "background_color", text(stored));
        }

        self.updated = true;
        TakeActionOutcome::Updated
    }

    /// `Custom_Background::admin_page()`
    pub(crate) fn admin_page(&self, ctx: &mut Ctx, opts: &AdminPageOptions) -> String {
        let mut html = String::new();
        html.push_str("<div class=\"wrap\" id=\"custom-background\">\n");
        html.push_str("<h1>Custom Background</h1>\n");

        if opts.can_customize {
            let cust_url = crate::login::admin_url(
                ctx,
                "customize.php?autofocus[control]=background_image",
                "admin",
            )
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
            html.push_str(&format!(
                "<div class=\"notice notice-info hide-if-no-customize\"><p>You can now manage and live-preview Custom Backgrounds in the <a href=\"{cust_url}\">Customizer</a>.</p></div>\n"
            ));
        }

        if self.updated {
            let home = wprs_feeds::links::home_url(ctx, b"/", Value::Null)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            let esc_home = esc_attr(&home);
            html.push_str(&format!(
                "<div id=\"message\" class=\"notice updated\"><p>Background updated. <a href=\"{esc_home}\">Visit your site</a> to see how it looks.</p></div>\n"
            ));
        }

        let mod_str = |ctx: &mut Ctx, name: &str, default: &str| -> String {
            crate::theme_functions::get_theme_mod(ctx, name, text(default))
                .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                .unwrap_or_else(|_| default.to_string())
        };

        let bg_color = mod_str(ctx, "background_color", &opts.default_color);
        let bg_image = mod_str(ctx, "background_image", &opts.default_image);
        let bg_pos_x = mod_str(ctx, "background_position_x", &opts.default_position_x);
        let bg_pos_y = mod_str(ctx, "background_position_y", &opts.default_position_y);
        let bg_size = mod_str(ctx, "background_size", &opts.default_size);
        let bg_repeat = mod_str(ctx, "background_repeat", &opts.default_repeat);
        let bg_attachment = mod_str(ctx, "background_attachment", &opts.default_attachment);

        html.push_str("<h2>Background Image</h2>\n");
        html.push_str("<table class=\"form-table\" role=\"presentation\">\n<tbody>\n<tr>\n<th scope=\"row\">Preview</th>\n<td>\n");

        if let Some(custom_div) = &opts.custom_image_div_html {
            html.push_str(custom_div);
        } else {
            let mut styles = String::new();
            if !bg_color.is_empty() {
                styles.push_str("background-color: ");
                styles.push_str(&maybe_hash_hex_color(&bg_color));
                styles.push(';');
            }
            let bg_thumb = if !bg_image.is_empty() {
                let raw_thumb = mod_str(ctx, "background_image_thumb", &bg_image);
                let escaped = esc_attr(&raw_thumb);
                styles.push_str(&format!(
                    " background-image: url('{escaped}'); background-size: {bg_size}; background-position: {bg_pos_x} {bg_pos_y}; background-repeat: {bg_repeat}; background-attachment: {bg_attachment};"
                ));
                escaped
            } else {
                String::new()
            };
            html.push_str(&format!(
                "<div id=\"custom-background-image\" style=\"{styles}\">"
            ));
            if !bg_thumb.is_empty() {
                html.push_str(&format!(
                    "<img class=\"custom-background-image\" src=\"{bg_thumb}\" style=\"visibility:hidden;\" alt=\"\" /><br />\n<img class=\"custom-background-image\" src=\"{bg_thumb}\" style=\"visibility:hidden;\" alt=\"\" />"
                ));
            }
            html.push_str("</div>\n");
        }
        html.push_str("</td>\n</tr>\n");

        if !bg_image.is_empty() {
            html.push_str(
                "<tr>\n<th scope=\"row\">Remove Image</th>\n<td>\n<form method=\"post\">\n",
            );
            html.push_str("<input type=\"submit\" name=\"remove-background\" id=\"remove-background\" class=\"button\" value=\"Remove Background Image\"  /><br />\n");
            html.push_str("This will remove the background image. You will not be able to restore any customizations.\n</form>\n</td>\n</tr>\n");
        }

        if !opts.default_image.is_empty() && bg_image != opts.default_image {
            html.push_str("<tr>\n<th scope=\"row\">Restore Original Image</th>\n<td>\n<form method=\"post\">\n");
            html.push_str("<input type=\"submit\" name=\"reset-background\" id=\"reset-background\" class=\"button\" value=\"Restore Original Image\"  /><br />\n");
            html.push_str("This will restore the original background image. You will not be able to restore any customizations.\n</form>\n</td>\n</tr>\n");
        }

        if opts.can_upload_files {
            html.push_str("<tr>\n<th scope=\"row\">Select Image</th>\n<td><form enctype=\"multipart/form-data\" id=\"upload-form\" class=\"wp-upload-form\" method=\"post\">\n");
            html.push_str(
                "<p><label for=\"upload\">Choose an image from your computer:</label><br />\n",
            );
            html.push_str("<input type=\"file\" id=\"upload\" name=\"import\" />\n");
            html.push_str("<input type=\"hidden\" name=\"action\" value=\"save\" />\n");
            html.push_str("<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"Upload\"  /></p>\n");
            html.push_str("<p><label for=\"choose-from-library-link\">Or choose an image from your media library:</label><br />\n");
            html.push_str("<button id=\"choose-from-library-link\" class=\"button\" data-choose=\"Choose a Background Image\" data-update=\"Set as background\">Choose Image</button></p>\n");
            html.push_str("</form>\n</td>\n</tr>\n");
        }

        html.push_str("</tbody>\n</table>\n");
        html.push_str("<h2>Display Options</h2>\n<form method=\"post\">\n<table class=\"form-table\" role=\"presentation\">\n<tbody>\n");

        if !bg_image.is_empty() {
            html.push_str("<input name=\"background-preset\" type=\"hidden\" value=\"custom\">\n");
            let bg_position = format!("{bg_pos_x} {bg_pos_y}");
            let groups: [&[(&str, &str, &str)]; 3] = [
                &[
                    ("left top", "Top Left", "dashicons dashicons-arrow-left-alt"),
                    ("center top", "Top", "dashicons dashicons-arrow-up-alt"),
                    (
                        "right top",
                        "Top Right",
                        "dashicons dashicons-arrow-right-alt",
                    ),
                ],
                &[
                    ("left center", "Left", "dashicons dashicons-arrow-left-alt"),
                    ("center center", "Center", "background-position-center-icon"),
                    (
                        "right center",
                        "Right",
                        "dashicons dashicons-arrow-right-alt",
                    ),
                ],
                &[
                    (
                        "left bottom",
                        "Bottom Left",
                        "dashicons dashicons-arrow-left-alt",
                    ),
                    (
                        "center bottom",
                        "Bottom",
                        "dashicons dashicons-arrow-down-alt",
                    ),
                    (
                        "right bottom",
                        "Bottom Right",
                        "dashicons dashicons-arrow-right-alt",
                    ),
                ],
            ];
            html.push_str("<tr>\n<th scope=\"row\">Image Position</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Image Position</span></legend>\n<div class=\"background-position-control\">\n");
            for group in groups {
                html.push_str("<div class=\"button-group\">\n");
                for (val, label, icon) in group {
                    let chk = checked_attr(val, &bg_position);
                    html.push_str(&format!(
                        "<label><input class=\"ui-helper-hidden-accessible\" name=\"background-position\" type=\"radio\" value=\"{val}\"{chk}><span class=\"button display-options position\"><span class=\"{icon}\" aria-hidden=\"true\"></span></span><span class=\"screen-reader-text\">{label}</span></label>\n"
                    ));
                }
                html.push_str("</div>\n");
            }
            html.push_str("</div>\n</fieldset></td>\n</tr>\n");

            html.push_str("<tr>\n<th scope=\"row\"><label for=\"background-size\">Image Size</label></th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Image Size</span></legend>\n<select id=\"background-size\" name=\"background-size\">\n");
            html.push_str(&format!(
                "<option value=\"auto\"{}>Original</option>\n",
                selected_attr("auto", &bg_size)
            ));
            html.push_str(&format!(
                "<option value=\"contain\"{}>Fit to Screen</option>\n",
                selected_attr("contain", &bg_size)
            ));
            html.push_str(&format!(
                "<option value=\"cover\"{}>Fill Screen</option>\n",
                selected_attr("cover", &bg_size)
            ));
            html.push_str("</select>\n</fieldset></td>\n</tr>\n");

            html.push_str("<tr>\n<th scope=\"row\">Repeat</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Repeat</span></legend>\n<input name=\"background-repeat\" type=\"hidden\" value=\"no-repeat\">\n");
            html.push_str(&format!(
                "<label><input type=\"checkbox\" name=\"background-repeat\" value=\"repeat\"{}> Repeat Background Image</label>\n",
                checked_attr("repeat", &bg_repeat)
            ));
            html.push_str("</fieldset></td>\n</tr>\n");

            html.push_str("<tr>\n<th scope=\"row\">Scroll</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Scroll</span></legend>\n<input name=\"background-attachment\" type=\"hidden\" value=\"fixed\">\n");
            html.push_str(&format!(
                "<label><input type=\"checkbox\" name=\"background-attachment\" value=\"scroll\" {}> Scroll with Page</label>\n",
                checked_attr("scroll", &bg_attachment)
            ));
            html.push_str("</fieldset></td>\n</tr>\n");
        }

        let default_color_attr = if !opts.default_color.is_empty() {
            format!(" data-default-color=\"#{}\"", esc_attr(&opts.default_color))
        } else {
            String::new()
        };
        html.push_str(&format!(
            "<tr>\n<th scope=\"row\">Background Color</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Background Color</span></legend>\n<input type=\"text\" name=\"background-color\" id=\"background-color\" value=\"#{}\"{default_color_attr}>\n</fieldset></td>\n</tr>\n",
            esc_attr(&bg_color)
        ));
        html.push_str("</tbody>\n</table>\n");
        html.push_str("<p class=\"submit\"><input type=\"submit\" name=\"save-background-options\" id=\"save-background-options\" class=\"button button-primary\" value=\"Save Changes\"  /></p>\n");
        html.push_str("</form>\n</div>\n");
        html
    }

    /// `Custom_Background::handle_upload()` (plus `wp_create_file_in_uploads` filter).
    pub(crate) fn handle_upload(
        &mut self,
        ctx: &mut Ctx,
        file_path: Option<&str>,
        url: &str,
        mime_type: &str,
        attachment_id: i64,
        thumb_url: &str,
    ) -> HandleUploadResult {
        let Some(file_path) = file_path else {
            return HandleUploadResult {
                updated: self.updated,
                error: None,
                attachment_id: 0,
                filtered_file: String::new(),
                background_image: String::new(),
                background_image_thumb: String::new(),
            };
        };

        if !mime_type.starts_with("image/") {
            return HandleUploadResult {
                updated: self.updated,
                error: Some(
                    "The uploaded file is not a valid image. Please try again.".to_string(),
                ),
                attachment_id: 0,
                filtered_file: String::new(),
                background_image: String::new(),
                background_image_thumb: String::new(),
            };
        }

        let stylesheet = wprs_options::get(ctx, "stylesheet", None)
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();

        if attachment_id > 0 {
            let _ = meta::update(
                ctx,
                MetaType::Post,
                attachment_id as u64,
                b"_wp_attachment_is_custom_background",
                text(&stylesheet),
            );
        }

        let clean_url = wprs_formatting::url::esc_url_raw(ctx, text(url), Value::Null)
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_else(|_| url.to_string());
        let clean_thumb = wprs_formatting::url::esc_url_raw(ctx, text(thumb_url), Value::Null)
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_else(|_| thumb_url.to_string());

        let _ = crate::theme_functions::set_theme_mod(ctx, "background_image", text(&clean_url));
        let _ = crate::theme_functions::set_theme_mod(
            ctx,
            "background_image_thumb",
            text(&clean_thumb),
        );

        let filtered = apply_filters(
            ctx,
            "wp_create_file_in_uploads",
            text(file_path),
            &[Value::Int(attachment_id)],
        );
        let filtered_file = String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned();

        self.updated = true;
        HandleUploadResult {
            updated: true,
            error: None,
            attachment_id,
            filtered_file,
            background_image: clean_url,
            background_image_thumb: clean_thumb,
        }
    }

    /// `Custom_Background::ajax_background_add()`
    pub(crate) fn ajax_background_add(
        ctx: &mut Ctx,
        attachment_id: i64,
        can_edit_theme_options: bool,
    ) -> bool {
        if !can_edit_theme_options || attachment_id < 1 {
            return false;
        }
        let stylesheet = wprs_options::get(ctx, "stylesheet", None)
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let _ = meta::update(
            ctx,
            MetaType::Post,
            attachment_id as u64,
            b"_wp_attachment_is_custom_background",
            text(&stylesheet),
        );
        true
    }

    /// `Custom_Background::attachment_fields_to_edit( $form_fields )` (deprecated 3.5.0).
    pub(crate) fn attachment_fields_to_edit(form_fields: &Value) -> Value {
        form_fields.clone()
    }

    /// `Custom_Background::filter_upload_tabs( $tabs )` (deprecated 3.5.0).
    pub(crate) fn filter_upload_tabs(tabs: &Value) -> Value {
        tabs.clone()
    }

    /// `Custom_Background::wp_set_background_image()` (deprecated 3.5.0, fires `image_size_names_choose`).
    pub(crate) fn wp_set_background_image(
        ctx: &mut Ctx,
        attachment_id: Option<i64>,
        size_param: &str,
        can_edit_theme_options: bool,
    ) -> Value {
        let mut out = PhpArray::new();
        let Some(att_id) = attachment_id else {
            out.insert(key("ok"), Value::Bool(false));
            return Value::Array(out);
        };
        if !can_edit_theme_options {
            out.insert(key("ok"), Value::Bool(false));
            return Value::Array(out);
        }

        let mut default_sizes = PhpArray::new();
        default_sizes.insert(key("thumbnail"), text("Thumbnail"));
        default_sizes.insert(key("medium"), text("Medium"));
        default_sizes.insert(key("large"), text("Large"));
        default_sizes.insert(key("full"), text("Full Size"));

        let filtered_sizes = apply_filters(
            ctx,
            "image_size_names_choose",
            Value::Array(default_sizes),
            &[],
        );
        let mut allowed_sizes: Vec<String> = Vec::new();
        if let Value::Array(arr) = filtered_sizes {
            for (k, _) in arr.iter() {
                let s = match k {
                    Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                    Key::Int(i) => i.to_string(),
                };
                allowed_sizes.push(s);
            }
        }

        let chosen_size = if allowed_sizes.iter().any(|s| s == size_param) {
            esc_attr(size_param)
        } else {
            "thumbnail".to_string()
        };

        let stylesheet = wprs_options::get(ctx, "stylesheet", None)
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or_default();
        let _ = meta::update(
            ctx,
            MetaType::Post,
            att_id as u64,
            b"_wp_attachment_is_custom_background",
            text(&stylesheet),
        );

        let url = wprs_theme::attachment::wp_get_attachment_image_src(
            ctx,
            att_id,
            chosen_size.as_bytes(),
        )
        .ok()
        .flatten()
        .map(|(u, _, _)| String::from_utf8_lossy(&u).into_owned())
        .unwrap_or_default();
        let thumb = wprs_theme::attachment::wp_get_attachment_image_src(ctx, att_id, b"thumbnail")
            .ok()
            .flatten()
            .map(|(u, _, _)| String::from_utf8_lossy(&u).into_owned())
            .unwrap_or_default();

        let clean_url = wprs_formatting::url::esc_url_raw(ctx, text(&url), Value::Null)
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or(url);
        let clean_thumb = wprs_formatting::url::esc_url_raw(ctx, text(&thumb), Value::Null)
            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
            .unwrap_or(thumb);

        let _ = crate::theme_functions::set_theme_mod(ctx, "background_image", text(&clean_url));
        let _ = crate::theme_functions::set_theme_mod(
            ctx,
            "background_image_thumb",
            text(&clean_thumb),
        );

        let _ = ctx.query_rows(&format!("SELECT COUNT(*) FROM {}posts", ctx.table_prefix()));

        out.insert(key("ok"), Value::Bool(true));
        out.insert(key("size"), text(&chosen_size));
        out.insert(key("background_image"), text(&clean_url));
        out.insert(key("background_image_thumb"), text(&clean_thumb));
        Value::Array(out)
    }
}
