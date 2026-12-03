//! `render_control_template_scripts()` of `WP_Widget_Media`, `WP_Widget_Media_Image`,
//! `WP_Widget_Media_Gallery`, `WP_Widget_Text` and `WP_Widget_Custom_HTML`: the underscore
//! templates the widget screen prints. The output follows PHP's rule that a newline directly
//! after `?>` is swallowed.

use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::kses::KsesContext;
use wprs_formatting::query_arg::wp_admin_notice;
use wprs_php::{Key, PhpArray, Value};

fn s(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

fn html<C: EscapeContext>(ctx: &mut C, text: &[u8]) -> Vec<u8> {
    esc_html(ctx, text)
        .map(|v| v.to_string_bytes())
        .unwrap_or_default()
}

fn attr<C: EscapeContext>(ctx: &mut C, text: &[u8]) -> Vec<u8> {
    esc_attr(ctx, text)
        .map(|v| v.to_string_bytes())
        .unwrap_or_default()
}

/// `wp_admin_notice( $message, array( 'type' => 'error', 'additional_classes' => ... ) )`.
fn error_notice<C: KsesContext>(ctx: &mut C, message: &[u8], classes: &[&str]) -> Vec<u8> {
    let mut list = PhpArray::new();
    for (i, class) in classes.iter().enumerate() {
        list.insert(Key::Int(i as i64), s(class.as_bytes()));
    }
    let mut args = PhpArray::new();
    args.insert(Key::from_bytes(b"type".to_vec()), s(b"error"));
    args.insert(
        Key::from_bytes(b"additional_classes".to_vec()),
        Value::Array(list),
    );
    wp_admin_notice(ctx, message, &Value::Array(args), false).unwrap_or_default()
}

/// The labels `$this->l10n` holds that the templates print.
#[derive(Debug, Clone, Default)]
pub struct MediaLabels {
    pub add_media: Vec<u8>,
    pub edit_media: Vec<u8>,
    pub replace_media: Vec<u8>,
    pub missing_attachment: Vec<u8>,
}

/// `WP_Widget_Media::render_control_template_scripts()`.
pub fn media_control_template<C: EscapeContext>(
    ctx: &mut C,
    id_base: &[u8],
    labels: &MediaLabels,
) -> Vec<u8> {
    let id_base_attr = attr(ctx, id_base);
    let mut out = Vec::new();
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    put(b"\t\t<script type=\"text/html\" id=\"tmpl-widget-media-");
    put(&id_base_attr);
    put(b"-control\">\n\t\t\t<# var elementIdPrefix = 'el' + String( Math.random() ) + '_' #>\n\t\t\t<p>\n\t\t\t\t<label for=\"{{ elementIdPrefix }}title\">");
    put(&html(ctx, b"Title:"));
    put(b"</label>\n\t\t\t\t<input id=\"{{ elementIdPrefix }}title\" type=\"text\" class=\"widefat title\">\n\t\t\t</p>\n\t\t\t<div class=\"media-widget-preview ");
    put(&id_base_attr);
    put(b"\">\n\t\t\t\t<div class=\"attachment-media-view\">\n\t\t\t\t\t<button type=\"button\" class=\"select-media button-add-media not-selected\">\n\t\t\t\t\t\t");
    put(&html(ctx, &labels.add_media));
    put(b"\t\t\t\t\t</button>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t\t<p class=\"media-widget-buttons\">\n\t\t\t\t<button type=\"button\" class=\"button edit-media selected\">\n\t\t\t\t\t");
    put(&html(ctx, &labels.edit_media));
    put(b"\t\t\t\t</button>\n\t\t\t");
    if !labels.replace_media.is_empty() && labels.replace_media != b"0" {
        put(b"\t\t\t\t<button type=\"button\" class=\"button change-media select-media selected\">\n\t\t\t\t\t");
        put(&html(ctx, &labels.replace_media));
        put(b"\t\t\t\t</button>\n\t\t\t");
    }
    put(
        b"\t\t\t</p>\n\t\t\t<div class=\"media-widget-fields\">\n\t\t\t</div>\n\t\t</script>\n\t\t",
    );
    out
}

fn preview_errors<C: KsesContext>(ctx: &mut C, labels: &MediaLabels) -> (Vec<u8>, Vec<u8>) {
    let missing = error_notice(
        ctx,
        &labels.missing_attachment,
        &["notice-alt", "notice-missing-attachment"],
    );
    let unknown = error_notice(
        ctx,
        b"Unable to preview media due to an unknown error.",
        &["notice-alt"],
    );
    (missing, unknown)
}

fn no_alt_label<C: EscapeContext>(ctx: &mut C, filename_template: &str) -> Vec<u8> {
    let message =
        format!("The current image has no alternative text. The file name is: {filename_template}");
    attr(ctx, message.as_bytes())
}

/// `WP_Widget_Media_Image::render_control_template_scripts()` (the parent template first).
pub fn image_control_template<C: KsesContext>(
    ctx: &mut C,
    id_base: &[u8],
    labels: &MediaLabels,
) -> Vec<u8> {
    let mut out = media_control_template(ctx, id_base, labels);
    let (missing, unknown) = preview_errors(ctx, labels);
    let link_label = html(ctx, b"Link to:");
    let no_alt = no_alt_label(ctx, "{{ data.currentFilename }}");
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    put(b"\t\t<script type=\"text/html\" id=\"tmpl-wp-media-widget-image-fields\">\n\t\t\t<# var elementIdPrefix = 'el' + String( Math.random() ) + '_'; #>\n\t\t\t<# if ( data.url ) { #>\n\t\t\t<p class=\"media-widget-image-link\">\n\t\t\t\t<label for=\"{{ elementIdPrefix }}linkUrl\">");
    put(&link_label);
    put(b"</label>\n\t\t\t\t<input id=\"{{ elementIdPrefix }}linkUrl\" type=\"text\" class=\"widefat link\" value=\"{{ data.link_url }}\" placeholder=\"https://\" pattern=\"((\\w+:)?\\/\\/\\w.*|\\w+:(?!\\/\\/$)|\\/|\\?|#).*\">\n\t\t\t</p>\n\t\t\t<# } #>\n\t\t</script>\n\t\t<script type=\"text/html\" id=\"tmpl-wp-media-widget-image-preview\">\n\t\t\t<# if ( data.error && 'missing_attachment' === data.error ) { #>\n\t\t\t\t");
    put(&missing);
    put(b"\t\t\t<# } else if ( data.error ) { #>\n\t\t\t\t");
    put(&unknown);
    put(b"\t\t\t<# } else if ( data.url ) { #>\n\t\t\t\t<img class=\"attachment-thumb\" src=\"{{ data.url }}\" draggable=\"false\" alt=\"{{ data.alt }}\"\n\t\t\t\t\t<# if ( ! data.alt && data.currentFilename ) { #>\n\t\t\t\t\t\taria-label=\"\n\t\t\t\t\t\t");
    put(&no_alt);
    put(b"\t\t\t\t\t\t\"\n\t\t\t\t\t<# } #>\n\t\t\t\t/>\n\t\t\t<# } #>\n\t\t</script>\n\t\t");
    out
}

/// `WP_Widget_Media_Gallery::render_control_template_scripts()` (the parent template first).
pub fn gallery_control_template<C: EscapeContext>(
    ctx: &mut C,
    id_base: &[u8],
    labels: &MediaLabels,
) -> Vec<u8> {
    let mut out = media_control_template(ctx, id_base, labels);
    let no_alt = no_alt_label(ctx, "{{ attachment.filename }}");
    let add_media = html(ctx, &labels.add_media);
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    put(b"\t\t<script type=\"text/html\" id=\"tmpl-wp-media-widget-gallery-preview\">\n\t\t\t<#\n\t\t\tvar ids = _.filter( data.ids, function( id ) {\n\t\t\t\treturn ( id in data.attachments );\n\t\t\t} );\n\t\t\t#>\n\t\t\t<# if ( ids.length ) { #>\n\t\t\t\t<ul class=\"gallery media-widget-gallery-preview\" role=\"list\">\n\t\t\t\t\t<# _.each( ids, function( id, index ) { #>\n\t\t\t\t\t\t<# var attachment = data.attachments[ id ]; #>\n\t\t\t\t\t\t<# if ( index < 6 ) { #>\n\t\t\t\t\t\t\t<li class=\"gallery-item\">\n\t\t\t\t\t\t\t\t<div class=\"gallery-icon\">\n\t\t\t\t\t\t\t\t\t<img alt=\"{{ attachment.alt }}\"\n\t\t\t\t\t\t\t\t\t\t<# if ( index === 5 && data.ids.length > 6 ) { #> aria-hidden=\"true\" <# } #>\n\t\t\t\t\t\t\t\t\t\t<# if ( attachment.sizes.thumbnail ) { #>\n\t\t\t\t\t\t\t\t\t\t\tsrc=\"{{ attachment.sizes.thumbnail.url }}\" width=\"{{ attachment.sizes.thumbnail.width }}\" height=\"{{ attachment.sizes.thumbnail.height }}\"\n\t\t\t\t\t\t\t\t\t\t<# } else { #>\n\t\t\t\t\t\t\t\t\t\t\tsrc=\"{{ attachment.url }}\"\n\t\t\t\t\t\t\t\t\t\t<# } #>\n\t\t\t\t\t\t\t\t\t\t<# if ( ! attachment.alt && attachment.filename ) { #>\n\t\t\t\t\t\t\t\t\t\t\taria-label=\"\n\t\t\t\t\t\t\t\t\t\t\t");
    put(&no_alt);
    put(b"\t\t\t\t\t\t\t\t\t\t\t\"\n\t\t\t\t\t\t\t\t\t\t<# } #>\n\t\t\t\t\t\t\t\t\t/>\n\t\t\t\t\t\t\t\t\t<# if ( index === 5 && data.ids.length > 6 ) { #>\n\t\t\t\t\t\t\t\t\t<div class=\"gallery-icon-placeholder\">\n\t\t\t\t\t\t\t\t\t\t<p class=\"gallery-icon-placeholder-text\" aria-label=\"\n\t\t\t\t\t\t\t\t\t\t");
    put(b"Additional images added to this gallery: {{ data.ids.length - 5 }}");
    put(b"\t\t\t\t\t\t\t\t\t\t\">+{{ data.ids.length - 5 }}</p>\n\t\t\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t\t\t<# } #>\n\t\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t</li>\n\t\t\t\t\t\t<# } #>\n\t\t\t\t\t<# } ); #>\n\t\t\t\t</ul>\n\t\t\t<# } else { #>\n\t\t\t\t<div class=\"attachment-media-view\">\n\t\t\t\t\t<button type=\"button\" class=\"placeholder button-add-media\">");
    put(&add_media);
    put(b"</button>\n\t\t\t\t</div>\n\t\t\t<# } #>\n\t\t</script>\n\t\t");
    out
}

/// Page state the text and custom HTML templates read.
#[derive(Debug, Clone, Default)]
pub struct TextTemplateEnv {
    /// `explode( ',', get_user_meta( ..., 'dismissed_wp_pointers' ) )`.
    pub dismissed_pointers: Vec<Vec<u8>>,
    pub is_customize_preview: bool,
    pub can_unfiltered_html: bool,
    /// The keys of `wp_kses_allowed_html( 'post' )`.
    pub allowed_html_keys: Vec<Vec<u8>>,
}

/// `WP_Widget_Text::render_control_template_scripts()`.
pub fn text_control_template<C: EscapeContext>(ctx: &mut C, env: &TextTemplateEnv) -> Vec<u8> {
    let dismissed = |name: &[u8]| env.dismissed_pointers.iter().any(|p| p == name);
    let title = html(ctx, b"Title:");
    let content = html(ctx, b"Content:");
    let mut out = Vec::new();
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    put(b"\t\t<script type=\"text/html\" id=\"tmpl-widget-text-control-fields\">\n\t\t\t<# var elementIdPrefix = 'el' + String( Math.random() ).replace( /\\D/g, '' ) + '_' #>\n\t\t\t<p>\n\t\t\t\t<label for=\"{{ elementIdPrefix }}title\">");
    put(&title);
    put(b"</label>\n\t\t\t\t<input id=\"{{ elementIdPrefix }}title\" type=\"text\" class=\"widefat title\">\n\t\t\t</p>\n\n\t\t\t");
    if !dismissed(b"text_widget_custom_html") {
        put(b"\t\t\t\t<div hidden class=\"wp-pointer custom-html-widget-pointer wp-pointer-top\">\n\t\t\t\t\t<div class=\"wp-pointer-content\">\n\t\t\t\t\t\t<h3>New Custom HTML Widget</h3>\n\t\t\t\t\t\t");
        if env.is_customize_preview {
            put(b"\t\t\t\t\t\t\t<p>Did you know there is a &#8220;Custom HTML&#8221; widget now? You can find it by pressing the &#8220;<a class=\"add-widget\" href=\"#\">Add a Widget</a>&#8221; button and searching for &#8220;HTML&#8221;. Check it out to add some custom code to your site!</p>\n\t\t\t\t\t\t");
        } else {
            put(b"\t\t\t\t\t\t\t<p>Did you know there is a &#8220;Custom HTML&#8221; widget now? You can find it by scanning the list of available widgets on this screen. Check it out to add some custom code to your site!</p>\n\t\t\t\t\t\t");
        }
        put(b"\t\t\t\t\t\t<div class=\"wp-pointer-buttons\">\n\t\t\t\t\t\t\t<a class=\"close\" href=\"#\">Dismiss</a>\n\t\t\t\t\t\t</div>\n\t\t\t\t\t</div>\n\t\t\t\t\t<div class=\"wp-pointer-arrow\">\n\t\t\t\t\t\t<div class=\"wp-pointer-arrow-inner\"></div>\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t");
    }
    put(b"\n\t\t\t");
    if !dismissed(b"text_widget_paste_html") {
        put(b"\t\t\t\t<div hidden class=\"wp-pointer paste-html-pointer wp-pointer-top\">\n\t\t\t\t\t<div class=\"wp-pointer-content\">\n\t\t\t\t\t\t<h3>Did you just paste HTML?</h3>\n\t\t\t\t\t\t<p>Hey there, looks like you just pasted HTML into the &#8220;Visual&#8221; tab of the Text widget. You may want to paste your code into the &#8220;Code&#8221; tab instead. Alternately, try out the new &#8220;Custom HTML&#8221; widget!</p>\n\t\t\t\t\t\t<div class=\"wp-pointer-buttons\">\n\t\t\t\t\t\t\t<a class=\"close\" href=\"#\">Dismiss</a>\n\t\t\t\t\t\t</div>\n\t\t\t\t\t</div>\n\t\t\t\t\t<div class=\"wp-pointer-arrow\">\n\t\t\t\t\t\t<div class=\"wp-pointer-arrow-inner\"></div>\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t");
    }
    put(b"\n\t\t\t<p>\n\t\t\t\t<label for=\"{{ elementIdPrefix }}text\" class=\"screen-reader-text\">");
    put(&content);
    put(b"</label>\n\t\t\t\t<textarea id=\"{{ elementIdPrefix }}text\" class=\"widefat text wp-editor-area\" style=\"height: 200px\" rows=\"16\" cols=\"20\"></textarea>\n\t\t\t</p>\n\t\t</script>\n\t\t");
    out
}

/// `WP_Widget_Custom_HTML::render_control_template_scripts()`.
pub fn custom_html_control_template<C: EscapeContext>(
    ctx: &mut C,
    env: &TextTemplateEnv,
) -> Vec<u8> {
    let title = html(ctx, b"Title:");
    let content = html(ctx, b"Content:");
    let mut out = Vec::new();
    let mut put = |bytes: &[u8]| out.extend_from_slice(bytes);
    put(b"\t\t<script type=\"text/html\" id=\"tmpl-widget-custom-html-control-fields\">\n\t\t\t<# var elementIdPrefix = 'el' + String( Math.random() ).replace( /\\D/g, '' ) + '_' #>\n\t\t\t<p>\n\t\t\t\t<label for=\"{{ elementIdPrefix }}title\">");
    put(&title);
    put(b"</label>\n\t\t\t\t<input id=\"{{ elementIdPrefix }}title\" type=\"text\" class=\"widefat title\">\n\t\t\t</p>\n\n\t\t\t<p>\n\t\t\t\t<label for=\"{{ elementIdPrefix }}content\" id=\"{{ elementIdPrefix }}content-label\">");
    put(&content);
    put(b"</label>\n\t\t\t\t<textarea id=\"{{ elementIdPrefix }}content\" class=\"widefat code content\" rows=\"16\" cols=\"20\"></textarea>\n\t\t\t</p>\n\n\t\t\t");
    if !env.can_unfiltered_html {
        put(b"\t\t\t\t");
        let disallowed: Vec<&[u8]> = [b"script".as_slice(), b"iframe", b"form", b"input", b"style"]
            .into_iter()
            .filter(|tag| !env.allowed_html_keys.iter().any(|k| k == tag))
            .collect();
        put(b"\t\t\t\t");
        if !disallowed.is_empty() {
            put(b"\t\t\t\t\t<# if ( data.codeEditorDisabled ) { #>\n\t\t\t\t\t\t<p>\n\t\t\t\t\t\t\tSome HTML tags are not permitted, including:\t\t\t\t\t\t\t<code>");
            put(&disallowed.join(&b"</code>, <code>"[..]));
            put(b"</code>\n\t\t\t\t\t\t</p>\n\t\t\t\t\t<# } #>\n\t\t\t\t");
        }
        put(b"\t\t\t");
    }
    put(b"\n\t\t\t<div class=\"code-editor-error-container\"></div>\n\t\t</script>\n\t\t");
    out
}
