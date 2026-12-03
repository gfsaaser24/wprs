//! functions.php and the files it requires: inc/template-functions.php,
//! inc/menu-functions.php, inc/block-patterns.php, inc/block-styles.php and
//! the Custom_Colors, Customize and Dark_Mode classes.
use crate::VERSION;
use serde_json::json;
use wprs_php::{Key, PhpArray, Value};
use wprs_theme::classic::{
    self, add_action, add_filter, conditional, echo,
    head::{self, Script},
    menus, mods, supports, widgets,
};
use wprs_theme::{ThemeContext, ThemeError};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn json(value: serde_json::Value) -> Value {
    Value::from_json(value)
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

/// functions.php, run before `after_setup_theme`.
pub fn functions_php<C: ThemeContext + 'static>(ctx: &mut C) -> Result<(), ThemeError> {
    // WordPress 7.1 is newer than 5.3: inc/back-compat.php is not loaded.
    add_action(
        ctx,
        "after_setup_theme",
        "twenty_twenty_one_setup",
        10,
        setup,
    );
    add_action(
        ctx,
        "widgets_init",
        "twenty_twenty_one_widgets_init",
        10,
        widgets_init,
    );
    add_action(
        ctx,
        "after_setup_theme",
        "twenty_twenty_one_content_width",
        0,
        content_width,
    );
    add_action(
        ctx,
        "wp_enqueue_scripts",
        "twenty_twenty_one_scripts",
        10,
        scripts,
    );
    add_action(
        ctx,
        "enqueue_block_editor_assets",
        "twentytwentyone_block_editor_script",
        10,
        block_editor_script,
    );
    add_action(
        ctx,
        "wp_enqueue_scripts",
        "twenty_twenty_one_non_latin_languages",
        10,
        non_latin_languages,
    );
    // classes/class-twenty-twenty-one-custom-colors.php: new Twenty_Twenty_One_Custom_Colors().
    add_action(
        ctx,
        "wp_enqueue_scripts",
        "Twenty_Twenty_One_Custom_Colors::custom_color_variables",
        10,
        custom_color_variables,
    );
    add_filter(
        ctx,
        "body_class",
        "Twenty_Twenty_One_Custom_Colors::body_class",
        10,
        1,
        custom_colors_body_class,
    );
    if ctx.is_admin() {
        add_action(
            ctx,
            "enqueue_block_assets",
            "Twenty_Twenty_One_Custom_Colors::editor_custom_color_variables",
            10,
            editor_custom_color_variables,
        );
    }
    template_functions(ctx);
    menu_functions(ctx);
    // classes/class-twenty-twenty-one-customize.php: new Twenty_Twenty_One_Customize().
    add_action(
        ctx,
        "customize_register",
        "Twenty_Twenty_One_Customize::register",
        10,
        editor_only,
    );
    // inc/block-patterns.php registers categories and patterns on `init`.
    add_action(
        ctx,
        "init",
        "twenty_twenty_one_register_block_pattern_category",
        10,
        register_block_pattern_category,
    );
    add_action(
        ctx,
        "init",
        "twenty_twenty_one_register_block_pattern",
        10,
        register_block_patterns,
    );
    add_action(
        ctx,
        "init",
        "twenty_twenty_one_register_block_styles",
        10,
        register_block_styles,
    );
    dark_mode(ctx);
    add_action(
        ctx,
        "customize_preview_init",
        "twentytwentyone_customize_preview_init",
        10,
        editor_only,
    );
    add_action(
        ctx,
        "customize_controls_enqueue_scripts",
        "twentytwentyone_customize_controls_enqueue_scripts",
        10,
        editor_only,
    );
    Ok(())
}

/// Callbacks for the editor, Customizer and dashboard, which are not part
/// of the front end.
fn editor_only<C: ThemeContext>(_: &mut C) -> Result<(), ThemeError> {
    unsupported("Twenty Twenty-One editor, Customizer and dashboard callbacks")
}

/// twenty_twenty_one_setup().
fn setup<C: ThemeContext + 'static>(ctx: &mut C) -> Result<(), ThemeError> {
    supports::add_theme_support(ctx, "automatic-feed-links", Vec::new())?;
    supports::add_theme_support(ctx, "title-tag", Vec::new())?;
    supports::add_theme_support(
        ctx,
        "post-formats",
        vec![json(json!([
            "link", "aside", "gallery", "image", "quote", "status", "video", "audio", "chat"
        ]))],
    )?;
    supports::add_theme_support(ctx, "post-thumbnails", Vec::new())?;
    classic::set_post_thumbnail_size(ctx, 1568, 9999, false);
    menus::register_nav_menus(
        ctx,
        &[("primary", "Primary menu"), ("footer", "Secondary menu")],
    )?;
    supports::add_theme_support(
        ctx,
        "html5",
        vec![json(json!([
            "comment-form",
            "comment-list",
            "gallery",
            "caption",
            "style",
            "script",
            "navigation-widgets"
        ]))],
    )?;
    supports::add_theme_support(
        ctx,
        "custom-logo",
        vec![json(json!({
            "height": 100,
            "width": 300,
            "flex-width": true,
            "flex-height": true,
            "unlink-homepage-logo": true
        }))],
    )?;
    supports::add_theme_support(ctx, "customize-selective-refresh-widgets", Vec::new())?;
    supports::add_theme_support(ctx, "wp-block-styles", Vec::new())?;
    supports::add_theme_support(ctx, "align-wide", Vec::new())?;
    supports::add_theme_support(ctx, "editor-styles", Vec::new())?;
    let background = mods::get_theme_mod(ctx, "background_color", text("D1E4DD"))?;
    if 127 > relative_luminance_from_hex(&background)? {
        supports::add_theme_support(ctx, "dark-editor-style", Vec::new())?;
    }
    classic::add_editor_style(ctx, &["./assets/css/style-editor.css".to_owned()])?;
    supports::add_theme_support(
        ctx,
        "editor-font-sizes",
        vec![json(json!([
            {"name": "Extra small", "shortName": "XS", "size": 16, "slug": "extra-small"},
            {"name": "Small", "shortName": "S", "size": 18, "slug": "small"},
            {"name": "Normal", "shortName": "M", "size": 20, "slug": "normal"},
            {"name": "Large", "shortName": "L", "size": 24, "slug": "large"},
            {"name": "Extra large", "shortName": "XL", "size": 40, "slug": "extra-large"},
            {"name": "Huge", "shortName": "XXL", "size": 96, "slug": "huge"},
            {"name": "Gigantic", "shortName": "XXXL", "size": 144, "slug": "gigantic"}
        ]))],
    )?;
    supports::add_theme_support(
        ctx,
        "custom-background",
        vec![json(json!({"default-color": "d1e4dd"}))],
    )?;
    let (black, dark_gray, gray, green, blue, purple, red, orange, yellow, white) = (
        "#000000", "#28303D", "#39414D", "#D1E4DD", "#D1DFE4", "#D1D1E4", "#E4D1D1", "#E4DAD1",
        "#EEEADD", "#FFFFFF",
    );
    supports::add_theme_support(
        ctx,
        "editor-color-palette",
        vec![json(json!([
            {"name": "Black", "slug": "black", "color": black},
            {"name": "Dark gray", "slug": "dark-gray", "color": dark_gray},
            {"name": "Gray", "slug": "gray", "color": gray},
            {"name": "Green", "slug": "green", "color": green},
            {"name": "Blue", "slug": "blue", "color": blue},
            {"name": "Purple", "slug": "purple", "color": purple},
            {"name": "Red", "slug": "red", "color": red},
            {"name": "Orange", "slug": "orange", "color": orange},
            {"name": "Yellow", "slug": "yellow", "color": yellow},
            {"name": "White", "slug": "white", "color": white}
        ]))],
    )?;
    let gradient = |from: &str, to: &str| format!("linear-gradient(160deg, {from} 0%, {to} 100%)");
    supports::add_theme_support(
        ctx,
        "editor-gradient-presets",
        vec![json(json!([
            {"name": "Purple to yellow", "gradient": gradient(purple, yellow), "slug": "purple-to-yellow"},
            {"name": "Yellow to purple", "gradient": gradient(yellow, purple), "slug": "yellow-to-purple"},
            {"name": "Green to yellow", "gradient": gradient(green, yellow), "slug": "green-to-yellow"},
            {"name": "Yellow to green", "gradient": gradient(yellow, green), "slug": "yellow-to-green"},
            {"name": "Red to yellow", "gradient": gradient(red, yellow), "slug": "red-to-yellow"},
            {"name": "Yellow to red", "gradient": gradient(yellow, red), "slug": "yellow-to-red"},
            {"name": "Purple to red", "gradient": gradient(purple, red), "slug": "purple-to-red"},
            {"name": "Red to purple", "gradient": gradient(red, purple), "slug": "red-to-purple"}
        ]))],
    )?;
    // is_customize_preview() is false on the front end: no starter content.
    supports::add_theme_support(ctx, "responsive-embeds", Vec::new())?;
    supports::add_theme_support(ctx, "custom-line-height", Vec::new())?;
    supports::add_theme_support(ctx, "link-color", Vec::new())?;
    supports::add_theme_support(ctx, "custom-spacing", Vec::new())?;
    supports::add_theme_support(ctx, "custom-units", Vec::new())?;
    add_filter(
        ctx,
        "rss_widget_feed_link",
        "__return_empty_string",
        10,
        1,
        |_: &mut C, _: &[Value]| Ok(text("")),
    );
    Ok(())
}

/// twenty_twenty_one_widgets_init().
fn widgets_init<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let mut args = PhpArray::new();
    for (name, value) in [
        ("name", "Footer"),
        ("id", "sidebar-1"),
        ("description", "Add widgets here to appear in your footer."),
        (
            "before_widget",
            "<section id=\"%1$s\" class=\"widget %2$s\">",
        ),
        ("after_widget", "</section>"),
        ("before_title", "<h2 class=\"widget-title\">"),
        ("after_title", "</h2>"),
    ] {
        args.insert(Key::from_bytes(name.as_bytes().to_vec()), text(value));
    }
    widgets::register_sidebar(ctx, args)?;
    Ok(())
}

/// twenty_twenty_one_content_width().
fn content_width<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let width =
        wprs_hooks::apply_filters(ctx, "twenty_twenty_one_content_width", Value::Int(750), &[]);
    classic::take_hook_error(ctx)?;
    let Value::Int(width) = width else {
        return unsupported("non-integer twenty_twenty_one_content_width results");
    };
    ctx.feed_state().content_width = Some(width);
    Ok(())
}

fn template_uri<C: ThemeContext>(ctx: &mut C, path: &str) -> Result<Vec<u8>, ThemeError> {
    let uri = wprs_theme::patterns::template_directory_uri(ctx)?;
    Ok(format!("{uri}{path}").into_bytes())
}

/// twentytwentyone_block_editor_script().
fn block_editor_script<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    // get_theme_file_uri( '/assets/js/editor.js' ).
    let src = template_uri(ctx, "/assets/js/editor.js")?;
    head::wp_enqueue_script(
        ctx,
        Some(Script {
            handle: "twentytwentyone-editor".into(),
            src: Some(src),
            deps: vec!["wp-blocks".into(), "wp-dom".into()],
            ver: Some(VERSION.into()),
            in_footer: true,
            strategy: None,
        }),
        "twentytwentyone-editor",
    )
}

/// inc/block-patterns.php: twenty_twenty_one_register_block_pattern_category().
fn register_block_pattern_category<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    classic::register_block_pattern_category(ctx, "twentytwentyone", "Twenty Twenty-One");
    Ok(())
}

/// inc/block-patterns.php: twenty_twenty_one_register_block_pattern().
fn register_block_patterns<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let uri = wprs_theme::patterns::template_directory_uri(ctx)?;
    let patterns = [
        serde_json::json!({
            "name": "twentytwentyone/large-text",
            "title": "Large text",
            "categories": ["twentytwentyone"],
            "viewportWidth": 1440,
            "blockTypes": ["core/heading"],
            "content": r#"<!-- wp:heading {"align":"wide","fontSize":"gigantic","style":{"typography":{"lineHeight":"1.1"}}} --><h2 class="alignwide has-text-align-wide has-gigantic-font-size" style="line-height:1.1">A new portfolio default theme for WordPress</h2><!-- /wp:heading -->"#,
        }),
        serde_json::json!({
            "name": "twentytwentyone/links-area",
            "title": "Links area",
            "categories": ["twentytwentyone"],
            "viewportWidth": 1440,
            "blockTypes": ["core/cover"],
            "description": "A huge text followed by social networks and email address links.",
            "content": r##"<!-- wp:cover {"overlayColor":"green","contentPosition":"center center","align":"wide","className":"is-style-twentytwentyone-border"} --><div class="wp-block-cover alignwide has-green-background-color has-background-dim is-style-twentytwentyone-border"><div class="wp-block-cover__inner-container"><!-- wp:spacer {"height":20} --><div style="height:20px" aria-hidden="true" class="wp-block-spacer"></div><!-- /wp:spacer --><!-- wp:paragraph {"fontSize":"huge"} --><p class="has-huge-font-size">Let&#8217;s Connect.</p><!-- /wp:paragraph --><!-- wp:spacer {"height":75} --><div style="height:75px" aria-hidden="true" class="wp-block-spacer"></div><!-- /wp:spacer --><!-- wp:columns --><div class="wp-block-columns"><!-- wp:column --><div class="wp-block-column"><!-- wp:paragraph --><p><a href="#" data-type="URL">Twitter</a> / <a href="#" data-type="URL">Instagram</a> / <a href="#" data-type="URL">Dribbble</a></p><!-- /wp:paragraph --></div><!-- /wp:column --><!-- wp:column --><div class="wp-block-column"><!-- wp:paragraph --><p><a href="#">example@example.com</a></p><!-- /wp:paragraph --></div><!-- /wp:column --></div><!-- /wp:columns --><!-- wp:spacer {"height":20} --><div style="height:20px" aria-hidden="true" class="wp-block-spacer"></div><!-- /wp:spacer --></div></div><!-- /wp:cover --><!-- wp:paragraph --><p></p><!-- /wp:paragraph -->"##,
        }),
        serde_json::json!({
            "name": "twentytwentyone/media-text-article-title",
            "title": "Media and text article title",
            "categories": ["twentytwentyone"],
            "viewportWidth": 1440,
            "description": "A Media &amp; Text block with a big image on the left and a heading on the right. The heading is followed by a separator and a description paragraph.",
            "content": format!(
                r#"<!-- wp:media-text {{"mediaId":1752,"mediaLink":"{uri}/assets/images/playing-in-the-sand.jpg","mediaType":"image","className":"is-style-twentytwentyone-border"}} --><div class="wp-block-media-text alignwide is-stacked-on-mobile is-style-twentytwentyone-border"><figure class="wp-block-media-text__media"><img src="{uri}/assets/images/playing-in-the-sand.jpg" alt="&#8220;Playing in the Sand&#8221; by Berthe Morisot" class="wp-image-1752"/></figure><div class="wp-block-media-text__content"><!-- wp:heading {{"align":"center"}} --><h2 class="has-text-align-center">Playing in the Sand</h2><!-- /wp:heading --><!-- wp:separator {{"className":"is-style-dots"}} --><hr class="wp-block-separator is-style-dots"/><!-- /wp:separator --><!-- wp:paragraph {{"align":"center","fontSize":"small"}} --><p class="has-text-align-center has-small-font-size">Berthe Morisot<br>(French, 1841-1895)</p><!-- /wp:paragraph --></div></div><!-- /wp:media-text -->"#
            ),
        }),
        serde_json::json!({
            "name": "twentytwentyone/overlapping-images",
            "title": "Overlapping images",
            "categories": ["twentytwentyone"],
            "viewportWidth": 1024,
            "blockTypes": ["core/columns"],
            "description": "Three images inside an overlapping columns block.",
            "content": format!(
                r#"<!-- wp:columns {{"verticalAlignment":"center","align":"wide","className":"is-style-twentytwentyone-columns-overlap"}} --><div class="wp-block-columns alignwide are-vertically-aligned-center is-style-twentytwentyone-columns-overlap"><!-- wp:column {{"verticalAlignment":"center"}} --><div class="wp-block-column is-vertically-aligned-center"><!-- wp:image {{"align":"full","sizeSlug":"full"}} --><figure class="wp-block-image alignfull size-full"><img src="{uri}/assets/images/roses-tremieres-hollyhocks-1884.jpg" alt="&#8220;Roses Trémières&#8221; by Berthe Morisot"/></figure><!-- /wp:image --><!-- wp:spacer --><div style="height:100px" aria-hidden="true" class="wp-block-spacer"></div><!-- /wp:spacer --><!-- wp:image {{"align":"full","sizeSlug":"full"}} --><figure class="wp-block-image alignfull size-full"><img src="{uri}/assets/images/in-the-bois-de-boulogne.jpg" alt="&#8220;In the Bois de Boulogne&#8221; by Berthe Morisot"/></figure><!-- /wp:image --></div><!-- /wp:column --><!-- wp:column {{"verticalAlignment":"center"}} --><div class="wp-block-column is-vertically-aligned-center"><!-- wp:spacer --><div style="height:100px" aria-hidden="true" class="wp-block-spacer"></div><!-- /wp:spacer --><!-- wp:image {{"align":"full",sizeSlug":"full"}} --><figure class="wp-block-image alignfull size-full"><img src="{uri}/assets/images/young-woman-in-mauve.jpg" alt="&#8220;Young Woman in Mauve&#8221; by Berthe Morisot"/></figure><!-- /wp:image --></div><!-- /wp:column --></div><!-- /wp:columns -->"#
            ),
        }),
        serde_json::json!({
            "name": "twentytwentyone/two-images-showcase",
            "title": "Two images showcase",
            "categories": ["twentytwentyone"],
            "viewportWidth": 1440,
            "description": "A media &amp; text block with a big image on the left and a smaller one with bordered frame on the right.",
            "content": format!(
                r#"<!-- wp:media-text {{"mediaId":1747,"mediaLink":"{uri}/assets/images/Daffodils.jpg","mediaType":"image"}} --><div class="wp-block-media-text alignwide is-stacked-on-mobile"><figure class="wp-block-media-text__media"><img src="{uri}/assets/images/Daffodils.jpg" alt="&#8220;Daffodils&#8221; by Berthe Morisot" size-full"/></figure><div class="wp-block-media-text__content"><!-- wp:image {{"align":"center","width":400,"height":512,"sizeSlug":"large","className":"is-style-twentytwentyone-image-frame"}} --><figure class="wp-block-image aligncenter size-large is-resized is-style-twentytwentyone-image-frame"><img src="{uri}/assets/images/self-portrait-1885.jpg" alt="&#8220;Self portrait&#8221; by Berthe Morisot" width="400" height="512"/></figure><!-- /wp:image --></div></div><!-- /wp:media-text -->"#
            ),
        }),
        serde_json::json!({
            "name": "twentytwentyone/overlapping-images-and-text",
            "title": "Overlapping images and text",
            "categories": ["twentytwentyone"],
            "viewportWidth": 1440,
            "blockTypes": ["core/columns"],
            "description": "An overlapping columns block with two images and a text description.",
            "content": format!(
                r#"<!-- wp:columns {{"verticalAlignment":null,"align":"wide","className":"is-style-twentytwentyone-columns-overlap"}} --> <div class="wp-block-columns alignwide is-style-twentytwentyone-columns-overlap"><!-- wp:column --> <div class="wp-block-column"><!-- wp:image {{sizeSlug":"full"}} --> <figure class="wp-block-image size-full"><img src="{uri}/assets/images/the-garden-at-bougival-1884.jpg" alt="&#8220;The Garden at Bougival&#8221; by Berthe Morisot"/></figure> <!-- /wp:image --></div> <!-- /wp:column --> <!-- wp:column {{"verticalAlignment":"bottom"}} --> <div class="wp-block-column is-vertically-aligned-bottom"><!-- wp:group {{"className":"is-style-twentytwentyone-border","backgroundColor":"green"}} --> <div class="wp-block-group is-style-twentytwentyone-border has-green-background-color has-background"><div class="wp-block-group__inner-container"><!-- wp:paragraph {{"fontSize":"extra-large","style":{{"typography":{{"lineHeight":"1.4"}}}}}} --> <p class="has-extra-large-font-size" style="line-height:1.4">Beautiful gardens painted by Berthe Morisot in the late 1800s</p> <!-- /wp:paragraph --></div></div> <!-- /wp:group --></div> <!-- /wp:column --> <!-- wp:column --> <div class="wp-block-column"><!-- wp:image {{sizeSlug":"full"}} --> <figure class="wp-block-image size-full"><img src="{uri}/assets/images/villa-with-orange-trees-nice.jpg" alt="&#8220;Villa with Orange Trees, Nice&#8221; by Berthe Morisot"/></figure> <!-- /wp:image --></div> <!-- /wp:column --></div> <!-- /wp:columns -->"#
            ),
        }),
        serde_json::json!({
            "name": "twentytwentyone/portfolio-list",
            "title": "Portfolio list",
            "categories": ["twentytwentyone"],
            "description": "A list of projects with thumbnail images.",
            "content": format!(
                r##"<!-- wp:separator {{"className":"is-style-twentytwentyone-separator-thick"}} --> <hr class="wp-block-separator is-style-twentytwentyone-separator-thick"/> <!-- /wp:separator --> <!-- wp:columns --> <div class="wp-block-columns"><!-- wp:column {{"verticalAlignment":"center","width":80}} --> <div class="wp-block-column is-vertically-aligned-center" style="flex-basis:80%"><!-- wp:paragraph {{"fontSize":"extra-large"}} --> <p class="has-extra-large-font-size"><a href="#">Roses Trémières</a></p> <!-- /wp:paragraph --></div> <!-- /wp:column --> <!-- wp:column {{"verticalAlignment":"center"}} --> <div class="wp-block-column is-vertically-aligned-center"><!-- wp:image {{"align":"right","width":85,"height":67,"sizeSlug":"large"}} --> <figure class="wp-block-image alignright size-large is-resized"><img src="{uri}/assets/images/roses-tremieres-hollyhocks-1884.jpg" alt="&#8220;Roses Trémières&#8221; by Berthe Morisot" width="85" height="67"/></figure> <!-- /wp:image --></div> <!-- /wp:column --></div> <!-- /wp:columns --> <!-- wp:separator {{"className":"is-style-default"}} --> <hr class="wp-block-separator is-style-default"/> <!-- /wp:separator --> <!-- wp:columns --> <div class="wp-block-columns"><!-- wp:column {{"verticalAlignment":"center","width":80}} --> <div class="wp-block-column is-vertically-aligned-center" style="flex-basis:80%"><!-- wp:paragraph {{"fontSize":"extra-large"}} --> <p class="has-extra-large-font-size"><a href="#">Villa with Orange Trees, Nice</a></p> <!-- /wp:paragraph --></div> <!-- /wp:column --> <!-- wp:column {{"verticalAlignment":"center"}} --> <div class="wp-block-column is-vertically-aligned-center"><!-- wp:image {{"align":"right","width":53,"height":67,"className":"alignright size-large is-resized"}} --><figure class="wp-block-image is-resized alignright size-large"><img src="{uri}/assets/images/villa-with-orange-trees-nice.jpg" alt="&#8220;Villa with Orange Trees, Nice&#8221; by Berthe Morisot" width="53" height="67"/></figure><!-- /wp:image --></div> <!-- /wp:column --></div> <!-- /wp:columns --> <!-- wp:separator {{"className":"is-style-default"}} --> <hr class="wp-block-separator is-style-default"/> <!-- /wp:separator --> <!-- wp:columns --> <div class="wp-block-columns"><!-- wp:column {{"verticalAlignment":"center","width":80}} --> <div class="wp-block-column is-vertically-aligned-center" style="flex-basis:80%"><!-- wp:paragraph {{"fontSize":"extra-large"}} --> <p class="has-extra-large-font-size"><a href="#">In the Bois de Boulogne</a></p> <!-- /wp:paragraph --></div> <!-- /wp:column --> <!-- wp:column {{"verticalAlignment":"center"}} --> <div class="wp-block-column is-vertically-aligned-center"><!-- wp:image {{"align":"right","width":81,"height":67,"sizeSlug":"large"}} --> <figure class="wp-block-image alignright size-large is-resized"><img src="{uri}/assets/images/in-the-bois-de-boulogne.jpg" alt="&#8220;In the Bois de Boulogne&#8221; by Berthe Morisot" width="81" height="67"/></figure> <!-- /wp:image --></div> <!-- /wp:column --></div> <!-- /wp:columns --> <!-- wp:separator {{"className":"is-style-default"}} --> <hr class="wp-block-separator is-style-default"/> <!-- /wp:separator --> <!-- wp:columns --> <div class="wp-block-columns"><!-- wp:column {{"verticalAlignment":"center","width":80}} --> <div class="wp-block-column is-vertically-aligned-center" style="flex-basis:80%"><!-- wp:paragraph {{"fontSize":"extra-large"}} --> <p class="has-extra-large-font-size"><a href="#">The Garden at Bougival</a></p> <!-- /wp:paragraph --></div> <!-- /wp:column --> <!-- wp:column {{"verticalAlignment":"center"}} --> <div class="wp-block-column is-vertically-aligned-center"><!-- wp:image {{"align":"right","width":85,"height":67,"sizeSlug":"large"}} --> <figure class="wp-block-image alignright size-large is-resized"><img src="{uri}/assets/images/the-garden-at-bougival-1884.jpg" alt="&#8220;The Garden at Bougival&#8221; by Berthe Morisot" width="85" height="67"/></figure> <!-- /wp:image --></div> <!-- /wp:column --></div> <!-- /wp:columns --> <!-- wp:separator {{"className":"is-style-default"}} --> <hr class="wp-block-separator is-style-default"/> <!-- /wp:separator --> <!-- wp:columns --> <div class="wp-block-columns"><!-- wp:column {{"verticalAlignment":"center","width":80}} --> <div class="wp-block-column is-vertically-aligned-center" style="flex-basis:80%"><!-- wp:paragraph {{"fontSize":"extra-large"}} --> <p class="has-extra-large-font-size"><a href="#">Young Woman in Mauve</a></p> <!-- /wp:paragraph --></div> <!-- /wp:column --> <!-- wp:column {{"verticalAlignment":"center"}} --> <div class="wp-block-column is-vertically-aligned-center"><!-- wp:image {{"align":"right","width":54,"height":67,"sizeSlug":"large"}} --> <figure class="wp-block-image alignright size-large is-resized"><img src="{uri}/assets/images/young-woman-in-mauve.jpg" alt="&#8220;Young Woman in Mauve&#8221; by Berthe Morisot" width="54" height="67"/></figure> <!-- /wp:image --></div> <!-- /wp:column --></div> <!-- /wp:columns --> <!-- wp:separator {{"className":"is-style-default"}} --> <hr class="wp-block-separator is-style-default"/> <!-- /wp:separator --> <!-- wp:columns --> <div class="wp-block-columns"><!-- wp:column {{"verticalAlignment":"center","width":80}} --> <div class="wp-block-column is-vertically-aligned-center" style="flex-basis:80%"><!-- wp:paragraph {{"fontSize":"extra-large"}} --> <p class="has-extra-large-font-size"><a href="#">Reading</a></p> <!-- /wp:paragraph --></div> <!-- /wp:column --> <!-- wp:column {{"verticalAlignment":"center"}} --> <div class="wp-block-column is-vertically-aligned-center"><!-- wp:image {{"align":"right","width":84,"height":67,"sizeSlug":"large"}} --> <figure class="wp-block-image alignright size-large is-resized"><img src="{uri}/assets/images/Reading.jpg" alt="&#8220;Reading&#8221; by Berthe Morisot" width="84" height="67"/></figure> <!-- /wp:image --></div> <!-- /wp:column --></div> <!-- /wp:columns --> <!-- wp:separator {{"className":"is-style-twentytwentyone-separator-thick"}} --> <hr class="wp-block-separator is-style-twentytwentyone-separator-thick"/> <!-- /wp:separator -->"##
            ),
        }),
        serde_json::json!({
            "name": "twentytwentyone/contact-information",
            "title": "Contact information",
            "categories": ["twentytwentyone"],
            "blockTypes": ["core/columns"],
            "description": "A block with 3 columns that display contact information and social media links.",
            "content": r##"<!-- wp:columns {"align":"wide"} --><div class="wp-block-columns alignwide"><!-- wp:column --><div class="wp-block-column"><!-- wp:paragraph --><p><a href="mailto:#">example@example.com<br></a>123-456-7890</p><!-- /wp:paragraph --></div><!-- /wp:column --><!-- wp:column --><div class="wp-block-column"><!-- wp:paragraph {"align":"center"} --><p class="has-text-align-center">123 Main Street<br>Cambridge, MA, 02139</p><!-- /wp:paragraph --></div><!-- /wp:column --><!-- wp:column {"verticalAlignment":"center"} --><div class="wp-block-column is-vertically-aligned-center"><!-- wp:social-links {"align":"right","className":"is-style-twentytwentyone-social-icons-color"} --><ul class="wp-block-social-links alignright is-style-twentytwentyone-social-icons-color"><!-- wp:social-link {"url":"https://wordpress.org","service":"wordpress"} /--><!-- wp:social-link {"url":"https://www.facebook.com/WordPress/","service":"facebook"} /--><!-- wp:social-link {"url":"https://twitter.com/WordPress","service":"twitter"} /--><!-- wp:social-link {"url":"https://www.youtube.com/wordpress","service":"youtube"} /--></ul><!-- /wp:social-links --></div><!-- /wp:column --></div><!-- /wp:columns -->"##,
        }),
    ];
    for pattern in patterns {
        classic::register_block_pattern(ctx, pattern);
    }
    Ok(())
}

/// inc/block-styles.php: twenty_twenty_one_register_block_styles().
fn register_block_styles<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    for (block, name, label) in [
        ("core/columns", "twentytwentyone-columns-overlap", "Overlap"),
        ("core/cover", "twentytwentyone-border", "Borders"),
        ("core/group", "twentytwentyone-border", "Borders"),
        ("core/image", "twentytwentyone-border", "Borders"),
        ("core/image", "twentytwentyone-image-frame", "Frame"),
        (
            "core/latest-posts",
            "twentytwentyone-latest-posts-dividers",
            "Dividers",
        ),
        (
            "core/latest-posts",
            "twentytwentyone-latest-posts-borders",
            "Borders",
        ),
        ("core/media-text", "twentytwentyone-border", "Borders"),
        ("core/separator", "twentytwentyone-separator-thick", "Thick"),
        (
            "core/social-links",
            "twentytwentyone-social-icons-color",
            "Dark gray",
        ),
    ] {
        classic::register_block_style(ctx, block, name, label);
    }
    Ok(())
}

/// twenty_twenty_one_scripts().
fn scripts<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let style = template_uri(ctx, "/style.css")?;
    head::wp_enqueue_style(
        ctx,
        "twenty-twenty-one-style",
        Some(&style),
        &[],
        Some(VERSION),
        "all",
    )?;
    head::wp_style_add_rtl(ctx, "twenty-twenty-one-style")?;
    let print = template_uri(ctx, "/assets/css/print.css")?;
    head::wp_enqueue_style(
        ctx,
        "twenty-twenty-one-print-style",
        Some(&print),
        &[],
        Some(VERSION),
        "print",
    )?;
    if conditional::is_singular(ctx)?
        && conditional::comments_open(ctx)?
        && wprs_options::get(ctx, "thread_comments", None)?.to_bool()
    {
        head::wp_enqueue_script(ctx, None, "comment-reply")?;
    }
    for handle in [
        "twenty-twenty-one-ie11-polyfills-asset",
        "twenty-twenty-one-ie11-polyfills",
    ] {
        head::wp_register_script(
            ctx,
            Script {
                handle: handle.into(),
                src: None,
                deps: Vec::new(),
                ver: Some(VERSION.into()),
                in_footer: true,
                strategy: None,
            },
        );
    }
    if menus::has_nav_menu(ctx, "primary")? {
        let src = template_uri(ctx, "/assets/js/primary-navigation.js")?;
        head::wp_enqueue_script(
            ctx,
            Some(Script {
                handle: "twenty-twenty-one-primary-navigation-script".into(),
                src: Some(src),
                deps: Vec::new(),
                ver: Some(VERSION.into()),
                in_footer: false,
                strategy: Some("defer"),
            }),
            "twenty-twenty-one-primary-navigation-script",
        )?;
    }
    let src = template_uri(ctx, "/assets/js/responsive-embeds.js")?;
    head::wp_enqueue_script(
        ctx,
        Some(Script {
            handle: "twenty-twenty-one-responsive-embeds-script".into(),
            src: Some(src),
            deps: Vec::new(),
            ver: Some(VERSION.into()),
            in_footer: true,
            strategy: None,
        }),
        "twenty-twenty-one-responsive-embeds-script",
    )
}

/// twenty_twenty_one_non_latin_languages(): no fallback fonts for en-US.
fn non_latin_languages<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let locale = wprs_theme::classic::general::get_bloginfo(ctx, "language")?;
    if locale != b"en-US" {
        return unsupported("Twenty Twenty-One non-Latin font fallbacks");
    }
    Ok(())
}

/// Twenty_Twenty_One_Custom_Colors::get_relative_luminance_from_hex().
pub fn relative_luminance_from_hex(hex: &Value) -> Result<i64, ThemeError> {
    let Value::String(hex) = hex else {
        return unsupported("non-string background colors");
    };
    let mut hex: Vec<u8> = hex.iter().copied().skip_while(|c| *c == b'#').collect();
    if hex.len() == 3 {
        hex = vec![hex[0], hex[0], hex[1], hex[1], hex[2], hex[2]];
    }
    // hexdec() ignores characters that are not hexadecimal digits.
    let hexdec = |part: &[u8]| -> f64 {
        part.iter()
            .filter_map(|c| (*c as char).to_digit(16))
            .fold(0.0, |acc, d| acc * 16.0 + f64::from(d))
    };
    let part = |from: usize| hex.get(from..(from + 2).min(hex.len())).unwrap_or(&[]);
    let lum = 0.2126 * hexdec(part(0)) + 0.7152 * hexdec(part(2)) + 0.0722 * hexdec(part(4));
    Ok(lum.round() as i64)
}

fn background_color<C: ThemeContext>(ctx: &mut C) -> Result<Value, ThemeError> {
    mods::get_theme_mod(ctx, "background_color", text("D1E4DD"))
}

/// Twenty_Twenty_One_Custom_Colors::custom_color_variables().
fn custom_color_variables<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let background = background_color(ctx)?;
    let Value::String(color) = &background else {
        return unsupported("non-string background colors");
    };
    if !color.eq_ignore_ascii_case(b"d1e4dd") {
        let css = generate_custom_color_variables(&background)?;
        head::wp_add_inline_style(ctx, "twenty-twenty-one-style", &css);
    }
    Ok(())
}

/// Twenty_Twenty_One_Custom_Colors::editor_custom_color_variables().
fn editor_custom_color_variables<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    // get_theme_file_uri( 'assets/css/custom-color-overrides.css' ).
    let src = template_uri(ctx, "/assets/css/custom-color-overrides.css")?;
    head::wp_enqueue_style(
        ctx,
        "twenty-twenty-one-custom-color-overrides",
        Some(&src),
        &[],
        Some(VERSION),
        "all",
    )?;
    let background = background_color(ctx)?;
    let Value::String(color) = &background else {
        return unsupported("non-string background colors");
    };
    if !color.eq_ignore_ascii_case(b"d1e4dd") {
        let css = generate_custom_color_variables(&background)?;
        // The 'editor' context scopes the variables to the editor canvas.
        let css = css.replacen(":root{", ":root .editor-styles-wrapper{", 1);
        head::wp_add_inline_style(ctx, "twenty-twenty-one-custom-color-overrides", &css);
    }
    Ok(())
}

/// Twenty_Twenty_One_Custom_Colors::custom_get_readable_color().
fn custom_get_readable_color(background: &Value) -> Result<&'static str, ThemeError> {
    Ok(if 127 < relative_luminance_from_hex(background)? {
        "#000"
    } else {
        "#fff"
    })
}

/// Twenty_Twenty_One_Custom_Colors::generate_custom_color_variables()
/// for the front end, given the non-default background color.
fn generate_custom_color_variables(background: &Value) -> Result<String, ThemeError> {
    let Value::String(color) = background else {
        return unsupported("non-string background colors");
    };
    let color = String::from_utf8_lossy(color);
    let readable = custom_get_readable_color(background)?;
    let mut css = String::from(":root{");
    css.push_str(&format!("--global--color-background: #{color};"));
    css.push_str(&format!("--global--color-primary: {readable};"));
    css.push_str(&format!("--global--color-secondary: {readable};"));
    css.push_str(&format!("--button--color-background: {readable};"));
    css.push_str(&format!("--button--color-text-hover: {readable};"));
    if readable == "#fff" {
        css.push_str("--table--stripes-border-color: rgba(240, 240, 240, 0.15);");
        css.push_str("--table--stripes-background-color: rgba(240, 240, 240, 0.15);");
    }
    css.push('}');
    Ok(css)
}

fn push_class(classes: &Value, class: &str) -> Result<Value, ThemeError> {
    let Value::Array(classes) = classes else {
        return unsupported("non-array class lists");
    };
    let mut classes = classes.clone();
    let next = classes
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(n) => Some(*n + 1),
            Key::String(_) => None,
        })
        .max()
        .unwrap_or(0)
        .max(0);
    classes.insert(Key::Int(next), text(class));
    Ok(Value::Array(classes))
}

/// Twenty_Twenty_One_Custom_Colors::body_class().
fn custom_colors_body_class<C: ThemeContext>(
    ctx: &mut C,
    args: &[Value],
) -> Result<Value, ThemeError> {
    let background = background_color(ctx)?;
    let luminance = relative_luminance_from_hex(&background)?;
    let mut classes = args.first().cloned().unwrap_or(Value::Null);
    classes = push_class(
        &classes,
        if 127 > luminance {
            "is-dark-theme"
        } else {
            "is-light-theme"
        },
    )?;
    if 225 <= luminance {
        classes = push_class(&classes, "has-background-white")?;
    }
    Ok(classes)
}

/// inc/template-functions.php.
fn template_functions<C: ThemeContext + 'static>(ctx: &mut C) {
    add_filter(
        ctx,
        "body_class",
        "twenty_twenty_one_body_classes",
        10,
        1,
        body_classes,
    );
    add_filter(
        ctx,
        "post_class",
        "twenty_twenty_one_post_classes",
        10,
        3,
        |_, args| push_class(&args.first().cloned().unwrap_or(Value::Null), "entry"),
    );
    add_action(
        ctx,
        "wp_head",
        "twenty_twenty_one_pingback_header",
        10,
        pingback_header,
    );
    add_action(
        ctx,
        "wp_footer",
        "twenty_twenty_one_supports_js",
        10,
        supports_js,
    );
    add_filter(
        ctx,
        "comment_form_defaults",
        "twenty_twenty_one_comment_form_defaults",
        10,
        1,
        comment_form_defaults,
    );
    add_filter(
        ctx,
        "excerpt_more",
        "twenty_twenty_one_continue_reading_link_excerpt",
        10,
        1,
        crate::template_tags::continue_reading_link_excerpt,
    );
    add_filter(
        ctx,
        "the_content_more_link",
        "twenty_twenty_one_continue_reading_link",
        10,
        1,
        crate::template_tags::continue_reading_link,
    );
    add_filter(
        ctx,
        "the_title",
        "twenty_twenty_one_post_title",
        10,
        1,
        |_, args| {
            let title = args.first().cloned().unwrap_or(Value::Null);
            // '' === $title: only an empty string.
            Ok(if title == text("") {
                text("Untitled")
            } else {
                title
            })
        },
    );
    add_filter(
        ctx,
        "get_calendar",
        "twenty_twenty_one_change_calendar_nav_arrows",
        10,
        1,
        change_calendar_nav_arrows,
    );
    add_filter(
        ctx,
        "the_password_form",
        "twenty_twenty_one_password_form",
        10,
        2,
        password_form,
    );
    add_filter(
        ctx,
        "wp_get_attachment_image_attributes",
        "twenty_twenty_one_get_attachment_image_attributes",
        10,
        3,
        crate::template_tags::attachment_image_attributes,
    );
}

/// twenty_twenty_one_password_form( $output, $post ).
fn password_form<C: ThemeContext>(ctx: &mut C, args: &[Value]) -> Result<Value, ThemeError> {
    let id = match args.get(1) {
        Some(Value::Object { properties, .. }) => properties
            .get(&Key::from_bytes(b"ID".to_vec()))
            .map_or(0, Value::to_int),
        _ => 0,
    };
    if id == 0 {
        // wp_rand() labels.
        return unsupported("password forms without a post");
    }
    if ctx.hooks().has("site_url", None, None).to_bool() {
        return unsupported("site_url callbacks");
    }
    let Value::String(siteurl) = wprs_options::get(ctx, "siteurl", None)? else {
        return unsupported("non-string siteurl");
    };
    if !(siteurl.starts_with(b"http://") || siteurl.starts_with(b"https://")) {
        return unsupported("non-HTTP(S) siteurl for the password form");
    }
    let action = wprs_theme::classic::general::esc_url(
        ctx,
        &[siteurl.as_slice(), b"/wp-login.php?action=postpass"].concat(),
    )?;
    let label = wprs_theme::classic::general::esc_attr(ctx, format!("pwbox-{id}").as_bytes())?;
    let output = [
        b"<p class=\"post-password-message\">This content is password protected. Please enter a password to view.</p>\n\t<form action=\"".as_slice(),
        &action,
        b"\" class=\"post-password-form\" method=\"post\">\n\t<label class=\"post-password-form__label\" for=\"",
        &label,
        b"\">Password</label><input class=\"post-password-form__input\" name=\"post_password\" id=\"",
        &label,
        b"\" type=\"password\" spellcheck=\"false\" size=\"20\" /><input type=\"submit\" class=\"post-password-form__submit\" name=\"Submit\" value=\"Enter\" /></form>\n\t",
    ]
    .concat();
    Ok(Value::String(output))
}

/// Twenty_Twenty_One_Dark_Mode::add_privacy_policy_content():
/// wp_kses_post( wpautop( $content, false ) ) of the theme's suggested text.
fn add_privacy_policy_content<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    wprs_theme::classic::wp_add_privacy_policy_content(
        ctx,
        b"Twenty Twenty-One",
        b"<p class=\"privacy-policy-tutorial\">Twenty Twenty-One uses LocalStorage when Dark Mode support is enabled.</p>\n<p><strong class=\"privacy-policy-tutorial\">Suggested text:</strong> This website uses LocalStorage to save the setting when Dark Mode support is turned on or off.<br> LocalStorage is necessary for the setting to work and is only used when a user clicks on the Dark Mode button.<br> No data is saved in the database or transferred.</p>\n",
    )
}

/// twenty_twenty_one_body_classes().
fn body_classes<C: ThemeContext>(ctx: &mut C, args: &[Value]) -> Result<Value, ThemeError> {
    let mut classes = push_class(&args.first().cloned().unwrap_or(Value::Null), "no-js")?;
    classes = push_class(
        &classes,
        if conditional::is_singular(ctx)? {
            "singular"
        } else {
            "hfeed"
        },
    )?;
    if menus::has_nav_menu(ctx, "primary")? {
        classes = push_class(&classes, "has-main-navigation")?;
    }
    if !widgets::is_active_sidebar(ctx, "sidebar-1")? {
        classes = push_class(&classes, "no-widgets")?;
    }
    Ok(classes)
}

/// twenty_twenty_one_pingback_header().
fn pingback_header<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if conditional::is_singular(ctx)? && conditional::pings_open(ctx)? {
        let url = wprs_theme::classic::general::get_bloginfo(ctx, "pingback_url")?;
        let url = wprs_theme::classic::general::esc_url(ctx, &url)?;
        echo(
            ctx,
            [b"<link rel=\"pingback\" href=\"".as_slice(), &url, b"\">"].concat(),
        );
    }
    Ok(())
}

/// twenty_twenty_one_supports_js().
fn supports_js<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let js =
        "document.body.classList.remove('no-js');\n//# sourceURL=twenty_twenty_one_supports_js";
    let tag = wprs_theme::classic::head::wp_get_inline_script_tag(ctx, js)?;
    echo(ctx, tag);
    Ok(())
}

/// inc/menu-functions.php: the walker filters run only inside wp_nav_menu().
fn menu_functions<C: ThemeContext + 'static>(ctx: &mut C) {
    add_filter(
        ctx,
        "walker_nav_menu_start_el",
        "twenty_twenty_one_add_sub_menu_toggle",
        10,
        4,
        add_sub_menu_toggle,
    );
    add_filter(
        ctx,
        "walker_nav_menu_start_el",
        "twenty_twenty_one_nav_menu_social_icons",
        10,
        4,
        nav_menu_social_icons,
    );
    add_filter(
        ctx,
        "nav_menu_item_args",
        "twenty_twenty_one_add_menu_description_args",
        10,
        3,
        add_menu_description_args,
    );
}

/// Twenty_Twenty_One_Dark_Mode::switch_should_render().
fn dark_mode_switch_renders<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let respect = mods::get_theme_mod(ctx, "respect_user_color_preference", Value::Bool(false))?;
    if !respect.to_bool() {
        return Ok(false);
    }
    // global $is_IE.
    if ctx.theme_state().chrome_frame {
        return unsupported("Chrome Frame browser detection");
    }
    if ctx.theme_state().is_ie {
        return Ok(false);
    }
    let background = background_color(ctx)?;
    Ok(127 <= relative_luminance_from_hex(&background)?)
}

/// Twenty_Twenty_One_Dark_Mode::enqueue_scripts().
fn dark_mode_enqueue_scripts<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if !dark_mode_switch_renders(ctx)? {
        return Ok(());
    }
    if wprs_theme::classic::general::is_rtl(ctx)? {
        return unsupported("the right-to-left dark mode stylesheet");
    }
    let url = template_uri(ctx, "/assets/css/style-dark-mode.css")?;
    head::wp_enqueue_style(
        ctx,
        "tt1-dark-mode",
        Some(&url),
        &["twenty-twenty-one-style"],
        Some(VERSION),
        "all",
    )
}

/// Twenty_Twenty_One_Dark_Mode::html_classes().
fn dark_mode_html_classes<C: ThemeContext>(
    ctx: &mut C,
    args: &[Value],
) -> Result<Value, ThemeError> {
    let classes = args.first().cloned().unwrap_or(Value::Null);
    if !dark_mode_switch_renders(ctx)? {
        return Ok(classes);
    }
    // switch_should_render() already checked the preference and luminance.
    Ok(Value::String(if classes.to_bool() {
        b" respect-color-scheme-preference".to_vec()
    } else {
        b"respect-color-scheme-preference".to_vec()
    }))
}

/// Twenty_Twenty_One_Dark_Mode::the_switch(): the_html() and the_script().
fn dark_mode_the_switch<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if !dark_mode_switch_renders(ctx)? {
        return Ok(());
    }
    if wprs_theme::classic::general::is_rtl(ctx)? {
        return unsupported("the right-to-left dark mode switch");
    }
    wprs_theme::classic::echo(
        ctx,
        "<button id=\"dark-mode-toggler\" class=\"fixed-bottom\" aria-pressed=\"false\" onClick=\"toggleDarkMode()\">Dark Mode: <span aria-hidden=\"true\"></span></button>",
    );
    wprs_theme::classic::echo(ctx, include_str!("dark_mode_style.html"));
    // the_script(): the toggler file inline, with its sourceURL.
    let uri = template_uri(ctx, "/assets/js/dark-mode-toggler.js")?;
    let uri = String::from_utf8_lossy(&uri).into_owned();
    let js = format!(
        "{}\n//# sourceURL={uri}",
        include_str!("../assets/js/dark-mode-toggler.js").trim_end()
    );
    let tag = wprs_theme::classic::head::wp_get_inline_script_tag(ctx, &js)?;
    wprs_theme::classic::echo(ctx, tag);
    Ok(())
}

/// Twenty_Twenty_One_Dark_Mode::editor_custom_color_variables().
fn dark_mode_editor_custom_color_variables<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if !dark_mode_switch_renders(ctx)? {
        return Ok(());
    }
    unsupported("Twenty Twenty-One dark mode editor support")
}

/// classes/class-twenty-twenty-one-dark-mode.php: new Twenty_Twenty_One_Dark_Mode().
fn dark_mode<C: ThemeContext + 'static>(ctx: &mut C) {
    if ctx.is_admin() {
        add_action(
            ctx,
            "enqueue_block_assets",
            "Twenty_Twenty_One_Dark_Mode::editor_custom_color_variables",
            10,
            dark_mode_editor_custom_color_variables,
        );
    }
    add_action(
        ctx,
        "wp_enqueue_scripts",
        "Twenty_Twenty_One_Dark_Mode::enqueue_scripts",
        10,
        dark_mode_enqueue_scripts,
    );
    add_action(
        ctx,
        "customize_controls_enqueue_scripts",
        "Twenty_Twenty_One_Dark_Mode::customize_controls_enqueue_scripts",
        10,
        editor_only,
    );
    add_action(
        ctx,
        "customize_register",
        "Twenty_Twenty_One_Dark_Mode::customizer_controls",
        10,
        editor_only,
    );
    add_filter(
        ctx,
        "twentytwentyone_html_classes",
        "Twenty_Twenty_One_Dark_Mode::html_classes",
        10,
        1,
        dark_mode_html_classes,
    );
    add_filter(
        ctx,
        "admin_body_class",
        "Twenty_Twenty_One_Dark_Mode::admin_body_classes",
        10,
        1,
        |ctx, args| {
            // Unchanged unless the dark mode switch renders; then the block
            // editor screens get twentytwentyone-supports-dark-theme.
            if !dark_mode_switch_renders(ctx)? {
                return Ok(args.first().cloned().unwrap_or(Value::Null));
            }
            unsupported("Twenty Twenty-One dark mode admin body classes")
        },
    );
    add_action(
        ctx,
        "wp_footer",
        "Twenty_Twenty_One_Dark_Mode::the_switch",
        10,
        dark_mode_the_switch,
    );
    add_action(
        ctx,
        "admin_init",
        "Twenty_Twenty_One_Dark_Mode::add_privacy_policy_content",
        10,
        add_privacy_policy_content,
    );
}

/// twenty_twenty_one_comment_form_defaults().
fn comment_form_defaults<C: ThemeContext>(_: &mut C, args: &[Value]) -> Result<Value, ThemeError> {
    let Some(Value::Array(defaults)) = args.first() else {
        return unsupported("non-array comment form defaults");
    };
    let mut defaults = defaults.clone();
    let field = Key::from_bytes(b"comment_field".to_vec());
    let value = match defaults.get(&field) {
        Some(Value::String(s)) => s.clone(),
        _ => Vec::new(),
    };
    // preg_replace( '/rows="\d+"/', 'rows="5"', ... ).
    let (value, _) = wprs_php::pcre::preg_replace(b"/rows=\"\\d+\"/", b"rows=\"5\"", &value, None)
        .map_err(|e| ThemeError::Unsupported(format!("{e:?}")))?;
    defaults.insert(field, Value::String(value));
    Ok(Value::Array(defaults))
}

/// twenty_twenty_one_change_calendar_nav_arrows().
fn change_calendar_nav_arrows<C: ThemeContext>(
    ctx: &mut C,
    args: &[Value],
) -> Result<Value, ThemeError> {
    let Some(Value::String(output)) = args.first() else {
        return unsupported("non-string calendar output");
    };
    if wprs_theme::classic::general::is_rtl(ctx)? {
        return unsupported("right-to-left calendar arrows");
    }
    let left = crate::icons::get_icon_svg(ctx, "ui", "arrow_left", 24)?;
    let right = crate::icons::get_icon_svg(ctx, "ui", "arrow_right", 24)?;
    let output = replace_bytes(output, b"&laquo; ", &left);
    let output = replace_bytes(&output, b" &raquo;", &right);
    Ok(Value::String(output))
}

fn replace_bytes(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

fn object_property(value: &Value, name: &str) -> Value {
    match value {
        Value::Object { properties, .. } => properties
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .cloned()
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// twenty_twenty_one_add_sub_menu_toggle().
fn add_sub_menu_toggle<C: ThemeContext>(ctx: &mut C, args: &[Value]) -> Result<Value, ThemeError> {
    let output = match args.first() {
        Some(Value::String(s)) => s.clone(),
        _ => return unsupported("non-string menu item output"),
    };
    let item = args.get(1).cloned().unwrap_or(Value::Null);
    let depth = args.get(2).cloned().unwrap_or(Value::Null);
    let menu_args = args.get(3).cloned().unwrap_or(Value::Null);
    let has_children = match object_property(&item, "classes") {
        Value::Array(classes) => classes
            .iter()
            .any(|(_, c)| *c == Value::String(b"menu-item-has-children".to_vec())),
        _ => false,
    };
    if object_property(&menu_args, "theme_location") == Value::String(b"primary".to_vec())
        && depth == Value::Int(0)
        && has_children
    {
        let plus = crate::icons::get_icon_svg(ctx, "ui", "plus", 18)?;
        let minus = crate::icons::get_icon_svg(ctx, "ui", "minus", 18)?;
        let mut output = output;
        output.extend_from_slice(b"<button class=\"sub-menu-toggle\" aria-expanded=\"false\" onClick=\"twentytwentyoneExpandSubMenu(this)\">");
        output.extend_from_slice(b"<span class=\"icon-plus\">");
        output.extend_from_slice(&plus);
        output.extend_from_slice(b"</span><span class=\"icon-minus\">");
        output.extend_from_slice(&minus);
        output.extend_from_slice(
            b"</span><span class=\"screen-reader-text\">Open menu</span></button>",
        );
        return Ok(Value::String(output));
    }
    Ok(Value::String(output))
}

/// twenty_twenty_one_nav_menu_social_icons().
fn nav_menu_social_icons<C: ThemeContext>(
    ctx: &mut C,
    args: &[Value],
) -> Result<Value, ThemeError> {
    let output = args.first().cloned().unwrap_or(Value::Null);
    let item = args.get(1).cloned().unwrap_or(Value::Null);
    let menu_args = args.get(3).cloned().unwrap_or(Value::Null);
    if object_property(&menu_args, "theme_location") == Value::String(b"footer".to_vec()) {
        let url = match object_property(&item, "url") {
            Value::String(s) => s,
            _ => Vec::new(),
        };
        if let Some(svg) = crate::icons::get_social_link_svg(ctx, &url, 24)?
            && !svg.is_empty()
        {
            let Value::String(output) = output else {
                return unsupported("non-string menu item output");
            };
            let link_before = match object_property(&menu_args, "link_before") {
                Value::String(s) => s,
                _ => Vec::new(),
            };
            if link_before.is_empty() {
                return unsupported("str_replace() with an empty search string");
            }
            // str_replace( $args->link_before, $svg, $item_output ).
            return Ok(Value::String(replace_bytes(&output, &link_before, &svg)));
        }
    }
    Ok(output)
}

/// twenty_twenty_one_add_menu_description_args().
fn add_menu_description_args<C: ThemeContext>(
    _: &mut C,
    args: &[Value],
) -> Result<Value, ThemeError> {
    let Some(Value::Object { class, properties }) = args.first() else {
        return unsupported("non-object menu arguments");
    };
    let mut properties = properties.clone();
    let link_after = Key::from_bytes(b"link_after".to_vec());
    if properties.get(&link_after) != Some(&Value::String(b"</span>".to_vec())) {
        properties.insert(link_after.clone(), Value::String(Vec::new()));
    }
    let item = args.get(1).cloned().unwrap_or(Value::Null);
    let depth = args.get(2).cloned().unwrap_or(Value::Null);
    if depth == Value::Int(0) && object_property(&item, "description").to_bool() {
        let Value::String(description) = object_property(&item, "description") else {
            return unsupported("non-string menu item description");
        };
        properties.insert(
            link_after,
            Value::String(
                [
                    b"<p class=\"menu-item-description\"><span>".as_slice(),
                    &description,
                    b"</span></p>",
                ]
                .concat(),
            ),
        );
    }
    Ok(Value::Object {
        class: class.clone(),
        properties,
    })
}
