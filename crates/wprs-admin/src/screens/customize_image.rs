//! Ported Customize image controls and settings:
//! - `WP_Customize_Image_Control` (`wp-includes/customize/class-wp-customize-image-control.php`)
//! - `WP_Customize_Background_Image_Control` (`wp-includes/customize/class-wp-customize-background-image-control.php`)
//! - `WP_Customize_Background_Image_Setting` (`wp-includes/customize/class-wp-customize-background-image-setting.php`)
//! - `WP_Customize_Header_Image_Control` (`wp-includes/customize/class-wp-customize-header-image-control.php`)
//! - `WP_Customize_Header_Image_Setting` (`wp-includes/customize/class-wp-customize-header-image-setting.php`)

use std::collections::BTreeMap;

use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

use crate::Ctx;
use crate::admin::custom_header;
use crate::theme_functions::{get_header_image, remove_theme_mod, set_theme_mod};

type Result<T> = std::result::Result<T, String>;

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn is_scalar(v: &Value) -> bool {
    matches!(
        v,
        Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
    )
}

fn absint(v: &Value) -> i64 {
    match v {
        Value::Int(n) => n.unsigned_abs() as i64,
        Value::Float(f) => (*f as i64).unsigned_abs() as i64,
        Value::Bool(b) => i64::from(*b),
        Value::String(s) => {
            let trimmed = String::from_utf8_lossy(s);
            let trimmed = trimmed.trim_start();
            let mut end = 0;
            for (i, ch) in trimmed.char_indices() {
                if (i == 0 && (ch == '+' || ch == '-')) || ch.is_ascii_digit() {
                    end = i + ch.len_utf8();
                } else {
                    break;
                }
            }
            trimmed[..end].parse::<i64>().unwrap_or(0).unsigned_abs() as i64
        }
        _ => 0,
    }
}

fn php_is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(n) => *n != 0,
        Value::Float(f) => *f != 0.0,
        Value::String(s) => !s.is_empty() && s.as_slice() != b"0",
        Value::Array(a) => !a.is_empty(),
        Value::Object { .. } => true,
    }
}

fn fire_deprecated_function(ctx: &mut Ctx, function: &str, version: &str) {
    do_action(
        ctx,
        "deprecated_function_run",
        &[text(function), text(""), text(version)],
    );
}

/// `WP_Customize_Image_Control` (`wp-includes/customize/class-wp-customize-image-control.php`).
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct WpCustomizeImageControl {
    pub(crate) control_type: String,
    pub(crate) mime_type: String,
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) section: String,
}

impl WpCustomizeImageControl {
    pub(crate) fn new(id: &str, label: &str, section: &str) -> Self {
        Self {
            control_type: "image".to_owned(),
            mime_type: "image".to_owned(),
            id: id.to_owned(),
            label: label.to_owned(),
            section: section.to_owned(),
        }
    }

    /// `WP_Customize_Image_Control::prepare_control()` (deprecated 4.1.0, empty no-op).
    pub(crate) fn prepare_control(&mut self) {}

    /// `WP_Customize_Image_Control::add_tab( $id, $label, $callback )` (deprecated 4.1.0).
    pub(crate) fn add_tab(&mut self, ctx: &mut Ctx, _id: &str, _label: &str, _callback: &str) {
        fire_deprecated_function(ctx, "WP_Customize_Image_Control::add_tab", "4.1.0");
    }

    /// `WP_Customize_Image_Control::remove_tab( $id )` (deprecated 4.1.0).
    pub(crate) fn remove_tab(&mut self, ctx: &mut Ctx, _id: &str) {
        fire_deprecated_function(ctx, "WP_Customize_Image_Control::remove_tab", "4.1.0");
    }

    /// `WP_Customize_Image_Control::print_tab_image( $url, $thumbnail_url = null )` (deprecated 4.1.0).
    pub(crate) fn print_tab_image(
        &mut self,
        ctx: &mut Ctx,
        _url: &str,
        _thumbnail_url: Option<&str>,
    ) {
        fire_deprecated_function(ctx, "WP_Customize_Image_Control::print_tab_image", "4.1.0");
    }
}

/// `WP_Customize_Background_Image_Control`
/// (`wp-includes/customize/class-wp-customize-background-image-control.php`).
#[derive(Debug, Clone)]
pub(crate) struct WpCustomizeBackgroundImageControl {
    pub(crate) control_type: String,
    pub(crate) mime_type: String,
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) section: String,
}

impl WpCustomizeBackgroundImageControl {
    /// `WP_Customize_Background_Image_Control::__construct( $manager )`.
    pub(crate) fn new() -> Self {
        Self {
            control_type: "background".to_owned(),
            mime_type: "image".to_owned(),
            id: "background_image".to_owned(),
            label: "Background Image".to_owned(),
            section: "background_image".to_owned(),
        }
    }

    /// `WP_Customize_Background_Image_Control::enqueue()`.
    ///
    /// Returns the `_wpCustomizeBackground` localized payload passed to
    /// `wp_localize_script( 'customize-controls', '_wpCustomizeBackground', ... )`.
    pub(crate) fn enqueue(&self, ctx: &mut Ctx, nonce_add: &str) -> PhpArray {
        let custom_bg =
            wprs_theme::classic::supports::get_theme_support(ctx, "custom-background", &[]);
        let defaults = match custom_bg {
            Value::Array(ref arr) => match arr.get(&Key::Int(0)) {
                Some(v) if php_is_truthy(v) => v.clone(),
                _ => Value::Array(PhpArray::new()),
            },
            _ => Value::Array(PhpArray::new()),
        };

        let mut nonces = PhpArray::new();
        nonces.insert(key("add"), text(nonce_add));

        let mut payload = PhpArray::new();
        payload.insert(key("defaults"), defaults);
        payload.insert(key("nonces"), Value::Array(nonces));
        payload
    }
}

/// `WP_Customize_Background_Image_Setting`
/// (`wp-includes/customize/class-wp-customize-background-image-setting.php`).
#[derive(Debug, Clone)]
pub(crate) struct WpCustomizeBackgroundImageSetting {
    pub(crate) id: String,
}

impl WpCustomizeBackgroundImageSetting {
    pub(crate) fn new() -> Self {
        Self {
            id: "background_image_thumb".to_owned(),
        }
    }

    /// `WP_Customize_Background_Image_Setting::update( $value )`.
    pub(crate) fn update(&self, ctx: &mut Ctx, _value: &Value) -> Result<bool> {
        remove_theme_mod(ctx, "background_image_thumb")?;
        Ok(true)
    }
}

/// `WP_Customize_Header_Image_Control`
/// (`wp-includes/customize/class-wp-customize-header-image-control.php`).
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct WpCustomizeHeaderImageControl {
    pub(crate) control_type: String,
    pub(crate) mime_type: String,
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) settings: BTreeMap<String, String>,
    pub(crate) section: String,
    pub(crate) removed: String,
    pub(crate) get_url: Option<String>,
    pub(crate) uploaded_headers: Value,
    pub(crate) default_headers: Value,
}

impl WpCustomizeHeaderImageControl {
    /// `WP_Customize_Header_Image_Control::__construct( $manager )`.
    pub(crate) fn new() -> Self {
        let mut settings = BTreeMap::new();
        settings.insert("default".to_owned(), "header_image".to_owned());
        settings.insert("data".to_owned(), "header_image_data".to_owned());
        Self {
            control_type: "header".to_owned(),
            mime_type: "image".to_owned(),
            id: "header_image".to_owned(),
            label: "Header Image".to_owned(),
            settings,
            section: "header_image".to_owned(),
            removed: "remove-header".to_owned(),
            // WP_Customize_Control::__construct only assigns declared properties;
            // `get_url` is not declared on WP_Customize_Header_Image_Control or its parents.
            get_url: None,
            uploaded_headers: Value::Null,
            default_headers: Value::Null,
        }
    }

    /// `WP_Customize_Header_Image_Control::prepare_control()`.
    pub(crate) fn prepare_control(&mut self, has_custom_image_header: bool) -> bool {
        if !has_custom_image_header {
            return false;
        }
        self.default_headers = custom_header::get_default_header_images();
        self.uploaded_headers = custom_header::get_uploaded_header_images();
        true
    }

    /// `WP_Customize_Header_Image_Control::get_current_image_src()`.
    pub(crate) fn get_current_image_src(&self, ctx: &mut Ctx) -> Result<Value> {
        let Some(ref get_url) = self.get_url else {
            return Ok(Value::Null);
        };
        if get_url == "get_header_image" {
            match get_header_image(ctx)? {
                Some(url) if !url.is_empty() => Ok(Value::String(url)),
                _ => Ok(Value::Bool(false)),
            }
        } else {
            Ok(Value::Null)
        }
    }

    /// `WP_Customize_Header_Image_Control::enqueue()`.
    ///
    /// Returns the `_wpCustomizeHeader` localized payload passed to
    /// `wp_localize_script( 'customize-views', '_wpCustomizeHeader', ... )`.
    pub(crate) fn enqueue(
        &mut self,
        ctx: &mut Ctx,
        has_custom_image_header: bool,
        nonce_add: &str,
        nonce_remove: &str,
    ) -> Result<PhpArray> {
        self.prepare_control(has_custom_image_header);

        let width = absint(&wprs_theme::classic::supports::get_theme_support(
            ctx,
            "custom-header",
            &[text("width")],
        ));
        let height = absint(&wprs_theme::classic::supports::get_theme_support(
            ctx,
            "custom-header",
            &[text("height")],
        ));
        let flex_width = absint(&wprs_theme::classic::supports::get_theme_support(
            ctx,
            "custom-header",
            &[text("flex-width")],
        ));
        let flex_height = absint(&wprs_theme::classic::supports::get_theme_support(
            ctx,
            "custom-header",
            &[text("flex-height")],
        ));
        let current_img_src = self.get_current_image_src(ctx)?;

        let mut data = PhpArray::new();
        data.insert(key("width"), Value::Int(width));
        data.insert(key("height"), Value::Int(height));
        data.insert(key("flex-width"), Value::Int(flex_width));
        data.insert(key("flex-height"), Value::Int(flex_height));
        data.insert(key("currentImgSrc"), current_img_src);

        let mut nonces = PhpArray::new();
        nonces.insert(key("add"), text(nonce_add));
        nonces.insert(key("remove"), text(nonce_remove));

        let mut payload = PhpArray::new();
        payload.insert(key("data"), Value::Array(data));
        payload.insert(key("nonces"), Value::Array(nonces));
        payload.insert(key("uploads"), self.uploaded_headers.clone());
        payload.insert(key("defaults"), self.default_headers.clone());
        Ok(payload)
    }

    /// `WP_Customize_Header_Image_Control::print_header_image_template()`.
    pub(crate) fn print_header_image_template() -> String {
        concat!(
            "\t\t<script type=\"text/template\" id=\"tmpl-header-choice\">\n",
            "\t\t\t<# if (data.random) { #>\n",
            "\t\t\t<button type=\"button\" class=\"button display-options random\">\n",
            "\t\t\t\t<span class=\"dashicons dashicons-randomize dice\"></span>\n",
            "\t\t\t\t<# if ( data.type === 'uploaded' ) { #>\n",
            "\t\t\t\t\tRandomize uploaded headers\t\t\t\t<# } else if ( data.type === 'default' ) { #>\n",
            "\t\t\t\t\tRandomize suggested headers\t\t\t\t<# } #>\n",
            "\t\t\t</button>\n",
            "\n",
            "\t\t\t<# } else { #>\n",
            "\n",
            "\t\t\t<button type=\"button\" class=\"choice thumbnail\"\n",
            "\t\t\t\tdata-customize-image-value=\"{{data.header.url}}\"\n",
            "\t\t\t\tdata-customize-header-image-data=\"{{JSON.stringify(data.header)}}\">\n",
            "\t\t\t\t<span class=\"screen-reader-text\">\n",
            "\t\t\t\t\tSet image\t\t\t\t</span>\n",
            "\t\t\t\t<img src=\"{{data.header.thumbnail_url}}\" alt=\"{{data.header.alt_text || data.header.description}}\" />\n",
            "\t\t\t</button>\n",
            "\n",
            "\t\t\t<# if ( data.type === 'uploaded' ) { #>\n",
            "\t\t\t\t<button type=\"button\" class=\"dashicons dashicons-no close\">\n",
            "\t\t\t\t\t<span class=\"screen-reader-text\">\n",
            "\t\t\t\t\t\tRemove image\t\t\t\t\t</span>\n",
            "\t\t\t\t</button>\n",
            "\t\t\t<# } #>\n",
            "\n",
            "\t\t\t<# } #>\n",
            "\t\t</script>\n",
            "\n",
            "\t\t<script type=\"text/template\" id=\"tmpl-header-current\">\n",
            "\t\t\t<# if (data.choice) { #>\n",
            "\t\t\t\t<# if (data.random) { #>\n",
            "\n",
            "\t\t\t<div class=\"placeholder\">\n",
            "\t\t\t\t<span class=\"dashicons dashicons-randomize dice\"></span>\n",
            "\t\t\t\t<# if ( data.type === 'uploaded' ) { #>\n",
            "\t\t\t\t\tRandomizing uploaded headers\t\t\t\t<# } else if ( data.type === 'default' ) { #>\n",
            "\t\t\t\t\tRandomizing suggested headers\t\t\t\t<# } #>\n",
            "\t\t\t</div>\n",
            "\n",
            "\t\t\t\t<# } else { #>\n",
            "\n",
            "\t\t\t<img src=\"{{data.header.thumbnail_url}}\" alt=\"{{data.header.alt_text || data.header.description}}\" />\n",
            "\n",
            "\t\t\t\t<# } #>\n",
            "\t\t\t<# } #>\n",
            "\t\t</script>\n",
            "\t\t",
        )
        .to_owned()
    }

    /// `WP_Customize_Header_Image_Control::render_content()`.
    pub(crate) fn render_content(&self, ctx: &mut Ctx, can_upload_files: bool) -> Result<String> {
        let current_src = self.get_current_image_src(ctx)?;
        let has_current = php_is_truthy(&current_src);
        let visibility = if has_current {
            ""
        } else {
            " style=\"display:none\" "
        };
        let width = absint(&wprs_theme::classic::supports::get_theme_support(
            ctx,
            "custom-header",
            &[text("width")],
        ));
        let height = absint(&wprs_theme::classic::supports::get_theme_support(
            ctx,
            "custom-header",
            &[text("height")],
        ));
        let supports_video = php_is_truthy(&wprs_theme::classic::supports::get_theme_support(
            ctx,
            "custom-header",
            &[text("video")],
        ));

        let mut out = String::new();
        out.push_str("\t\t<div class=\"customize-control-content\">\n\t\t\t");
        if supports_video {
            out.push_str("<span class=\"customize-control-title\">");
            out.push_str(&self.label);
            out.push_str("</span>");
        }
        out.push_str(
            "\t\t\t<div class=\"customize-control-notifications-container\"></div>\n\t\t\t<p class=\"customizer-section-intro customize-control-description\">\n\t\t\t\t",
        );
        if supports_video {
            out.push_str("Click &#8220;Add Image&#8221; to upload an image file from your computer. Your theme works best with an image that matches the size of your video &#8212; you&#8217;ll be able to crop your image once you upload it for a perfect fit.");
        } else if width != 0 && height != 0 {
            out.push_str(&format!(
                "Click &#8220;Add Image&#8221; to upload an image file from your computer. Your theme works best with an image with a header size of <strong>{width} &times; {height}</strong> pixels &#8212; you&#8217;ll be able to crop your image once you upload it for a perfect fit."
            ));
        } else if width != 0 {
            out.push_str(&format!(
                "Click &#8220;Add Image&#8221; to upload an image file from your computer. Your theme works best with an image with a header width of <strong>{width}</strong> pixels &#8212; you&#8217;ll be able to crop your image once you upload it for a perfect fit."
            ));
        } else {
            out.push_str(&format!(
                "Click &#8220;Add Image&#8221; to upload an image file from your computer. Your theme works best with an image with a header height of <strong>{height}</strong> pixels &#8212; you&#8217;ll be able to crop your image once you upload it for a perfect fit."
            ));
        }
        out.push_str(
            "\t\t\t</p>\n\t\t\t<div class=\"current\">\n\t\t\t\t<label for=\"header_image-button\">\n\t\t\t\t\t<span class=\"customize-control-title\">\n\t\t\t\t\t\tCurrent header\t\t\t\t\t</span>\n\t\t\t\t</label>\n\t\t\t\t<div class=\"container\">\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t\t<div class=\"actions\">\n\t\t\t\t",
        );
        if can_upload_files {
            let not_selected_class = if !has_current {
                ""
            } else {
                "customize-header-image-not-selected"
            };
            out.push_str(&format!(
                "\t\t\t\t<button type=\"button\"{visibility} class=\"button remove\" aria-label=\"Hide header image\">Hide image</button>\n\t\t\t\t<button type=\"button\" class=\"button new {not_selected_class}\" id=\"header_image-button\" aria-label=\"Add Header Image\">Add Image</button>\n\t\t\t\t"
            ));
        }
        out.push_str(
            "\t\t\t</div>\n\t\t\t<div class=\"choices\">\n\t\t\t\t<span class=\"customize-control-title header-previously-uploaded\">\n\t\t\t\t\tPreviously uploaded\t\t\t\t</span>\n\t\t\t\t<div class=\"uploaded\">\n\t\t\t\t\t<div class=\"list\">\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t\t<span class=\"customize-control-title header-default\">\n\t\t\t\t\tSuggested\t\t\t\t</span>\n\t\t\t\t<div class=\"default\">\n\t\t\t\t\t<div class=\"list\">\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t</div>\n\t\t",
        );
        Ok(out)
    }
}

/// `WP_Customize_Header_Image_Setting`
/// (`wp-includes/customize/class-wp-customize-header-image-setting.php`).
#[derive(Debug, Clone)]
pub(crate) struct WpCustomizeHeaderImageSetting {
    pub(crate) id: String,
}

impl WpCustomizeHeaderImageSetting {
    pub(crate) fn new() -> Self {
        Self {
            id: "header_image_data".to_owned(),
        }
    }

    /// `WP_Customize_Header_Image_Setting::update( $value )`.
    pub(crate) fn update(
        &self,
        ctx: &mut Ctx,
        value: &Value,
        header_image_post_value: Option<&Value>,
    ) -> Result<bool> {
        let effective = if !php_is_truthy(value) {
            header_image_post_value.unwrap_or(&Value::Null)
        } else {
            value
        };
        let choice = match effective {
            Value::Array(arr) => match arr.get(&key("choice")) {
                Some(c) if !matches!(c, Value::Null) => c,
                _ => effective,
            },
            _ => effective,
        };
        match choice {
            Value::String(s) => match s.as_slice() {
                b"remove-header" => {
                    set_theme_mod(ctx, "header_image", text("remove-header"))?;
                    remove_theme_mod(ctx, "header_image_data")?;
                }
                b"random-default-image" | b"random-uploaded-image" => {
                    set_theme_mod(ctx, "header_image", Value::String(s.clone()))?;
                    remove_theme_mod(ctx, "header_image_data")?;
                }
                _ => {}
            },
            Value::Array(arr) => {
                if let (Some(att_id), Some(url_val)) =
                    (arr.get(&key("attachment_id")), arr.get(&key("url")))
                    && !matches!(att_id, Value::Null)
                    && !matches!(url_val, Value::Null)
                {
                    let url_bytes = url_val.to_string_bytes();
                    let sanitized_url = crate::login::sanitize_url(ctx, &url_bytes)?;
                    let mut header_data = PhpArray::new();
                    header_data.insert(key("attachment_id"), att_id.clone());
                    header_data.insert(key("url"), Value::String(sanitized_url.clone()));
                    header_data.insert(key("thumbnail_url"), Value::String(sanitized_url.clone()));
                    header_data.insert(
                        key("height"),
                        arr.get(&key("height")).cloned().unwrap_or(Value::Null),
                    );
                    header_data.insert(
                        key("width"),
                        arr.get(&key("width")).cloned().unwrap_or(Value::Null),
                    );
                    set_theme_mod(ctx, "header_image", Value::String(sanitized_url))?;
                    set_theme_mod(ctx, "header_image_data", Value::Array(header_data))?;
                }
            }
            _ => {}
        }
        Ok(true)
    }

    /// `WP_Customize_Header_Image_Setting::sanitize( $value )`.
    ///
    /// Returns `Ok(Ok(val))` on success (including `Value::Null` for invalid),
    /// or `Ok(Err((code, message)))` when returning a `WP_Error`.
    pub(crate) fn sanitize(
        &self,
        ctx: &mut Ctx,
        value: &Value,
    ) -> Result<std::result::Result<Value, (String, String)>> {
        let sanitized = match value {
            Value::Array(arr)
                if arr
                    .get(&key("choice"))
                    .is_some_and(|v| !matches!(v, Value::Null)) =>
            {
                let choice_val = arr.get(&key("choice")).unwrap();
                match Self::sanitize_choice(ctx, choice_val)? {
                    Err(err) => return Ok(Err(err)),
                    Ok(Value::Null) => return Ok(Ok(Value::Null)),
                    Ok(choice) => {
                        let mut wrapped = PhpArray::new();
                        wrapped.insert(key("choice"), choice);
                        Value::Array(wrapped)
                    }
                }
            }
            _ => match Self::sanitize_choice(ctx, value)? {
                Err(err) => return Ok(Err(err)),
                Ok(Value::Null) => return Ok(Ok(Value::Null)),
                Ok(v) => v,
            },
        };

        let hook_name = format!("customize_sanitize_{}", self.id);
        let filtered = apply_filters(ctx, &hook_name, sanitized, &[text(&self.id)]);
        Ok(Ok(filtered))
    }

    /// `WP_Customize_Header_Image_Setting::sanitize_choice( $value )`.
    pub(crate) fn sanitize_choice(
        ctx: &mut Ctx,
        value: &Value,
    ) -> Result<std::result::Result<Value, (String, String)>> {
        if let Value::String(bytes) = value {
            let cleaned =
                wprs_formatting::text::sanitize_text_field(ctx, Value::String(bytes.clone()))
                    .map_err(|e| format!("{e:?}"))?;
            return Ok(Ok(cleaned));
        }
        let arr = match value {
            Value::Array(a) => a,
            Value::Object { properties, .. } => properties,
            _ => return Ok(Ok(Value::Null)),
        };

        let mut sanitized = PhpArray::new();

        if let Some(v) = arr.get(&key("attachment_id"))
            && !matches!(v, Value::Null)
        {
            if !is_scalar(v) {
                return Ok(Ok(Value::Null));
            }
            let attachment_id = absint(v);
            if attachment_id > 0 {
                let prefix = ctx.database.prefix().to_owned();
                let rows = ctx
                    .database
                    .query_rows(
                        &mut ctx.connection,
                        &format!(
                            "SELECT post_mime_type FROM {prefix}posts WHERE ID = {attachment_id} LIMIT 1"
                        ),
                    )
                    .map_err(|e| format!("{e:?}"))?;
                let is_image = rows
                    .into_iter()
                    .next()
                    .and_then(|row| row.into_iter().next())
                    .and_then(|(_, v)| v)
                    .is_some_and(|mime| mime.starts_with(b"image/"));
                if !is_image {
                    return Ok(Ok(Value::Null));
                }
            }
            sanitized.insert(key("attachment_id"), Value::Int(attachment_id));
        }

        if let Some(v) = arr.get(&key("url"))
            && !matches!(v, Value::Null)
        {
            let Value::String(bytes) = v else {
                return Ok(Ok(Value::Null));
            };
            let url = crate::login::sanitize_url(ctx, bytes)?;
            if url.is_empty() {
                return Ok(Err(("invalid_url".to_owned(), "Invalid URL.".to_owned())));
            }
            sanitized.insert(key("url"), Value::String(url));
        }

        if let Some(v) = arr.get(&key("thumbnail_url"))
            && !matches!(v, Value::Null)
        {
            let Value::String(bytes) = v else {
                return Ok(Ok(Value::Null));
            };
            let url = crate::login::sanitize_url(ctx, bytes)?;
            if url.is_empty() {
                return Ok(Err(("invalid_url".to_owned(), "Invalid URL.".to_owned())));
            }
            sanitized.insert(key("thumbnail_url"), Value::String(url));
        }

        if let Some(v) = arr.get(&key("timestamp"))
            && !matches!(v, Value::Null)
        {
            if !is_scalar(v) {
                return Ok(Ok(Value::Null));
            }
            sanitized.insert(key("timestamp"), Value::Int(absint(v)));
        }

        if let Some(v) = arr.get(&key("width"))
            && !matches!(v, Value::Null)
        {
            if !is_scalar(v) {
                return Ok(Ok(Value::Null));
            }
            sanitized.insert(key("width"), Value::Int(absint(v)));
        }

        if let Some(v) = arr.get(&key("height"))
            && !matches!(v, Value::Null)
        {
            if !is_scalar(v) {
                return Ok(Ok(Value::Null));
            }
            sanitized.insert(key("height"), Value::Int(absint(v)));
        }

        if let Some(v) = arr.get(&key("alt_text"))
            && !matches!(v, Value::Null)
        {
            let Value::String(bytes) = v else {
                return Ok(Ok(Value::Null));
            };
            let cleaned =
                wprs_formatting::text::sanitize_text_field(ctx, Value::String(bytes.clone()))
                    .map_err(|e| format!("{e:?}"))?;
            sanitized.insert(key("alt_text"), cleaned);
        }

        if let Some(v) = arr.get(&key("attachment_parent"))
            && !matches!(v, Value::Null)
        {
            if !is_scalar(v) {
                return Ok(Ok(Value::Null));
            }
            sanitized.insert(key("attachment_parent"), Value::Int(absint(v)));
        }

        Ok(Ok(Value::Array(sanitized)))
    }
}
