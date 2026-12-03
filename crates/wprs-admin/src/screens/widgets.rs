//! wp-admin/widgets.php with the block widgets editor
//! (widgets-form-blocks.php), for a classic theme that supports widgets.
use super::block_editor_settings::{EditorContext, get_block_editor_settings};
use super::edit_form_blocks::{
    block_categories, block_editor_rest_api_preload, enqueue_block_editor_assets_with, json,
};
use super::page::{self, Admin};
use super::{Result, menu, require_unhooked, text, unsupported};
use crate::Ctx;
use wprs_feeds::Response;
use wprs_php::{Key, PhpArray, Value};

/// get_legacy_widget_block_editor_settings().
fn legacy_widget_settings(ctx: &mut Ctx) -> Result<Vec<(String, Value)>> {
    require_unhooked(ctx, "widget_types_to_hide_from_legacy_widget_block")?;
    let hidden = [
        "pages",
        "calendar",
        "archives",
        "media_audio",
        "media_image",
        "media_gallery",
        "media_video",
        "search",
        "text",
        "categories",
        "recent-posts",
        "recent-comments",
        "rss",
        "tag_cloud",
        "custom_html",
        "block",
    ];
    let mut list = PhpArray::new();
    for (i, id) in hidden.iter().enumerate() {
        list.insert(Key::Int(i as i64), text(id.as_bytes()));
    }
    Ok(vec![(
        "widgetTypesToHideFromLegacyWidgetBlock".into(),
        Value::Array(list),
    )])
}

/// widgets-form-blocks.php up to admin-header.php; returns the page markup.
fn prepare(ctx: &mut Ctx, admin: &mut Admin) -> Result<String> {
    admin.screen.set_block_editor(true);
    let paths: Vec<(String, &str)> = vec![
        ("/wp/v2/media".into(), "OPTIONS"),
        ("/wp/v2/widget-types?context=edit&per_page=-1".into(), "GET"),
        ("/wp/v2/sidebars?context=edit&per_page=-1".into(), "GET"),
        (
            "/wp/v2/widgets?context=edit&per_page=-1&_embed=about".into(),
            "GET",
        ),
    ];
    block_editor_rest_api_preload(ctx, admin, &paths)?;
    let mut custom = legacy_widget_settings(ctx)?;
    let styles = super::block_editor_settings::theme_styles(ctx)?;
    let mut items = PhpArray::new();
    for (i, style) in styles.into_iter().enumerate() {
        items.insert(Key::Int(i as i64), style);
    }
    custom.push(("styles".into(), Value::Array(items)));
    let context = EditorContext {
        name: "core/edit-widgets",
        post: None,
        post_id: None,
    };
    let settings = get_block_editor_settings(ctx, admin, &context, custom)?;
    admin.scripts.add_inline_script(
        "wp-edit-widgets",
        &format!(
            "wp.domReady( function() {{\n\t\t\twp.editWidgets.initialize( \"widgets-editor\", {} );\n\t\t}} );",
            json(&settings)?
        ),
        true,
    );
    // Preload server-registered block schemas; the classic themes register
    // no block types of their own.
    let data = wprs_blocks::editor_data::get();
    for hook in [
        "block_categories_all",
        "register_block_type_args",
        "block_type_metadata",
        "block_type_metadata_settings",
        "get_block_type_variations",
        "block_bindings_supported_attributes",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut definitions = data["definitions"].clone();
    definitions["core/template-part"]["variations"] =
        wprs_theme::block_templates::build_template_part_block_variations(ctx)
            .map_err(|e| e.to_string())?;
    let definitions = Value::from_json(definitions);
    admin.scripts.add_inline_script(
        "wp-blocks",
        &format!(
            "wp.blocks.unstable__bootstrapServerSideBlockDefinitions({});",
            json(&definitions)?
        ),
        true,
    );
    let sources = Value::from_json(data["bindings_sources"].clone());
    if !matches!(&sources, Value::Array(a) if a.is_empty()) {
        admin.scripts.add_inline_script(
            "wp-blocks",
            &format!(
                "for ( const source of {} ) {{ wp.blocks.registerBlockBindingsSource( source ); }}",
                json(&sources)?
            ),
            true,
        );
    }
    admin.scripts.add_inline_script(
        "wp-blocks",
        &format!("wp.blocks.setCategories( {} );", json(&block_categories())?),
        true,
    );
    admin.enqueue_script("wp-edit-widgets")?;
    admin.enqueue_script("admin-widgets")?;
    admin.enqueue_style("wp-edit-widgets")?;
    enqueue_block_editor_assets_with(ctx, admin, false)?;
    for hook in [
        "sidebar_admin_setup",
        "widgets_admin_page",
        "sidebar_admin_page",
        "block_widgets_no_javascript_message",
    ] {
        require_unhooked(ctx, hook)?;
    }
    // The Classic Widgets plugin is not installed: the install link.
    // esc_url( wp_nonce_url( self_admin_url( ... ), ... ) ).
    let url = crate::login::admin_url(
        ctx,
        "update.php?action=install-plugin&plugin=classic-widgets",
        "admin",
    )?;
    let nonce = super::page::nonce(ctx, "install-plugin_classic-widgets")?;
    let url = super::page::lossy(&url);
    let url = super::page::esc_url(ctx, format!("{url}&_wpnonce={nonce}").as_bytes())?;
    let message = format!(
        "The block widgets require JavaScript. Please enable JavaScript in your browser settings, or install the <a href=\"{url}\">Classic Widgets plugin</a>."
    );
    Ok(format!(
        "\n<div id=\"widgets-editor\" class=\"blocks-widgets-container\">\n\t\t<div class=\"wrap hide-if-js widgets-editor-no-js\">\n\t\t<h1 class=\"wp-heading-inline\">Widgets</h1>\n\t\t<div class=\"notice notice-error hide-if-js\"><p>{message}</p></div>\t</div>\n</div>\n\n"
    ))
}

/// The core widget classes' widgets.php data for en_US, taken from the
/// pinned reference: their admin_footer-widgets.php templates (as an
/// administrator) and the inline scripts their enqueue_admin_scripts()
/// callbacks add, with the image size enum of the theme that generated it.
fn data() -> &'static serde_json::Value {
    static DATA: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("templates/widget_admin.json"))
            .expect("pinned widget admin data")
    })
}

/// array_merge( get_intermediate_image_sizes(), array( 'full', 'custom' ) ).
fn image_size_enum(ctx: &mut Ctx) -> Result<Vec<String>> {
    require_unhooked(ctx, "intermediate_image_sizes")?;
    let mut sizes: Vec<String> = [
        "thumbnail",
        "medium",
        "medium_large",
        "large",
        "1536x1536",
        "2048x2048",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    for (name, ..) in wprs_theme::ThemeContext::theme_state(ctx)
        .classic
        .image_sizes
        .clone()
    {
        if !sizes.contains(&name) {
            sizes.push(name);
        }
    }
    sizes.push("full".into());
    sizes.push("custom".into());
    Ok(sizes)
}

/// The admin_print_scripts-widgets.php callbacks of the registered core
/// widgets, in wp_widgets_init() order (audio, image, gallery and video
/// media widgets, text, custom HTML), and the custom HTML widget's
/// admin_head-widgets.php help tab.
pub(crate) fn admin_print_scripts(ctx: &mut Ctx, admin: &mut Admin) -> Result<()> {
    let data = data();
    let after = |handle: &str| -> Result<String> {
        data["after"][handle]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("pinned inline script of {handle}"))
    };
    // WP_Widget_Custom_HTML: the code editor for users with syntax
    // highlighting, and the template for unfiltered_html users.
    if !admin.can(ctx, "unfiltered_html")? {
        return unsupported("the custom HTML widget template without unfiltered_html");
    }
    let highlighting = super::page::user_meta(ctx, admin.user_id, "syntax_highlighting")?;
    if matches!(&highlighting, Some(Value::String(v)) if v == b"false") {
        return unsupported("the custom HTML widget without syntax highlighting");
    }
    // The schemas' image size enum is the generating theme's.
    let pinned: Vec<String> = data["image_size_enum"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let sizes = image_size_enum(ctx)?;
    let pinned_json = serde_json::to_string(&pinned).map_err(|e| e.to_string())?;
    let sizes_json = serde_json::to_string(&sizes).map_err(|e| e.to_string())?;
    let with_sizes = |script: String| script.replace(&pinned_json, &sizes_json);
    // WP_Widget_Media_Audio.
    super::media_enqueue::wp_enqueue_media(ctx, admin, None)?;
    admin.enqueue_script("media-widgets")?;
    admin.enqueue_style("wp-mediaelement")?;
    admin.enqueue_script("wp-mediaelement")?;
    for handle in [
        "media-audio-widget",
        "media-image-widget",
        "media-gallery-widget",
        "media-video-widget",
    ] {
        if handle == "media-video-widget" {
            admin.enqueue_style("wp-mediaelement")?;
            admin.enqueue_script("wp-mediaelement")?;
        }
        admin.enqueue_script(handle)?;
        let script = with_sizes(after(handle)?);
        admin.scripts.add_inline_script(handle, &script, true);
    }
    admin
        .scripts
        .add_inline_script("media-widgets", &after("media-widgets")?, true);
    // WP_Widget_Text.
    super::edit_form_blocks::wp_enqueue_editor(ctx, admin)?;
    admin.enqueue_script("text-widgets")?;
    admin
        .scripts
        .add_inline_script("text-widgets", &after("text-widgets")?, true);
    // WP_Widget_Custom_HTML: wp_enqueue_code_editor( text/html ).
    require_unhooked(ctx, "wp_code_editor_settings")?;
    require_unhooked(ctx, "wp_enqueue_code_editor")?;
    admin.enqueue_script("code-editor")?;
    admin.enqueue_style("code-editor")?;
    admin.enqueue_script("htmlhint")?;
    admin.enqueue_script("csslint")?;
    admin
        .scripts
        .add_inline_script("code-editor", &after("code-editor")?, true);
    admin.enqueue_script("custom-html-widgets")?;
    admin
        .scripts
        .add_inline_script("custom-html-widgets", &after("custom-html-widgets")?, true);
    // admin_head-widgets.php: WP_Widget_Custom_HTML::add_help_text().
    let profile = crate::login::admin_url(ctx, "profile.php", "admin")?;
    let profile = super::page::esc_url(ctx, &profile)?;
    let content = format!(
        "<p>Use the Custom HTML widget to add arbitrary HTML code to your widget areas.</p><p>The edit field automatically highlights code syntax. You can disable this in your <a href=\"{profile}\" class=\"external-link\" target=\"_blank\">user profile<span class=\"screen-reader-text\"> (opens in a new tab)</span></a> to work in plain text mode.</p><p id=\"editor-keyboard-trap-help-1\">When using a keyboard to navigate:</p><ul><li id=\"editor-keyboard-trap-help-2\">In the editing area, the Tab key enters a tab character.</li><li id=\"editor-keyboard-trap-help-3\">To move away from this area, press the Esc key followed by the Tab key.</li><li id=\"editor-keyboard-trap-help-4\">Screen reader users: when in forms mode, you may need to press the Esc key twice.</li></ul>"
    );
    admin.screen.add_help((
        "custom_html_widget".into(),
        "Custom HTML Widget".into(),
        content,
    ));
    // admin_footer-widgets.php: the templates, in registration order.
    let mut footer = String::new();
    for class in [
        "WP_Widget_Media_Audio",
        "WP_Widget_Media_Image",
        "WP_Widget_Media_Gallery",
        "WP_Widget_Media_Video",
        "WP_Widget_Text",
        "WP_Widget_Custom_HTML",
    ] {
        footer.push_str(
            data["templates"][class]
                .as_str()
                .ok_or_else(|| format!("pinned template of {class}"))?,
        );
    }
    admin.screen_footer.push_str(&footer);
    Ok(())
}

/// widgets.php after its permission and theme-support checks.
pub(crate) fn serve(ctx: &mut Ctx, mut admin: Admin) -> Result<Response> {
    if super::page::option(ctx, "link_manager_enabled")?.to_bool() {
        return unsupported("the Links widget");
    }
    admin.title = "Widgets".into();
    admin.parent_file = "themes.php".into();
    if !wprs_theme::classic::widgets::wp_use_widgets_block_editor(ctx).map_err(|e| e.to_string())? {
        return unsupported("the classic Widgets screen");
    }
    let content = prepare(ctx, &mut admin)?;
    // The core widgets' admin_print_scripts-widgets.php callbacks run in
    // admin-header.php.
    admin.widgets_screen = true;
    let menu_html = menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    body.extend(content.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}
