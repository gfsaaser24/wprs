//! blocks/latest-posts.php::render_block_core_latest_posts.
//!
use crate::blocks::{escape_html, escaped, wrapper};
use crate::{ThemeContext, ThemeError};
use std::sync::Arc;
use wprs_blocks::{Block, registry};
use wprs_feeds::content;
use wprs_hooks::{Callback, apply_filters};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{Row, wp_query::post_id};

const LENGTH_CALLBACK: &str = "block_core_latest_posts_get_excerpt_length";

fn unsupported<T>(part: &str) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// WP_Block's `$attributes`: the parsed attributes over block.json defaults.
fn attributes(block: &Block) -> PhpArray {
    let mut attrs = registry::get_registered(b"core/latest-posts")
        .map(|t| t.attribute_defaults.clone())
        .unwrap_or_default();
    if let Value::Array(given) = &block.attrs {
        for (name, value) in given.iter() {
            attrs.insert(name.clone(), value.clone());
        }
    }
    attrs
}

/// `isset( $attributes[...] ) && $attributes[...]`.
fn truthy(attrs: &PhpArray, path: &[&str]) -> bool {
    registry::array_get(attrs, path).is_some_and(|v| !matches!(v, Value::Null) && v.to_bool())
}

fn is_set(attrs: &PhpArray, path: &[&str]) -> bool {
    registry::array_get(attrs, path).is_some_and(|v| !matches!(v, Value::Null))
}

fn get(attrs: &PhpArray, name: &str) -> Value {
    attrs.get(&key(name)).cloned().unwrap_or(Value::Null)
}

fn require_unhooked<C: ThemeContext>(ctx: &mut C, hook: &str) -> Result<(), ThemeError> {
    if ctx.hooks().has(hook, None, None).to_bool() {
        return unsupported(&format!("{hook} callbacks"));
    }
    Ok(())
}

/// PHP string conversion for the scalar values used in class names.
fn strval(value: &Value) -> Vec<u8> {
    match value {
        Value::String(s) => s.clone(),
        Value::Int(i) => i.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => {
            (*f as i64).to_string().into_bytes()
        }
        _ => Vec::new(),
    }
}

/// get_post_thumbnail_id() for a post or page, through `post_thumbnail_id`.
fn post_thumbnail_id<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<i64, ThemeError> {
    let id = post_id(post);
    let thumbnail = wprs_query::cache::get_meta_single(
        ctx,
        wprs_query::cache::MetaGroup::Post,
        id,
        b"_thumbnail_id",
    )?
    .map_or(0, |v| Value::String(v).to_int());
    Ok(apply_filters(
        ctx,
        "post_thumbnail_id",
        Value::Int(thumbnail),
        &[content::post_value(post)],
    )
    .to_int())
}

/// post-thumbnail-template.php::has_post_thumbnail for a post or page.
fn has_post_thumbnail<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<bool, ThemeError> {
    let id = post_id(post);
    let thumbnail = post_thumbnail_id(ctx, post)?;
    Ok(apply_filters(
        ctx,
        "has_post_thumbnail",
        Value::Bool(thumbnail != 0),
        &[Value::Int(id), Value::Int(thumbnail)],
    )
    .to_bool())
}

/// sprintf( '%s', $value ) for the size attributes; floats stay refused.
fn sprintf_s(value: &Value) -> Result<Vec<u8>, ThemeError> {
    match value {
        Value::Float(f) if f.fract() != 0.0 || f.abs() >= 1e15 => {
            unsupported("float latest-posts image sizes")
        }
        Value::Array(_) | Value::Object { .. } => {
            unsupported("non-scalar latest-posts image sizes")
        }
        other => Ok(strval(other)),
    }
}

/// The featured image `<div>` of one list item.
fn featured_image<C: ThemeContext>(
    ctx: &mut C,
    attrs: &PhpArray,
    post: &Row,
    post_link: &[u8],
    title: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let mut style = Vec::new();
    if is_set(attrs, &["featuredImageSizeWidth"]) {
        style.extend(b"max-width:");
        style.extend(sprintf_s(&get(attrs, "featuredImageSizeWidth"))?);
        style.extend(b"px;");
    }
    if is_set(attrs, &["featuredImageSizeHeight"]) {
        style.extend(b"max-height:");
        style.extend(sprintf_s(&get(attrs, "featuredImageSizeHeight"))?);
        style.extend(b"px;");
    }
    let mut classes = b"wp-block-latest-posts__featured-image".to_vec();
    if is_set(attrs, &["featuredImageAlign"]) {
        classes.extend(b" align");
        classes.extend(sprintf_s(&get(attrs, "featuredImageAlign"))?);
    }
    // get_the_post_thumbnail( null, $size, array( 'style' => esc_attr( $style ) ) ).
    let size = match get(attrs, "featuredImageSizeSlug") {
        Value::String(s) => s,
        _ => return unsupported("non-string latest-posts featuredImageSizeSlug"),
    };
    let style = content::esc_attr(ctx, &style)?;
    let thumbnail = post_thumbnail_id(ctx, post)?;
    let mut image = crate::attachment::get_the_post_thumbnail(
        ctx,
        thumbnail,
        &size,
        &[(b"style".to_vec(), style)],
    )?;
    if truthy(attrs, &["addLinkToFeaturedImage"]) {
        image = [
            b"<a href=\"".as_slice(),
            &content::esc_url(ctx, post_link)?,
            b"\" aria-label=\"",
            &content::esc_attr(ctx, title)?,
            b"\">",
            &image,
            b"</a>",
        ]
        .concat();
    }
    Ok([
        b"<div class=\"".as_slice(),
        &content::esc_attr(ctx, &classes)?,
        b"\">",
        &image,
        b"</div>",
    ]
    .concat())
}

/// get_the_date( $format ) for the current post (date_format when empty).
fn get_the_date<C: ThemeContext>(
    ctx: &mut C,
    post: &Row,
    format: &str,
) -> Result<Vec<u8>, ThemeError> {
    let date = crate::date::post_datetime(ctx, &content::field(post, "post_date"))?;
    let pattern = if format.is_empty() {
        crate::date::date_format(ctx)?
    } else {
        format.to_string()
    };
    Ok(crate::date::format(ctx, &date, &pattern)?.into_bytes())
}

/// get_the_author_meta( 'display_name' ) for the post's `$authordata`.
fn author_display_name<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    let author = Value::String(content::field(post, "post_author")).to_int();
    let found = if author > 0 {
        wprs_query::cache::get_user_field(ctx, author, "display_name")?
    } else {
        None
    };
    let (user_id, name) = match found {
        Some(name) => (author, name),
        None => (0, Vec::new()),
    };
    match apply_filters(
        ctx,
        "get_the_author_display_name",
        Value::String(name),
        &[Value::Int(user_id), Value::Bool(false)],
    ) {
        Value::String(s) => Ok(s),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported("author display name coercion"),
    }
}

fn query_args(attrs: &PhpArray) -> PhpArray {
    let mut args = PhpArray::new();
    args.insert(key("posts_per_page"), get(attrs, "postsToShow"));
    args.insert(key("post_status"), Value::String(b"publish".to_vec()));
    args.insert(key("order"), get(attrs, "order"));
    args.insert(key("orderby"), get(attrs, "orderBy"));
    args.insert(key("ignore_sticky_posts"), Value::Bool(true));
    args.insert(key("no_found_rows"), Value::Bool(true));
    if let Some(Value::Array(categories)) = attrs.get(&key("categories"))
        && !categories.is_empty()
    {
        // array_column( $attributes['categories'], 'id' ).
        let mut ids = PhpArray::new();
        let mut index = 0;
        for (_, row) in categories.iter() {
            if let Value::Array(row) = row
                && let Some(id) = row.get(&key("id"))
            {
                ids.insert(Key::Int(index), id.clone());
                index += 1;
            }
        }
        args.insert(key("category__in"), Value::Array(ids));
    }
    if is_set(attrs, &["selectedAuthor"]) {
        args.insert(key("author"), get(attrs, "selectedAuthor"));
    }
    args
}

pub fn render<C: ThemeContext>(ctx: &mut C, block: &Block) -> Result<Vec<u8>, ThemeError> {
    let mut attrs = attributes(block);
    // block_core_latest_posts_migrate_categories (on render_block_data) migrates
    // non-empty string categories to `array( array( 'id' => absint( ... ) ) )`.
    // Empty strings ("", "0") are left untouched and ignored by `! empty()`.
    if let Some(Value::String(s)) = attrs.get(&key("categories"))
        && !s.is_empty()
        && s != b"0"
    {
        let id = wprs_php::functions::absint(&Value::String(s.clone()));
        let mut row = PhpArray::new();
        row.insert(key("id"), id);
        let mut migrated = PhpArray::new();
        migrated.insert(Key::Int(0), Value::Array(row));
        attrs.insert(key("categories"), Value::Array(migrated));
    }
    let excerpt_length = get(&attrs, "excerptLength");
    let length = match &excerpt_length {
        Value::Int(n) => *n,
        _ => return unsupported("non-integer latest-posts excerptLength"),
    };
    for hook in [
        "loop_start",
        "the_post",
        "loop_end",
        "get_post_time",
        "get_the_date",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let mut query = wprs_query::wp_query::WpQuery::default();
    query.query(ctx, query_args(&attrs))?;
    // update_post_caches() for the block query's posts.
    wprs_feeds::terms::prime_post_terms(ctx, &query.posts)?;

    // add_filter( 'excerpt_length', ..., 20 ) for the whole loop.
    let filtered_length = excerpt_length.clone();
    ctx.hooks().add(
        "excerpt_length",
        LENGTH_CALLBACK,
        20,
        Callback {
            function: Arc::new(move |_: &mut C, _: &[Value]| filtered_length.clone()),
            accepted_args: 1,
        },
    );
    let previous = ctx.feed_state().post.clone();
    let result = items(ctx, &attrs, &query, length);
    // $post = $previous_post; setup_postdata() on the global query when set.
    ctx.feed_state().post = previous.clone();
    if let Some(previous) = &previous
        && let Some(main) = ctx.feed_state().wp_query.clone()
    {
        content::setup_postdata(ctx, &main, previous);
    }
    ctx.hooks().remove("excerpt_length", LENGTH_CALLBACK, 20);
    let list_items = result?;

    let layout = match attrs.get(&key("layout")) {
        Some(Value::Array(layout)) => layout.clone(),
        _ => PhpArray::new(),
    };
    let legacy_grid =
        matches!(attrs.get(&key("postLayout")), Some(Value::String(s)) if s == b"grid");
    let layout_grid = match layout.get(&key("type")) {
        Some(Value::Null) | None => legacy_grid,
        Some(Value::String(t)) => t == b"grid",
        Some(_) => false,
    };
    let column_count = match layout.get(&key("columnCount")) {
        Some(v) if !matches!(v, Value::Null) => v.clone(),
        _ => get(&attrs, "columns"),
    };
    let mut classes: Vec<Vec<u8>> = vec![b"wp-block-latest-posts__list".to_vec()];
    if layout_grid {
        classes.push(b"is-grid".to_vec());
        if column_count.to_bool() {
            let title = [b"columns-".as_slice(), &strval(&column_count)].concat();
            let class = wprs_formatting::slug::sanitize_title::<C, std::convert::Infallible>(
                ctx, &title, b"",
            )
            .map_err(|e| ThemeError::Unsupported(format!("{e:?}")))?;
            classes.push(class);
            if layout
                .get(&key("minimumColumnWidth"))
                .is_some_and(Value::to_bool)
            {
                classes.push(b"has-native-responsive-grid".to_vec());
            }
        }
    }
    if truthy(&attrs, &["displayPostDate"]) {
        classes.push(b"has-dates".to_vec());
    }
    if truthy(&attrs, &["displayAuthor"]) {
        classes.push(b"has-author".to_vec());
    }
    if is_set(&attrs, &["style", "elements", "link", "color", "text"]) {
        classes.push(b"has-link-color".to_vec());
    }
    let wrapper_attributes = wrapper(ctx, block, &classes.join(&b' '))?;
    Ok([
        b"<ul ".as_slice(),
        &wrapper_attributes,
        b">",
        &list_items,
        b"</ul>",
    ]
    .concat())
}

fn items<C: ThemeContext>(
    ctx: &mut C,
    attrs: &PhpArray,
    query: &wprs_query::wp_query::WpQuery,
    length: i64,
) -> Result<Vec<u8>, ThemeError> {
    let mut out = Vec::new();
    for post in &query.posts {
        // $query->the_post().
        ctx.feed_state().post = Some(post.clone());
        content::setup_postdata(ctx, query, post);
        let link = content::get_permalink(ctx, post)?;
        let post_link = content::esc_url(ctx, &link)?;
        let mut title = content::get_the_title(ctx, post)?;
        if title.is_empty() || title == b"0" {
            title = wprs_feeds::i18n::translate(ctx, "(no title)")?.into_bytes();
        }
        out.extend(b"<li>");
        if truthy(attrs, &["displayFeaturedImage"]) && has_post_thumbnail(ctx, post)? {
            let image = featured_image(ctx, attrs, post, &post_link, &title)?;
            out.extend(image);
        }
        out.extend(b"<a class=\"wp-block-latest-posts__post-title\" href=\"");
        out.extend(content::esc_url(ctx, &post_link)?);
        out.extend(b"\">");
        out.extend(&title);
        out.extend(b"</a>");
        if truthy(attrs, &["displayAuthor"]) {
            let name = author_display_name(ctx, post)?;
            if !name.is_empty() && name != b"0" {
                let tpl = wprs_feeds::i18n::translate(ctx, "by %s")?;
                let name_str = String::from_utf8_lossy(&name);
                let byline = wprs_feeds::i18n::sprintf_str(&tpl, &[&name_str]);
                out.extend(b"<div class=\"wp-block-latest-posts__post-author\">");
                out.extend(byline.as_bytes());
                out.extend(b"</div>");
            }
        }
        if truthy(attrs, &["displayPostDate"]) {
            let iso = get_the_date(ctx, post, "c")?;
            let local = get_the_date(ctx, post, "")?;
            out.extend(b"<time datetime=\"");
            out.extend(escaped(ctx, &iso)?);
            out.extend(b"\" class=\"wp-block-latest-posts__post-date\">");
            out.extend(local);
            out.extend(b"</time>");
        }
        if truthy(attrs, &["displayPostContent"])
            && matches!(attrs.get(&key("displayPostContentRadio")), Some(Value::String(s)) if s == b"excerpt")
        {
            let mut excerpt = content::get_the_excerpt(ctx, post)?;
            if excerpt.ends_with(b" [&hellip;]") {
                let filtered = apply_filters(ctx, "excerpt_length", Value::Int(length), &[]);
                if filtered.to_int() <= length {
                    excerpt.truncate(excerpt.len() - 11);
                    let esc_link =
                        String::from_utf8_lossy(&content::esc_url(ctx, &post_link)?).into_owned();
                    let esc_title =
                        String::from_utf8_lossy(&escape_html(ctx, &title)?).into_owned();
                    let tpl = wprs_feeds::i18n::translate(
                        ctx,
                        "… <a class=\"wp-block-latest-posts__read-more\" href=\"%1$s\" rel=\"noopener\">Read more<span class=\"screen-reader-text\">: %2$s</span></a>",
                    )?;
                    excerpt.extend(
                        wprs_feeds::i18n::sprintf_str(&tpl, &[&esc_link, &esc_title]).as_bytes(),
                    );
                }
            }
            if content::post_password_required(ctx, post) {
                excerpt = wprs_feeds::i18n::translate(ctx, "This content is password protected.")?
                    .into_bytes();
            }
            out.extend(b"<div class=\"wp-block-latest-posts__post-excerpt\">");
            out.extend(excerpt);
            out.extend(b"</div>");
        }
        if truthy(attrs, &["displayPostContent"])
            && matches!(attrs.get(&key("displayPostContentRadio")), Some(Value::String(s)) if s == b"full_post")
        {
            let body = full_content(ctx, post)?;
            out.extend(b"<div class=\"wp-block-latest-posts__post-full-content\">");
            out.extend(content::replace(&body, b"]]>", b"]]&gt;"));
            out.extend(b"</div>");
        }
        out.extend(b"</li>\n");
    }
    Ok(out)
}

/// The latest-posts block's post IDs whose full content is rendering.
#[derive(Debug, Default)]
struct Rendering(Vec<i64>);

fn full_content<C: ThemeContext>(ctx: &mut C, post: &Row) -> Result<Vec<u8>, ThemeError> {
    if content::post_password_required(ctx, post) {
        return Ok(
            wprs_feeds::i18n::translate(ctx, "This content is password protected.")?.into_bytes(),
        );
    }
    let id = post_id(post);
    if ctx
        .theme_state()
        .features
        .get_mut::<Rendering>()
        .0
        .contains(&id)
    {
        return Ok(Vec::new());
    }
    ctx.theme_state().features.get_mut::<Rendering>().0.push(id);
    let result = content::apply_block_content_filters(
        ctx,
        &content::field(post, "post_content"),
        b"latest-posts",
    );
    ctx.theme_state().features.get_mut::<Rendering>().0.pop();
    Ok(result?)
}

/// The dynamic blocks this module renders (their render_callback).
pub(crate) fn renderers<C: crate::ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    use crate::blocks::Renderer;
    vec![Renderer::new(b"core/latest-posts", |ctx, block, _| {
        render(ctx, block)
    })]
}
