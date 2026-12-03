//! inc/template-tags.php and the template helpers of
//! inc/template-functions.php.
use crate::icons::get_icon_svg;
use wprs_php::Value;
use wprs_theme::classic::{conditional, echo, general, post};
use wprs_theme::{ThemeContext, ThemeError};

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// twenty_twenty_one_continue_reading_text().
pub fn continue_reading_text<C: ThemeContext>(ctx: &mut C) -> Result<Vec<u8>, ThemeError> {
    // the_title( '<span class="screen-reader-text">', '</span>', false ).
    let title = post::get_the_title(ctx)?;
    let title = if title.is_empty() {
        Vec::new()
    } else {
        [
            b"<span class=\"screen-reader-text\">".as_slice(),
            &title,
            b"</span>",
        ]
        .concat()
    };
    Ok([b"Continue reading ".as_slice(), &title].concat())
}

/// twenty_twenty_one_can_show_post_thumbnail().
pub fn can_show_post_thumbnail<C: ThemeContext>(ctx: &mut C) -> Result<bool, ThemeError> {
    let row = post::the_post_row(ctx)?;
    let required = post::post_password_required(ctx, &row);
    let show = !required && !conditional::is_attachment(ctx)? && post::has_post_thumbnail(ctx)?;
    let filtered = wprs_hooks::apply_filters(
        ctx,
        "twenty_twenty_one_can_show_post_thumbnail",
        Value::Bool(show),
        &[],
    );
    wprs_theme::classic::take_hook_error(ctx)?;
    Ok(filtered.to_bool())
}

/// twenty_twenty_one_posted_on().
pub fn posted_on<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let w3c = post::get_the_date(ctx, "Y-m-d\\TH:i:sP")?;
    let w3c = general::esc_attr(ctx, &w3c)?;
    let date = post::get_the_date(ctx, "")?;
    let date = general::esc_html(ctx, &date)?;
    echo(
        ctx,
        [
            b"<span class=\"posted-on\">Published <time class=\"entry-date published updated\" datetime=\"".as_slice(),
            &w3c,
            b"\">",
            &date,
            b"</time></span>",
        ]
        .concat(),
    );
    Ok(())
}

/// twenty_twenty_one_posted_by().
pub fn posted_by<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let author = post::author_id(ctx)?;
    let description = general::get_the_author_meta(ctx, author, "description")?;
    let post_type = post::get_post_type(ctx)?;
    // post_type_supports( $type, 'author' ): posts and pages.
    if !description.is_empty() || !matches!(post_type.as_slice(), b"post" | b"page") {
        return Ok(());
    }
    let url = general::get_author_posts_url(ctx, author)?;
    let url = general::esc_url(ctx, &url)?;
    let name = general::get_the_author(ctx, author)?;
    let name = general::esc_html(ctx, &name)?;
    echo(
        ctx,
        [
            b"<span class=\"byline\">By <a href=\"".as_slice(),
            &url,
            b"\" rel=\"author\">",
            &name,
            b"</a></span>",
        ]
        .concat(),
    );
    Ok(())
}

fn taxonomies<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if !(post::has_term(ctx, "category")? || post::has_term(ctx, "post_tag")?) {
        return Ok(());
    }
    echo(ctx, "<div class=\"post-taxonomies\">");
    // wp_get_list_item_separator(): ', ' for en_US.
    let categories = post::get_the_category_list(ctx, b", ")?;
    if !categories.is_empty() {
        echo(
            ctx,
            [
                b"<span class=\"cat-links\">Categorized as ".as_slice(),
                &categories,
                b" </span>",
            ]
            .concat(),
        );
    }
    if let Some(tags) = post::get_the_tag_list(ctx, b"", b", ", b"")?
        && !tags.is_empty()
    {
        echo(
            ctx,
            [
                b"<span class=\"tags-links\">Tagged ".as_slice(),
                &tags,
                b"</span>",
            ]
            .concat(),
        );
    }
    echo(ctx, "</div>");
    Ok(())
}

/// twenty_twenty_one_entry_meta_footer().
pub fn entry_meta_footer<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if post::get_post_type(ctx)? != b"post" {
        return Ok(());
    }
    if !conditional::is_single(ctx)? {
        if post::is_sticky(ctx)? {
            echo(ctx, "<p>Featured post</p>");
        }
        let format = post::get_post_format(ctx)?;
        if matches!(format.as_deref(), Some(b"aside" | b"status")) {
            let link = post::get_permalink(ctx)?;
            let link = general::esc_url(ctx, &link)?;
            let text = continue_reading_text(ctx)?;
            echo(
                ctx,
                [
                    b"<p><a href=\"".as_slice(),
                    &link,
                    b"\">",
                    &text,
                    b"</a></p>",
                ]
                .concat(),
            );
        }
        posted_on(ctx)?;
        edit_link(ctx, "</span><br>")?;
        taxonomies(ctx)
    } else {
        echo(ctx, "<div class=\"posted-by\">");
        posted_on(ctx)?;
        posted_by(ctx)?;
        edit_link(ctx, "</span>")?;
        echo(ctx, "</div>");
        taxonomies(ctx)
    }
}

/// twenty_twenty_one_post_thumbnail().
pub fn post_thumbnail<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    if !can_show_post_thumbnail(ctx)? {
        return Ok(());
    }
    let caption = |ctx: &mut C| -> Result<(), ThemeError> {
        let id = post::get_post_thumbnail_id(ctx)?;
        if let Some(caption) = post::wp_get_attachment_caption(ctx, id)?
            && !caption.is_empty()
            && caption != b"0"
        {
            let caption = general::wp_kses_post(ctx, &caption)?;
            echo(
                ctx,
                [
                    b"\n\t\t\t\t\t<figcaption class=\"wp-caption-text\">".as_slice(),
                    &caption,
                    b"</figcaption>\n\t\t\t\t",
                ]
                .concat(),
            );
        }
        Ok(())
    };
    if conditional::is_singular(ctx)? {
        echo(
            ctx,
            "\n\n\t\t\n\t\t\t<figure class=\"post-thumbnail\">\n\t\t\t\t",
        );
        post::the_post_thumbnail(
            ctx,
            b"post-thumbnail",
            &[(b"loading".to_vec(), Value::Bool(false))],
        )?;
        echo(ctx, "\t\t\t\t");
        caption(ctx)?;
        echo(ctx, "\t\t\t</figure><!-- .post-thumbnail -->\n\n\t\t");
    } else {
        echo(
            ctx,
            "\n\n\t\t\n\t\t\t<figure class=\"post-thumbnail\">\n\t\t\t\t<a class=\"post-thumbnail-inner alignwide\" href=\"",
        );
        post::the_permalink(ctx)?;
        echo(ctx, "\" aria-hidden=\"true\" tabindex=\"-1\">\n\t\t\t\t\t");
        post::the_post_thumbnail(ctx, b"post-thumbnail", &[])?;
        echo(ctx, "\t\t\t\t</a>\n\t\t\t\t");
        caption(ctx)?;
        echo(ctx, "\t\t\t</figure><!-- .post-thumbnail -->\n\n\t\t");
    }
    Ok(())
}

/// twenty_twenty_one_the_posts_navigation().
pub fn the_posts_navigation<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    let order = match post::get_query_var(ctx, "order")? {
        Some(Value::String(s)) if !s.is_empty() => s,
        Some(Value::String(_)) | None => b"DESC".to_vec(),
        Some(_) => return unsupported("non-string order query var"),
    };
    let newer: &[u8] = b"Newer <span class=\"nav-short\">posts</span>";
    let older: &[u8] = b"Older <span class=\"nav-short\">posts</span>";
    let desc = order == b"DESC";
    if general::is_rtl(ctx)? {
        return unsupported("right-to-left posts navigation");
    }
    let left = get_icon_svg(ctx, "ui", "arrow_left", 24)?;
    let right = get_icon_svg(ctx, "ui", "arrow_right", 24)?;
    // wp_kses() with span/class leaves these strings unchanged.
    let prev = [
        left.as_slice(),
        b" <span class=\"nav-prev-text\">",
        if desc { newer } else { older },
        b"</span>",
    ]
    .concat();
    let next = [
        b"<span class=\"nav-next-text\">".as_slice(),
        if desc { older } else { newer },
        b"</span> ",
        &right,
    ]
    .concat();
    post::the_posts_pagination(ctx, 0, &prev, &next, b"Page ")
}

/// twenty_twenty_one_continue_reading_link_excerpt() (`excerpt_more`).
pub fn continue_reading_link_excerpt<C: ThemeContext>(
    ctx: &mut C,
    _: &[Value],
) -> Result<Value, ThemeError> {
    let link = post::get_permalink(ctx)?;
    let link = general::esc_url(ctx, &link)?;
    let text = continue_reading_text(ctx)?;
    Ok(Value::String(
        [
            b"&hellip; <a class=\"more-link\" href=\"".as_slice(),
            &link,
            b"\">",
            &text,
            b"</a>",
        ]
        .concat(),
    ))
}

/// twenty_twenty_one_continue_reading_link() (`the_content_more_link`).
pub fn continue_reading_link<C: ThemeContext>(
    ctx: &mut C,
    _: &[Value],
) -> Result<Value, ThemeError> {
    let link = post::get_permalink(ctx)?;
    let link = general::esc_url(ctx, &link)?;
    let id = post::get_the_id(ctx)?;
    let id = general::esc_attr(ctx, id.to_string().as_bytes())?;
    let text = continue_reading_text(ctx)?;
    Ok(Value::String(
        [
            b"<div class=\"more-link-container\"><a class=\"more-link\" href=\"".as_slice(),
            &link,
            b"#more-",
            &id,
            b"\">",
            &text,
            b"</a></div>",
        ]
        .concat(),
    ))
}

/// twenty_twenty_one_get_attachment_image_attributes().
pub fn attachment_image_attributes<C: ThemeContext>(
    ctx: &mut C,
    args: &[Value],
) -> Result<Value, ThemeError> {
    // is_admin(): the attributes are left alone.
    if ctx.is_admin() {
        return Ok(args.first().cloned().unwrap_or(Value::Null));
    }
    let Some(Value::Array(attr)) = args.first() else {
        return unsupported("non-array image attributes");
    };
    let mut attr = attr.clone();
    let key = |name: &str| wprs_php::Key::from_bytes(name.as_bytes().to_vec());
    if let Some(Value::String(class)) = attr.get(&key("class"))
        && class.windows(11).any(|w| w == b"custom-logo")
    {
        return Ok(Value::Array(attr));
    }
    // $size is a string for every call the ported templates make; the
    // dimensions come from the attachment metadata.
    let id = match args.get(1) {
        Some(Value::Object { properties, .. }) => {
            properties.get(&key("ID")).map_or(0, Value::to_int)
        }
        _ => 0,
    };
    if matches!(args.get(2), Some(Value::Array(_))) {
        return unsupported("array image sizes in Twenty Twenty-One image attributes");
    }
    if id == 0 {
        return Ok(Value::Array(attr));
    }
    let meta = wprs_theme::attachment::wp_get_attachment_metadata(ctx, id)?;
    let (width, height) = match &meta {
        Some(meta) => (
            meta.get(&key("width")).map(Value::to_int),
            meta.get(&key("height")).map(Value::to_int),
        ),
        None => (None, None),
    };
    if let (Some(width), Some(height)) = (width, height)
        && width != 0
        && height != 0
    {
        let style = match attr.get(&key("style")) {
            Some(Value::String(s)) => s.clone(),
            _ => Vec::new(),
        };
        let ratio = general::php_round(100.0 * height as f64 / width as f64, 2);
        let style = [
            format!("width:100%;height:{ratio}%;max-width:{width}px;").as_bytes(),
            &style,
        ]
        .concat();
        attr.insert(key("style"), Value::String(style));
    }
    Ok(Value::Array(attr))
}

/// edit_post_link( sprintf( esc_html__( 'Edit %s' ), '<span
/// class="screen-reader-text">' . get_the_title() . '</span>' ),
/// '<span class="edit-link">', $after ), as the theme's templates call it.
pub(crate) fn edit_link<C: ThemeContext>(ctx: &mut C, after: &str) -> Result<(), ThemeError> {
    let title = post::get_the_title(ctx)?;
    let text = [
        b"Edit <span class=\"screen-reader-text\">".as_slice(),
        &title,
        b"</span>",
    ]
    .concat();
    post::edit_post_link(ctx, &text, b"<span class=\"edit-link\">", after.as_bytes())
}
