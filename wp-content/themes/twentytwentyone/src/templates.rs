//! The theme's template files. Static markup is written as the PHP files
//! have it; `<?php ... ?>` blocks become calls.
use wprs_php::{Key, PhpArray, Value};
use wprs_theme::classic::{
    Templates, comment_template, conditional, echo, general, head, html::raw, menus, mods,
    nav_menu, post, tags, widgets,
};
use wprs_theme::{ThemeContext, ThemeError, html};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

pub fn register<C: ThemeContext + 'static>(templates: &mut Templates<C>) {
    templates
        .add("header", header::<C>)
        .add("footer", footer::<C>)
        .add("404", not_found::<C>)
        .add("searchform", searchform::<C>)
        .add("template-parts/header/site-header", site_header::<C>)
        .add("template-parts/header/site-branding", site_branding::<C>)
        .add("template-parts/header/site-nav", site_nav::<C>)
        .add("template-parts/footer/footer-widgets", footer_widgets::<C>);
    templates
        .add("index", index::<C>)
        .add("template-parts/content/content", content::<C>)
        .add(
            "template-parts/content/content-excerpt",
            content_excerpt::<C>,
        )
        .add("template-parts/content/content-none", content_none::<C>)
        .add("template-parts/header/excerpt-header", excerpt_header::<C>)
        .add("template-parts/excerpt/excerpt", excerpt::<C>)
        .add(
            "template-parts/excerpt/excerpt-aside",
            excerpt_full_content::<C>,
        )
        .add(
            "template-parts/excerpt/excerpt-status",
            excerpt_full_content::<C>,
        )
        .add("template-parts/excerpt/excerpt-audio", excerpt_audio::<C>)
        .add("template-parts/excerpt/excerpt-video", excerpt_video::<C>)
        .add("template-parts/excerpt/excerpt-chat", excerpt_chat::<C>)
        .add(
            "template-parts/excerpt/excerpt-gallery",
            excerpt_gallery::<C>,
        )
        .add("template-parts/excerpt/excerpt-image", excerpt_image::<C>)
        .add("template-parts/excerpt/excerpt-link", excerpt_link::<C>)
        .add("template-parts/excerpt/excerpt-quote", excerpt_quote::<C>);
    templates
        .add("search", search::<C>)
        .add("archive", archive::<C>);
    templates
        .add("single", single::<C>)
        .add("page", page::<C>)
        .add("comments", comments::<C>)
        .add("template-parts/content/content-single", content_single::<C>)
        .add("template-parts/content/content-page", content_page::<C>)
        .add("template-parts/header/entry-header", entry_header::<C>)
        .add("template-parts/post/author-bio", author_bio::<C>);
    templates.add("image", image::<C>);
}

fn no_args() -> PhpArray {
    PhpArray::new()
}

/// twentytwentyone_the_html_classes().
fn the_html_classes<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let classes = wprs_hooks::apply_filters(
        ctx,
        "twentytwentyone_html_classes",
        Value::String(Vec::new()),
        &[],
    );
    wprs_theme::classic::take_hook_error(ctx)?;
    if !classes.to_bool() {
        return Ok(());
    }
    let Value::String(classes) = classes else {
        return unsupported("non-string twentytwentyone_html_classes results");
    };
    let classes = general::esc_attr(ctx, &classes)?;
    html!(ctx, "class=\"" { raw(classes) } "\"");
    Ok(())
}

/// `true === get_theme_mod( 'display_title_and_tagline', true )`.
fn show_title<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    Ok(
        mods::get_theme_mod(ctx, "display_title_and_tagline", Value::Bool(true))?
            == Value::Bool(true),
    )
}

/// header.php.
fn header<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    echo(ctx, "<!doctype html>\n<html ");
    general::language_attributes(ctx)?;
    echo(ctx, " ");
    the_html_classes(ctx)?;
    echo(ctx, ">\n<head>\n\t<meta charset=\"");
    general::bloginfo(ctx, "charset")?;
    echo(
        ctx,
        "\" />\n\t<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n\t",
    );
    head::wp_head(ctx)?;
    echo(ctx, "</head>\n\n<body ");
    general::body_class(ctx)?;
    echo(ctx, ">\n");
    head::wp_body_open(ctx)?;
    echo(
        ctx,
        "<div id=\"page\" class=\"site\">\n\t<a class=\"skip-link screen-reader-text\" href=\"#content\">\n\t\tSkip to content\t</a>\n\n\t",
    );
    tags::get_template_part(ctx, "template-parts/header/site-header", None, &no_args())?;
    echo(
        ctx,
        "\n\t<div id=\"content\" class=\"site-content\">\n\t\t<div id=\"primary\" class=\"content-area\">\n\t\t\t<main id=\"main\" class=\"site-main\">\n",
    );
    Ok(())
}

/// footer.php.
fn footer<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    echo(
        ctx,
        "\t\t\t</main><!-- #main -->\n\t\t</div><!-- #primary -->\n\t</div><!-- #content -->\n\n\t",
    );
    tags::get_template_part(
        ctx,
        "template-parts/footer/footer-widgets",
        None,
        &no_args(),
    )?;
    echo(
        ctx,
        "\n\t<footer id=\"colophon\" class=\"site-footer\">\n\n\t\t",
    );
    if menus::has_nav_menu(ctx, "footer")? {
        echo(
            ctx,
            "\t\t\t<nav aria-label=\"Secondary menu\" class=\"footer-navigation\">\n\t\t\t\t<ul class=\"footer-navigation-wrapper\">\n\t\t\t\t\t",
        );
        nav_menu::wp_nav_menu(
            ctx,
            nav_menu::NavMenuArgs {
                theme_location: b"footer".to_vec(),
                items_wrap: b"%3$s".to_vec(),
                container: None,
                depth: 1,
                link_before: b"<span>".to_vec(),
                link_after: b"</span>".to_vec(),
                fallback: false,
                ..Default::default()
            },
        )?;
        echo(
            ctx,
            "\t\t\t\t</ul><!-- .footer-navigation-wrapper -->\n\t\t\t</nav><!-- .footer-navigation -->\n\t\t",
        );
    }
    echo(
        ctx,
        "<div class=\"site-info\">\n\t\t\t<div class=\"site-name\">\n\t\t\t\t",
    );
    let name = general::get_bloginfo_raw(ctx, "name")?;
    if mods::has_custom_logo(ctx)? {
        echo(ctx, "\t<div class=\"site-logo\">");
        mods::the_custom_logo(ctx)?;
        echo(ctx, "</div>\n\t\t\t\t");
    } else if !name.is_empty()
        && mods::get_theme_mod(ctx, "display_title_and_tagline", Value::Bool(true))?.to_bool()
    {
        if conditional::is_front_page(ctx)? && !conditional::is_paged(ctx)? {
            general::bloginfo(ctx, "name")?;
        } else {
            let home = general::home_url(ctx, "/")?;
            let home = general::esc_url(ctx, &home)?;
            echo(ctx, [b"<a href=\"".as_slice(), &home, b"\">"].concat());
            general::bloginfo(ctx, "name")?;
            echo(ctx, "</a>");
        }
    }
    echo(ctx, "\t\t\t</div><!-- .site-name -->\n\n\t\t\t");
    general::the_privacy_policy_link(ctx, "<div class=\"privacy-policy\">", "</div>")?;
    echo(
        ctx,
        "\n\t\t\t<div class=\"powered-by\">\n\t\t\t\tProudly powered by <a href=\"https://wordpress.org/\">WordPress</a>.\t\t\t</div><!-- .powered-by -->\n\n\t\t</div><!-- .site-info -->\n\t</footer><!-- #colophon -->\n\n</div><!-- #page -->\n\n",
    );
    head::wp_footer(ctx)?;
    echo(ctx, "\n</body>\n</html>\n");
    Ok(())
}

/// 404.php.
fn not_found<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    tags::get_header(ctx, None, &no_args())?;
    echo(
        ctx,
        "\n\t<header class=\"page-header alignwide\">\n\t\t<h1 class=\"page-title\">Nothing here</h1>\n\t</header><!-- .page-header -->\n\n\t<div class=\"error-404 not-found default-max-width\">\n\t\t<div class=\"page-content\">\n\t\t\t<p>It looks like nothing was found at this location. Maybe try a search?</p>\n\t\t\t",
    );
    general::get_search_form(ctx, PhpArray::new())?;
    echo(
        ctx,
        "\t\t</div><!-- .page-content -->\n\t</div><!-- .error-404 -->\n\n",
    );
    tags::get_footer(ctx, None, &no_args())?;
    Ok(())
}

/// searchform.php.
fn searchform<C: ThemeContext + 'static>(ctx: &mut C, args: &PhpArray) -> Result<(), ThemeError> {
    let unique_id = general::wp_unique_id(ctx, "search-form-");
    let aria_label = match args.get(&Key::from_bytes(b"aria_label".to_vec())) {
        Some(Value::String(label)) if !label.is_empty() && label != b"0" => {
            let label = general::esc_attr(ctx, label)?;
            [b"aria-label=\"".as_slice(), &label, b"\""].concat()
        }
        _ => Vec::new(),
    };
    let home = general::home_url(ctx, "/")?;
    let action = general::esc_url(ctx, &home)?;
    let query = general::get_search_query(ctx, true)?;
    let id = general::esc_attr(ctx, unique_id.as_bytes())?;
    html!(ctx,
        "<form role=\"search\" " { raw(aria_label) } " method=\"get\" class=\"search-form\" action=\"" { raw(action) } "\">\n"
        "\t<label for=\"" { raw(&id) } "\">Search&hellip;</label>\n"
        "\t<input type=\"search\" id=\"" { raw(&id) } "\" class=\"search-field\" value=\"" { raw(query) } "\" name=\"s\" />\n"
        "\t<input type=\"submit\" class=\"search-submit\" value=\"Search\" />\n"
        "</form>\n"
    );
    Ok(())
}

/// template-parts/header/site-header.php.
fn site_header<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let mut wrapper_classes = String::from("site-header");
    if mods::has_custom_logo(ctx)? {
        wrapper_classes.push_str(" has-logo");
    }
    if show_title(ctx)? {
        wrapper_classes.push_str(" has-title-and-tagline");
    }
    if menus::has_nav_menu(ctx, "primary")? {
        wrapper_classes.push_str(" has-menu");
    }
    let wrapper_classes = general::esc_attr(ctx, wrapper_classes.as_bytes())?;
    html!(ctx, "\n<header id=\"masthead\" class=\"" { raw(wrapper_classes) } "\">\n\n\t");
    tags::get_template_part(ctx, "template-parts/header/site-branding", None, &no_args())?;
    echo(ctx, "\t");
    tags::get_template_part(ctx, "template-parts/header/site-nav", None, &no_args())?;
    echo(ctx, "\n</header><!-- #masthead -->\n");
    Ok(())
}

/// template-parts/header/site-branding.php.
fn site_branding<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let blog_info = general::get_bloginfo_raw(ctx, "name")?;
    let description = general::get_bloginfo(ctx, "description")?;
    let show_title = show_title(ctx)?;
    let header_class = if show_title {
        "site-title"
    } else {
        "screen-reader-text"
    };
    let header_class = general::esc_attr(ctx, header_class.as_bytes())?;
    echo(ctx, "\n");
    if mods::has_custom_logo(ctx)? && show_title {
        echo(ctx, "\t<div class=\"site-logo\">");
        mods::the_custom_logo(ctx)?;
        echo(ctx, "</div>\n");
    }
    echo(ctx, "\n<div class=\"site-branding\">\n\n\t");
    if mods::has_custom_logo(ctx)? && !show_title {
        echo(ctx, "\t<div class=\"site-logo\">");
        mods::the_custom_logo(ctx)?;
        echo(ctx, "</div>\n\t");
    }
    if !blog_info.is_empty() {
        let front = conditional::is_front_page(ctx)?;
        let paged = conditional::is_paged(ctx)?;
        if front && !paged {
            html!(ctx, "<h1 class=\"" { raw(&header_class) } "\">" { blog_info.as_slice() } "</h1>");
        } else {
            let home = general::home_url(ctx, "/")?;
            let home = general::esc_url(ctx, &home)?;
            if front && !conditional::is_home(ctx)? {
                html!(ctx,
                    "<h1 class=\"" { raw(&header_class) } "\"><a href=\"" { raw(home) } "\" rel=\"home\">" { blog_info.as_slice() } "</a></h1>"
                );
            } else {
                html!(ctx,
                    "<p class=\"" { raw(&header_class) } "\"><a href=\"" { raw(home) } "\" rel=\"home\">" { blog_info.as_slice() } "</a></p>"
                );
            }
        }
    }
    echo(ctx, "\n\t\n\t");
    if !description.is_empty() && show_title {
        html!(ctx, "<p class=\"site-description\">\n\t\t\t" { raw(description) } "\t\t</p>\n\t");
    }
    echo(ctx, "</div><!-- .site-branding -->\n");
    Ok(())
}

/// template-parts/header/site-nav.php.
fn site_nav<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    echo(ctx, "\n");
    if menus::has_nav_menu(ctx, "primary")? {
        let menu = crate::icons::get_icon_svg(ctx, "ui", "menu", 24)?;
        let close = crate::icons::get_icon_svg(ctx, "ui", "close", 24)?;
        echo(
            ctx,
            [
                b"\t<nav id=\"site-navigation\" class=\"primary-navigation\" aria-label=\"Primary menu\">\n\t\t<div class=\"menu-button-container\">\n\t\t\t<button id=\"primary-mobile-menu\" class=\"button\" aria-controls=\"primary-menu-list\" aria-expanded=\"false\">\n\t\t\t\t<span class=\"dropdown-icon open\">Menu\t\t\t\t\t".as_slice(),
                &menu,
                b"\t\t\t\t</span>\n\t\t\t\t<span class=\"dropdown-icon close\">Close\t\t\t\t\t",
                &close,
                b"\t\t\t\t</span>\n\t\t\t</button><!-- #primary-mobile-menu -->\n\t\t</div><!-- .menu-button-container -->\n\t\t",
            ]
            .concat(),
        );
        nav_menu::wp_nav_menu(
            ctx,
            nav_menu::NavMenuArgs {
                theme_location: b"primary".to_vec(),
                menu_class: b"menu-wrapper".to_vec(),
                container_class: b"primary-menu-container".to_vec(),
                items_wrap: b"<ul id=\"primary-menu-list\" class=\"%2$s\">%3$s</ul>".to_vec(),
                fallback: false,
                ..Default::default()
            },
        )?;
        echo(ctx, "\t</nav><!-- #site-navigation -->\n\t");
    }
    Ok(())
}

/// template-parts/footer/footer-widgets.php.
fn footer_widgets<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    if widgets::is_active_sidebar(ctx, "sidebar-1")? {
        echo(ctx, "\n\t<aside class=\"widget-area\">\n\t\t");
        widgets::dynamic_sidebar(ctx, "sidebar-1")?;
        echo(ctx, "\t</aside><!-- .widget-area -->\n\n\t");
    }
    Ok(())
}

/// index.php.
fn index<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    tags::get_header(ctx, None, &no_args())?;
    if conditional::is_home(ctx)? && !conditional::is_front_page(ctx)? {
        let title = general::single_post_title(ctx)?;
        if !title.is_empty() && title != b"0" {
            echo(
                ctx,
                [
                    b"\n\t<header class=\"page-header alignwide\">\n\t\t<h1 class=\"page-title\">"
                        .as_slice(),
                    &title,
                    b"</h1>\n\t</header><!-- .page-header -->\n",
                ]
                .concat(),
            );
        }
    }
    echo(ctx, "\n");
    let had_posts = post::each_post(ctx, |ctx| {
        let display = mods::get_theme_mod(
            ctx,
            "display_excerpt_or_full_post",
            Value::String(b"excerpt".to_vec()),
        )?;
        let name = match display {
            Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
            Value::Bool(false) | Value::Null => String::new(),
            _ => return unsupported("non-string display_excerpt_or_full_post theme mod"),
        };
        tags::get_template_part(
            ctx,
            "template-parts/content/content",
            Some(&name),
            &no_args(),
        )?;
        Ok(())
    })?;
    if had_posts {
        crate::template_tags::the_posts_navigation(ctx)?;
    } else {
        tags::get_template_part(ctx, "template-parts/content/content-none", None, &no_args())?;
    }
    tags::get_footer(ctx, None, &no_args())?;
    Ok(())
}

fn post_format_name<C: ThemeContext>(ctx: &mut C) -> Result<Option<String>, ThemeError> {
    Ok(post::get_post_format(ctx)?.map(|f| String::from_utf8_lossy(&f).into_owned()))
}

fn article_open<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let id = post::get_the_id(ctx)?;
    echo(ctx, format!("\n<article id=\"post-{id}\" "));
    post::post_class(ctx)?;
    echo(ctx, ">\n");
    Ok(())
}

/// template-parts/content/content-excerpt.php.
fn content_excerpt<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    article_open(ctx)?;
    echo(ctx, "\n\t");
    let format = post_format_name(ctx)?;
    tags::get_template_part(
        ctx,
        "template-parts/header/excerpt-header",
        format.as_deref(),
        &no_args(),
    )?;
    echo(ctx, "\n\t<div class=\"entry-content\">\n\t\t");
    tags::get_template_part(
        ctx,
        "template-parts/excerpt/excerpt",
        format.as_deref(),
        &no_args(),
    )?;
    echo(
        ctx,
        "\t</div><!-- .entry-content -->\n\n\t<footer class=\"entry-footer default-max-width\">\n\t\t",
    );
    crate::template_tags::entry_meta_footer(ctx)?;
    echo(
        ctx,
        "\t</footer><!-- .entry-footer -->\n</article><!-- #post-${ID} -->\n",
    );
    Ok(())
}

/// template-parts/content/content.php.
fn content<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    article_open(ctx)?;
    echo(ctx, "\t<header class=\"entry-header\">\n\t\t");
    if conditional::is_singular(ctx)? {
        post::the_title(
            ctx,
            b"<h1 class=\"entry-title default-max-width\">",
            b"</h1>",
        )?;
    } else {
        let link = post::get_permalink(ctx)?;
        let link = general::esc_url(ctx, &link)?;
        let before = [
            b"<h2 class=\"entry-title default-max-width\"><a href=\"".as_slice(),
            &link,
            b"\">",
        ]
        .concat();
        post::the_title(ctx, &before, b"</a></h2>")?;
    }
    echo(ctx, "\n\t\t");
    crate::template_tags::post_thumbnail(ctx)?;
    echo(
        ctx,
        "\t</header><!-- .entry-header -->\n\n\t<div class=\"entry-content\">\n\t\t",
    );
    let more = crate::template_tags::continue_reading_text(ctx)?;
    post::the_content(ctx, Some(&more))?;
    post::wp_link_pages(
        ctx,
        &[
            (
                "before",
                Value::String(b"<nav class=\"page-links\" aria-label=\"Page\">".to_vec()),
            ),
            ("after", Value::String(b"</nav>".to_vec())),
            ("pagelink", Value::String(b"Page %".to_vec())),
        ],
    )?;
    echo(
        ctx,
        "\t</div><!-- .entry-content -->\n\n\t<footer class=\"entry-footer default-max-width\">\n\t\t",
    );
    crate::template_tags::entry_meta_footer(ctx)?;
    let id = post::get_the_id(ctx)?;
    echo(
        ctx,
        format!("\t</footer><!-- .entry-footer -->\n</article><!-- #post-{id} -->\n"),
    );
    Ok(())
}

/// template-parts/header/excerpt-header.php.
fn excerpt_header<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    if matches!(
        post::get_post_format(ctx)?.as_deref(),
        Some(b"aside" | b"status")
    ) {
        return Ok(());
    }
    echo(ctx, "\n<header class=\"entry-header\">\n\t");
    let link = post::get_permalink(ctx)?;
    let link = general::esc_url(ctx, &link)?;
    let before = [
        b"<h2 class=\"entry-title default-max-width\"><a href=\"".as_slice(),
        &link,
        b"\">",
    ]
    .concat();
    post::the_title(ctx, &before, b"</a></h2>")?;
    crate::template_tags::post_thumbnail(ctx)?;
    echo(ctx, "</header><!-- .entry-header -->\n");
    Ok(())
}

/// template-parts/excerpt/excerpt.php.
fn excerpt<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    post::the_excerpt(ctx)
}

/// excerpt-aside.php and excerpt-status.php.
fn excerpt_full_content<C: ThemeContext + 'static>(
    ctx: &mut C,
    _: &PhpArray,
) -> Result<(), ThemeError> {
    post::the_content(ctx, None)
}

/// twenty_twenty_one_print_first_instance_of_block( $block_name, $content, $instances ).
fn print_first_instance<C: ThemeContext>(
    ctx: &mut C,
    block_name: &str,
    content: Option<Vec<u8>>,
    instances: usize,
) -> Result<bool, ThemeError> {
    let content = match content.filter(|c| !c.is_empty() && c.as_slice() != b"0") {
        Some(content) => content,
        None => post::get_the_content(ctx, None)?,
    };
    let html = match block_name.strip_suffix('*') {
        Some(prefix) => post::first_blocks(
            ctx,
            &content,
            |name| name.starts_with(prefix.as_bytes()),
            instances,
        )?,
        None => post::first_blocks(
            ctx,
            &content,
            |name| name == block_name.as_bytes(),
            instances,
        )?,
    };
    if html.is_empty() {
        return Ok(false);
    }
    post::echo_the_content_filter(ctx, &html)?;
    Ok(true)
}

fn has_block(name: &str, content: &[u8]) -> bool {
    wprs_feeds_has_block(name.as_bytes(), content)
}

fn wprs_feeds_has_block(name: &[u8], content: &[u8]) -> bool {
    wprs_theme::classic::post::has_block(name, content)
}

fn media_excerpt<C: ThemeContext>(ctx: &mut C, media: &str) -> Result<(), ThemeError> {
    let content = post::get_the_content(ctx, None)?;
    if has_block(media, &content) {
        print_first_instance(ctx, media, Some(content), 1)?;
    } else if has_block("core/embed", &content) {
        print_first_instance(ctx, "core/embed", Some(content), 1)?;
    } else {
        print_first_instance(ctx, "core-embed/*", Some(content), 1)?;
    }
    post::the_excerpt(ctx)
}

/// excerpt-audio.php.
fn excerpt_audio<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    media_excerpt(ctx, "core/audio")
}

/// excerpt-video.php.
fn excerpt_video<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    media_excerpt(ctx, "core/video")
}

/// excerpt-chat.php.
fn excerpt_chat<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let content = post::get_the_content(ctx, None)?;
    if has_block("core/paragraph", &content) {
        let content = post::get_the_content(ctx, None)?;
        print_first_instance(ctx, "core/paragraph", Some(content), 2)?;
        Ok(())
    } else {
        post::the_excerpt(ctx)
    }
}

/// excerpt-gallery.php.
fn excerpt_gallery<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let content = post::get_the_content(ctx, None)?;
    if has_block("core/gallery", &content) {
        let content = post::get_the_content(ctx, None)?;
        print_first_instance(ctx, "core/gallery", Some(content), 1)?;
    }
    post::the_excerpt(ctx)
}

/// excerpt-image.php.
fn excerpt_image<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    if !crate::template_tags::can_show_post_thumbnail(ctx)? {
        let content = post::get_the_content(ctx, None)?;
        if has_block("core/image", &content) {
            let content = post::get_the_content(ctx, None)?;
            print_first_instance(ctx, "core/image", Some(content), 1)?;
        }
    }
    post::the_excerpt(ctx)
}

/// excerpt-link.php.
fn excerpt_link<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let content = post::get_the_content(ctx, None)?;
    if has_block("core/paragraph", &content) {
        let content = post::get_the_content(ctx, None)?;
        print_first_instance(ctx, "core/paragraph", Some(content), 1)?;
        Ok(())
    } else {
        post::the_content(ctx, None)
    }
}

/// excerpt-quote.php.
fn excerpt_quote<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let content = post::get_the_content(ctx, None)?;
    if has_block("core/quote", &content) {
        print_first_instance(ctx, "core/quote", Some(content), 1)?;
        Ok(())
    } else if has_block("core/pullquote", &content) {
        print_first_instance(ctx, "core/pullquote", Some(content), 1)?;
        Ok(())
    } else {
        post::the_excerpt(ctx)
    }
}

/// template-parts/content/content-none.php.
fn content_none<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    echo(
        ctx,
        "\n<section class=\"no-results not-found\">\n\t<header class=\"page-header alignwide\">\n\t\t",
    );
    let search = conditional::is_search(ctx)?;
    if search {
        let query = general::get_search_query(ctx, false)?;
        let query = general::esc_html(ctx, &query)?;
        echo(
            ctx,
            [b"\n\t\t\t<h1 class=\"page-title\">\n\t\t\t\tResults for \"<span class=\"page-description search-term\">".as_slice(), &query, b"</span>\"\t\t\t</h1>\n\n\t\t"].concat(),
        );
    } else {
        echo(
            ctx,
            "\n\t\t\t<h1 class=\"page-title\">Nothing here</h1>\n\n\t\t",
        );
    }
    echo(
        ctx,
        "\t</header><!-- .page-header -->\n\n\t<div class=\"page-content default-max-width\">\n\n\t\t",
    );
    if conditional::is_home(ctx)? && ctx.theme_can("publish_posts", &[])? {
        let raw_url = post::admin_url(ctx, "post-new.php")?;
        let url = general::esc_url(ctx, &raw_url)?;
        echo(
            ctx,
            [
                b"\n\t\t\t<p>Ready to publish your first post? <a href=\"".as_slice(),
                &url,
                b"\">Get started here</a>.</p>\n\t\t",
            ]
            .concat(),
        );
    } else if search {
        echo(
            ctx,
            "\n\t\t\t<p>Sorry, but nothing matched your search terms. Please try again with some different keywords.</p>\n\t\t\t",
        );
        general::get_search_form(ctx, PhpArray::new())?;
    } else {
        echo(
            ctx,
            "\n\t\t\t<p>It seems we can&rsquo;t find what you&rsquo;re looking for. Perhaps searching can help.</p>\n\t\t\t",
        );
        general::get_search_form(ctx, PhpArray::new())?;
    }
    echo(
        ctx,
        "\t</div><!-- .page-content -->\n</section><!-- .no-results -->\n",
    );
    Ok(())
}

fn display_name<C: ThemeContext>(ctx: &mut C) -> Result<String, ThemeError> {
    let display = mods::get_theme_mod(
        ctx,
        "display_excerpt_or_full_post",
        Value::String(b"excerpt".to_vec()),
    )?;
    match display {
        Value::String(s) => Ok(String::from_utf8_lossy(&s).into_owned()),
        Value::Bool(false) | Value::Null => Ok(String::new()),
        _ => unsupported("non-string display_excerpt_or_full_post theme mod"),
    }
}

/// search.php.
fn search<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    tags::get_header(ctx, None, &no_args())?;
    if post::have_posts(ctx)? {
        let query = general::get_search_query(ctx, false)?;
        let query = general::esc_html(ctx, &query)?;
        let found = conditional::main_query(ctx)?.found_posts;
        let count = if found == 1 {
            format!("We found {found} result for your search.")
        } else {
            format!("We found {found} results for your search.")
        };
        let count = general::esc_html(ctx, count.as_bytes())?;
        echo(
            ctx,
            [
                b"\t<header class=\"page-header alignwide\">\n\t\t<h1 class=\"page-title\">\n\t\t\tResults for \"<span class=\"page-description search-term\">".as_slice(),
                &query,
                b"</span>\"\t\t</h1>\n\t</header><!-- .page-header -->\n\n\t<div class=\"search-result-count default-max-width\">\n\t\t",
                &count,
                b"\t</div><!-- .search-result-count -->\n\t",
            ]
            .concat(),
        );
        post::each_post(ctx, |ctx| {
            let format = post_format_name(ctx)?;
            tags::get_template_part(
                ctx,
                "template-parts/content/content-excerpt",
                format.as_deref(),
                &no_args(),
            )?;
            Ok(())
        })?;
        crate::template_tags::the_posts_navigation(ctx)?;
    } else {
        tags::get_template_part(ctx, "template-parts/content/content-none", None, &no_args())?;
    }
    tags::get_footer(ctx, None, &no_args())?;
    Ok(())
}

/// archive.php.
fn archive<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    tags::get_header(ctx, None, &no_args())?;
    let description = general::get_the_archive_description(ctx)?;
    echo(ctx, "\n");
    if post::have_posts(ctx)? {
        echo(ctx, "\n\t<header class=\"page-header alignwide\">\n\t\t");
        general::the_archive_title(ctx, b"<h1 class=\"page-title\">", b"</h1>")?;
        echo(ctx, "\t\t");
        if !description.is_empty() && description != b"0" {
            let html = general::wpautop(&description)?;
            let html = general::wp_kses_post(ctx, &html)?;
            echo(
                ctx,
                [
                    b"\t\t\t<div class=\"archive-description\">".as_slice(),
                    &html,
                    b"</div>\n\t\t",
                ]
                .concat(),
            );
        }
        echo(ctx, "\t</header><!-- .page-header -->\n\n\t");
        post::each_post(ctx, |ctx| {
            let name = display_name(ctx)?;
            tags::get_template_part(
                ctx,
                "template-parts/content/content",
                Some(&name),
                &no_args(),
            )?;
            Ok(())
        })?;
        echo(ctx, "\n\t");
        crate::template_tags::the_posts_navigation(ctx)?;
        echo(ctx, "\n");
    } else {
        echo(ctx, "\t");
        tags::get_template_part(ctx, "template-parts/content/content-none", None, &no_args())?;
    }
    echo(ctx, "\n");
    tags::get_footer(ctx, None, &no_args())?;
    Ok(())
}

/// single.php.
fn single<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    tags::get_header(ctx, None, &no_args())?;
    echo(ctx, "\n");
    post::each_post(ctx, |ctx| {
        tags::get_template_part(
            ctx,
            "template-parts/content/content-single",
            None,
            &no_args(),
        )?;
        if conditional::is_attachment(ctx)? {
            return unsupported("attachment parent post navigation");
        }
        if comment_template::comments_open(ctx)?
            || comment_template::get_comments_number(ctx)?.to_bool()
        {
            comment_template::comments_template(ctx)?;
        }
        if general::is_rtl(ctx)? {
            return unsupported("right-to-left post navigation");
        }
        let next_icon = crate::icons::get_icon_svg(ctx, "ui", "arrow_right", 24)?;
        let prev_icon = crate::icons::get_icon_svg(ctx, "ui", "arrow_left", 24)?;
        let next = [
            b"<p class=\"meta-nav\">Next post".as_slice(),
            &next_icon,
            b"</p><p class=\"post-title\">%title</p>",
        ]
        .concat();
        let prev = [
            b"<p class=\"meta-nav\">".as_slice(),
            &prev_icon,
            b"Previous post</p><p class=\"post-title\">%title</p>",
        ]
        .concat();
        post::the_post_navigation(ctx, &prev, &next)?;
        Ok(())
    })?;
    echo(ctx, "\n");
    tags::get_footer(ctx, None, &no_args())?;
    Ok(())
}

/// page.php.
fn page<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    tags::get_header(ctx, None, &no_args())?;
    echo(ctx, "\n");
    post::each_post(ctx, |ctx| {
        tags::get_template_part(ctx, "template-parts/content/content-page", None, &no_args())?;
        if comment_template::comments_open(ctx)?
            || comment_template::get_comments_number(ctx)?.to_bool()
        {
            comment_template::comments_template(ctx)?;
        }
        Ok(())
    })?;
    tags::get_footer(ctx, None, &no_args())?;
    Ok(())
}

fn link_pages<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    post::wp_link_pages(
        ctx,
        &[
            (
                "before",
                Value::String(b"<nav class=\"page-links\" aria-label=\"Page\">".to_vec()),
            ),
            ("after", Value::String(b"</nav>".to_vec())),
            ("pagelink", Value::String(b"Page %".to_vec())),
        ],
    )
}

/// template-parts/content/content-single.php.
fn content_single<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    article_open(ctx)?;
    echo(ctx, "\n\t<header class=\"entry-header alignwide\">\n\t\t");
    post::the_title(ctx, b"<h1 class=\"entry-title\">", b"</h1>")?;
    echo(ctx, "\t\t");
    crate::template_tags::post_thumbnail(ctx)?;
    echo(
        ctx,
        "\t</header><!-- .entry-header -->\n\n\t<div class=\"entry-content\">\n\t\t",
    );
    post::the_content(ctx, None)?;
    link_pages(ctx)?;
    echo(
        ctx,
        "\t</div><!-- .entry-content -->\n\n\t<footer class=\"entry-footer default-max-width\">\n\t\t",
    );
    crate::template_tags::entry_meta_footer(ctx)?;
    echo(ctx, "\t</footer><!-- .entry-footer -->\n\n\t");
    // is_singular( 'attachment' ).
    if !(conditional::is_singular(ctx)? && post::get_post_type(ctx)? == b"attachment") {
        echo(ctx, "\t\t");
        tags::get_template_part(ctx, "template-parts/post/author-bio", None, &no_args())?;
        echo(ctx, "\t");
    }
    let id = post::get_the_id(ctx)?;
    echo(ctx, format!("\n</article><!-- #post-{id} -->\n"));
    Ok(())
}

/// template-parts/content/content-page.php.
fn content_page<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    article_open(ctx)?;
    echo(ctx, "\n\t");
    if !conditional::is_front_page(ctx)? {
        echo(ctx, "\t<header class=\"entry-header alignwide\">\n\t\t\t");
        tags::get_template_part(ctx, "template-parts/header/entry-header", None, &no_args())?;
        echo(ctx, "\t\t\t");
        crate::template_tags::post_thumbnail(ctx)?;
        echo(ctx, "\t\t</header><!-- .entry-header -->\n\t");
    } else if post::has_post_thumbnail(ctx)? {
        echo(ctx, "\t<header class=\"entry-header alignwide\">\n\t\t\t");
        crate::template_tags::post_thumbnail(ctx)?;
        echo(ctx, "\t\t</header><!-- .entry-header -->\n\t");
    }
    echo(ctx, "\n\t<div class=\"entry-content\">\n\t\t");
    post::the_content(ctx, None)?;
    link_pages(ctx)?;
    echo(ctx, "\t</div><!-- .entry-content -->\n\n\t");
    if post::get_edit_post_link(ctx)?.is_some() {
        echo(
            ctx,
            "\t<footer class=\"entry-footer default-max-width\">\n\t\t\t",
        );
        crate::template_tags::edit_link(ctx, "</span>")?;
        echo(ctx, "\t\t</footer><!-- .entry-footer -->\n\t");
    }
    let id = post::get_the_id(ctx)?;
    echo(ctx, format!("</article><!-- #post-{id} -->\n"));
    Ok(())
}

/// template-parts/header/entry-header.php.
fn entry_header<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    post::the_title(ctx, b"<h1 class=\"entry-title\">", b"</h1>")
}

/// template-parts/post/author-bio.php.
fn author_bio<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let author = post::author_id(ctx)?;
    let description = general::get_the_author_meta(ctx, author, "description")?;
    let post_type = post::get_post_type(ctx)?;
    // (bool) get_the_author_meta( 'description' ) && post_type_supports( ..., 'author' ).
    if description.is_empty()
        || description == b"0"
        || !matches!(post_type.as_slice(), b"post" | b"page")
    {
        return Ok(());
    }
    let avatars = wprs_options::get(ctx, "show_avatars", None)?.to_bool();
    echo(
        ctx,
        [
            b"\t<div class=\"author-bio ".as_slice(),
            if avatars {
                b"show-avatars".as_slice()
            } else {
                b""
            },
            b"\">\n\t\t",
        ]
        .concat(),
    );
    let avatar = general::get_avatar_for_user(ctx, author, 85)?;
    echo(ctx, avatar);
    let name = general::get_the_author(ctx, author)?;
    let name_html = general::esc_html(ctx, b"By ")?;
    echo(
        ctx,
        [
            b"\t\t<div class=\"author-bio-content\">\n\t\t\t<h2 class=\"author-title\">\n\t\t\t"
                .as_slice(),
            &name_html,
            &name,
            b"\t\t\t</h2><!-- .author-title -->\n\t\t\t<p class=\"author-description\"> ",
            &description,
            b"</p><!-- .author-description -->\n\t\t\t",
        ]
        .concat(),
    );
    let url = general::get_author_posts_url(ctx, author)?;
    let url = general::esc_url(ctx, &url)?;
    let view_all = general::esc_html(ctx, b"View all of %s's posts.")?;
    let view_all = wprs_theme_content_replace(&view_all, b"%s", &name);
    echo(
        ctx,
        [
            b"<a class=\"author-link\" href=\"".as_slice(),
            &url,
            b"\" rel=\"author\">",
            &view_all,
            b"</a>\t\t</div><!-- .author-bio-content -->\n\t</div><!-- .author-bio -->\n\t",
        ]
        .concat(),
    );
    Ok(())
}

/// comments.php.
fn comments<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    let row = post::the_post_row(ctx)?;
    if post::post_password_required(ctx, &row) {
        return Ok(());
    }
    let count = comment_template::get_comments_number(ctx)?;
    let avatars = wprs_options::get(ctx, "show_avatars", None)?.to_bool();
    echo(
        ctx,
        [
            b"\n<div id=\"comments\" class=\"comments-area default-max-width ".as_slice(),
            if avatars {
                b"show-avatars".as_slice()
            } else {
                b""
            },
            b"\">\n\n\t",
        ]
        .concat(),
    );
    if comment_template::have_comments(ctx) {
        echo(ctx, "\t<h2 class=\"comments-title\">\n\t\t\t");
        // '1' === $count: only the string "1".
        if count == Value::String(b"1".to_vec()) {
            echo(ctx, "\t\t\t\t1 comment\t\t\t\t\t");
        } else {
            let n = count.to_int();
            if n >= 1000 {
                return unsupported("number_format_i18n comment counts");
            }
            let text = if n == 1 {
                format!("{n} comment")
            } else {
                format!("{n} comments")
            };
            let text = general::esc_html(ctx, text.as_bytes())?;
            echo(ctx, [b"\t\t\t\t".as_slice(), &text, b"\t\t\t"].concat());
        }
        echo(
            ctx,
            "\t\t</h2><!-- .comments-title -->\n\n\t\t<ol class=\"comment-list\">\n\t\t\t",
        );
        comment_template::wp_list_comments(ctx, 60, true)?;
        echo(ctx, "\t\t</ol><!-- .comment-list -->\n\n\t\t");
        let left = crate::icons::get_icon_svg(ctx, "ui", "arrow_left", 24)?;
        let right = crate::icons::get_icon_svg(ctx, "ui", "arrow_right", 24)?;
        if general::is_rtl(ctx)? {
            return unsupported("right-to-left comment navigation");
        }
        let prev = [
            left.as_slice(),
            b" <span class=\"nav-prev-text\">Older comments</span>",
        ]
        .concat();
        let next = [
            b"<span class=\"nav-next-text\">Newer comments</span> ".as_slice(),
            &right,
        ]
        .concat();
        comment_template::the_comments_pagination(ctx, 0, &prev, &next, b"Page ")?;
        echo(ctx, "\n\t\t");
        if !comment_template::comments_open(ctx)? {
            echo(
                ctx,
                "\t\t\t<p class=\"no-comments\">Comments are closed.</p>\n\t\t",
            );
        }
        echo(ctx, "\t");
    }
    echo(ctx, "\n\t");
    let mut args = PhpArray::new();
    for (name, value) in [
        ("title_reply", "Leave a comment"),
        (
            "title_reply_before",
            "<h2 id=\"reply-title\" class=\"comment-reply-title\">",
        ),
        ("title_reply_after", "</h2>"),
    ] {
        args.insert(
            Key::from_bytes(name.as_bytes().to_vec()),
            Value::String(value.as_bytes().to_vec()),
        );
    }
    comment_template::comment_form(ctx, args)?;
    echo(ctx, "\n</div><!-- #comments -->\n");
    Ok(())
}

/// image.php.
fn image<C: ThemeContext + 'static>(ctx: &mut C, _: &PhpArray) -> Result<(), ThemeError> {
    tags::get_header(ctx, None, &no_args())?;
    echo(ctx, "\n");
    post::each_post(ctx, |ctx| {
        let id = post::get_the_id(ctx)?;
        echo(ctx, format!("\t<article id=\"post-{id}\" "));
        post::post_class(ctx)?;
        echo(
            ctx,
            ">\n\t\t<header class=\"entry-header alignwide\">\n\t\t\t",
        );
        post::the_title(ctx, b"<h1 class=\"entry-title\">", b"</h1>")?;
        echo(
            ctx,
            "\t\t</header><!-- .entry-header -->\n\n\t\t<div class=\"entry-content\">\n\t\t\t<figure class=\"wp-block-image\">\n\t\t\t\t",
        );
        let size = wprs_hooks::apply_filters(
            ctx,
            "twenty_twenty_one_attachment_size",
            Value::String(b"full".to_vec()),
            &[],
        );
        wprs_theme::classic::take_hook_error(ctx)?;
        let Value::String(size) = size else {
            return unsupported("non-string twenty_twenty_one_attachment_size results");
        };
        let image = post::wp_get_attachment_image(ctx, id, &size)?;
        echo(ctx, image);
        echo(ctx, "\n\t\t\t\t");
        if let Some(caption) = post::wp_get_attachment_caption(ctx, id)?
            && !caption.is_empty()
            && caption != b"0"
        {
            let caption = general::wp_kses_post(ctx, &caption)?;
            echo(
                ctx,
                [
                    b"\t\t\t\t\t<figcaption class=\"wp-caption-text\">".as_slice(),
                    &caption,
                    b"</figcaption>\n\t\t\t\t",
                ]
                .concat(),
            );
        }
        echo(ctx, "\t\t\t</figure><!-- .wp-block-image -->\n\n\t\t\t");
        post::the_content(ctx, None)?;
        link_pages(ctx)?;
        echo(
            ctx,
            "\t\t</div><!-- .entry-content -->\n\n\t\t<footer class=\"entry-footer default-max-width\">\n\t\t\t",
        );
        let row = post::the_post_row(ctx)?;
        let parent = wprs_php::Value::String(field(&row, "post_parent")).to_int();
        if parent != 0 {
            let Some(parent_post) = post::get_post(ctx, parent)? else {
                return unsupported("attachments whose parent is missing");
            };
            let link = post::get_permalink_of(ctx, &parent_post)?;
            let link = general::esc_url(ctx, &link)?;
            let title = post::get_the_title_of(ctx, &parent_post)?;
            let title = general::esc_html(ctx, &title)?;
            echo(
                ctx,
                [
                    b"<span class=\"posted-on\">Published in <a href=\"".as_slice(),
                    &link,
                    b"\">",
                    &title,
                    b"</a></span>",
                ]
                .concat(),
            );
        } else {
            crate::template_tags::edit_link(ctx, "</span>")?;
        }
        if let Some((width, height)) = post::attachment_dimensions(ctx, id)? {
            let url = post::wp_get_attachment_url(ctx, id)?.unwrap_or_default();
            let url = general::esc_url(ctx, &url)?;
            echo(
                ctx,
                [
                    b"<span class=\"full-size-link\"><span class=\"screen-reader-text\">Full size</span><a href=\"".as_slice(),
                    &url,
                    format!("\">{width} &times; {height}</a></span>").as_bytes(),
                ]
                .concat(),
            );
        }
        if parent != 0 {
            crate::template_tags::edit_link(ctx, "</span><br>")?;
        }
        echo(
            ctx,
            format!("\t\t</footer><!-- .entry-footer -->\n\t</article><!-- #post-{id} -->\n\t"),
        );
        if comment_template::comments_open(ctx)?
            || comment_template::get_comments_number(ctx)?.to_bool()
        {
            comment_template::comments_template(ctx)?;
        }
        Ok(())
    })?;
    echo(ctx, "\n");
    tags::get_footer(ctx, None, &no_args())?;
    Ok(())
}

fn field(row: &wprs_theme::Row, name: &str) -> Vec<u8> {
    wprs_theme::classic::post::field(row, name)
}

fn wprs_theme_content_replace(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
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
