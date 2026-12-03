//! Server-side rendering of `core/post-author`, `core/post-author-name` and
//! `core/post-author-biography` (`wp-includes/blocks/post-author*.php`).
use crate::blocks::{attribute, escaped, has_link_color, string, wrap, wrapper};
use crate::{ThemeContext, ThemeError};
use wprs_blocks::Block;
use wprs_feeds::content;
use wprs_hooks::apply_filters;
use wprs_php::{Key, Value};
use wprs_query::cache::{MetaGroup, get_meta_single, get_user_field};

pub(crate) fn renderers<C: ThemeContext>() -> Vec<crate::blocks::Renderer<C>> {
    vec![
        crate::blocks::Renderer::new(b"core/post-author", render_post_author),
        crate::blocks::Renderer::new(b"core/post-author-name", render_post_author_name),
        crate::blocks::Renderer::new(b"core/post-author-biography", render_post_author_biography),
    ]
}

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

/// Boolean attribute after `WP_Block_Type::prepare_attributes_for_render()`:
/// `rest_is_boolean()` accepts bools, `0`/`1`, and `"0"`/`"1"`/`"true"`/`"false"`
/// (case-insensitive) without coercing them, while invalid or missing values
/// fall back to the `block.json` default; PHP then evaluates truthiness.
fn bool_attr(block: &Block, name: &str, default: bool) -> bool {
    match attribute(block, &[name]) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(0)) => false,
        Some(Value::Int(1)) => true,
        Some(Value::String(s)) if s == b"0" => false,
        Some(Value::String(s))
            if s == b"1" || s.eq_ignore_ascii_case(b"true") || s.eq_ignore_ascii_case(b"false") =>
        {
            true
        }
        _ => default,
    }
}

/// `avatarSize` after `prepare_attributes_for_render()`: schema
/// `{"type": "number", "default": 48}`. Returns `None` when
/// `!empty($attributes['avatarSize'])` is false (`0`, `0.0`, `"0"`), and
/// otherwise `absint($attributes['avatarSize'])` (passing `0` through to
/// `get_user_avatar` so both `1x` and `2x` fall back to `96`, matching PHP
/// `get_avatar()`).
fn avatar_size(block: &Block) -> Option<i64> {
    let value = match attribute(block, &["avatarSize"]) {
        Some(v)
            if matches!(v, Value::Int(_) | Value::Float(_) | Value::String(_))
                && v.numeric_value().is_some() =>
        {
            v.clone()
        }
        _ => Value::Int(48),
    };
    if !value.to_bool() {
        return None;
    }
    Some(value.to_int().saturating_abs())
}

/// Built-in post types declaring `'author'` in `create_initial_post_types()`.
fn post_type_supports_author(post_type: &[u8]) -> bool {
    matches!(
        post_type,
        b"post"
            | b"page"
            | b"attachment"
            | b"revision"
            | b"customize_changeset"
            | b"wp_template"
            | b"wp_template_part"
    )
}

/// Resolves `$author_id` from the current post context or the `author` query
/// var, returning `0` when absent or (if `check_support`) when the post type
/// does not support `'author'`.
fn resolve_author<C: ThemeContext>(ctx: &mut C, check_support: bool) -> i64 {
    if let Some(post) = ctx.feed_state().post.as_ref() {
        let author = Value::String(content::field(post, "post_author")).to_int();
        if author == 0 {
            return 0;
        }
        if check_support && !post_type_supports_author(&content::field(post, "post_type")) {
            return 0;
        }
        author
    } else {
        ctx.theme_state()
            .main
            .as_ref()
            .and_then(|main| main.vars.get(&Key::from_bytes(b"author".to_vec())))
            .map_or(0, Value::to_int)
    }
}

fn author_display_name<C: ThemeContext>(ctx: &mut C, author: i64) -> Result<Vec<u8>, ThemeError> {
    let name = get_user_field(ctx, author, "display_name")?.unwrap_or_default();
    match apply_filters(
        ctx,
        "get_the_author_display_name",
        Value::String(name),
        &[Value::Int(author), Value::Int(author)],
    ) {
        Value::String(s) => Ok(s),
        _ => unsupported("author display name coercion"),
    }
}

fn author_bio<C: ThemeContext>(
    ctx: &mut C,
    author: i64,
    filter: &str,
) -> Result<Vec<u8>, ThemeError> {
    let bio = get_meta_single(ctx, MetaGroup::User, author, b"description")?.unwrap_or_default();
    match apply_filters(
        ctx,
        filter,
        Value::String(bio),
        &[Value::Int(author), Value::Int(author)],
    ) {
        Value::String(s) => Ok(s),
        _ => unsupported("author description coercion"),
    }
}

/// `post-author.php::render_block_core_post_author()`.
fn render_post_author<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    _inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let author = resolve_author(ctx, true);
    if author == 0 {
        return Ok(Vec::new());
    }
    let avatar = if let Some(size) = avatar_size(block) {
        crate::comments::get_user_avatar(ctx, author, size, b"", b"")?
    } else {
        Vec::new()
    };
    let mut name = author_display_name(ctx, author)?;
    let link_target = string(block, "linkTarget").unwrap_or_else(|| b"_self".to_vec());
    if bool_attr(block, "isLink", false) && !link_target.is_empty() && link_target != b"0" {
        let url = wprs_feeds::permalinks::get_author_posts_url(ctx, author, b"")?;
        name = [
            b"<a href=\"".as_slice(),
            &content::esc_url(ctx, &url)?,
            b"\" target=\"",
            &escaped(ctx, &link_target)?,
            b"\">",
            &name,
            b"</a>",
        ]
        .concat();
    }
    let byline = string(block, "byline").filter(|b| !b.is_empty() && b != b"0");
    let mut classes: Vec<Vec<u8>> = Vec::new();
    if let Some(justify) =
        attribute(block, &["itemsJustification"]).filter(|v| !matches!(v, Value::Null))
    {
        classes.push(
            [
                b"items-justified-".as_slice(),
                &crate::style_engine::php_string(justify)?,
            ]
            .concat(),
        );
    }
    if let Some(align) = string(block, "textAlign") {
        classes.push([b"has-text-align-".as_slice(), &align].concat());
    }
    if has_link_color(block) {
        classes.push(b"has-link-color".to_vec());
    }
    let mut html = b"<div class=\"wp-block-post-author__content\">".to_vec();
    if let Some(byline) = byline {
        let byline = crate::classic::general::wp_kses_post(ctx, &byline)?;
        html.extend(b"<p class=\"wp-block-post-author__byline\">");
        html.extend(byline);
        html.extend(b"</p>");
    }
    html.extend(b"<p class=\"wp-block-post-author__name\">");
    html.extend(name);
    html.extend(b"</p>");
    if bool_attr(block, "showBio", false) {
        let bio = author_bio(ctx, author, "get_the_author_user_description")?;
        html.extend(b"<p class=\"wp-block-post-author__bio\">");
        html.extend(bio);
        html.extend(b"</p>");
    }
    html.extend(b"</div>");
    let mut out = if bool_attr(block, "showAvatar", true) {
        [
            b"<div class=\"wp-block-post-author__avatar\">".as_slice(),
            &avatar,
            b"</div>",
        ]
        .concat()
    } else {
        Vec::new()
    };
    out.extend(html);
    Ok(wrap(
        "div",
        &wrapper(ctx, block, &classes.join(&b' '))?,
        &out,
    ))
}

/// `post-author-name.php::render_block_core_post_author_name()`.
fn render_post_author_name<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    _inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let author = resolve_author(ctx, true);
    if author == 0 {
        return Ok(Vec::new());
    }
    let mut name = author_display_name(ctx, author)?;
    if bool_attr(block, "isLink", false) {
        let url = wprs_feeds::permalinks::get_author_posts_url(ctx, author, b"")?;
        let target = string(block, "linkTarget").unwrap_or_else(|| b"_self".to_vec());
        name = [
            b"<a href=\"".as_slice(),
            &content::esc_url(ctx, &url)?,
            b"\" target=\"",
            &escaped(ctx, &target)?,
            b"\" class=\"wp-block-post-author-name__link\">",
            &name,
            b"</a>",
        ]
        .concat();
    }
    let mut classes: Vec<Vec<u8>> = Vec::new();
    if let Some(align) = attribute(block, &["textAlign"]).filter(|v| !matches!(v, Value::Null)) {
        classes.push(
            [
                b"has-text-align-".as_slice(),
                &crate::style_engine::php_string(align)?,
            ]
            .concat(),
        );
    }
    if has_link_color(block) {
        classes.push(b"has-link-color".to_vec());
    }
    Ok(wrap(
        "div",
        &wrapper(ctx, block, &classes.join(&b' '))?,
        &name,
    ))
}

/// `post-author-biography.php::render_block_core_post_author_biography()`.
fn render_post_author_biography<C: ThemeContext>(
    ctx: &mut C,
    block: &Block,
    _inner: &[u8],
) -> Result<Vec<u8>, ThemeError> {
    let author = resolve_author(ctx, false);
    if author == 0 {
        return Ok(Vec::new());
    }
    let bio = author_bio(ctx, author, "get_the_author_description")?;
    if bio.is_empty() || bio == b"0" {
        return Ok(Vec::new());
    }
    let align = match attribute(block, &["textAlign"]).filter(|v| v.to_bool()) {
        Some(value) => [
            b"has-text-align-".as_slice(),
            &crate::style_engine::php_string(value)?,
        ]
        .concat(),
        None => Vec::new(),
    };
    Ok(wrap("div", &wrapper(ctx, block, &align)?, &bio))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wprs_php::PhpArray;

    fn block_with(key: &str, value: Value) -> Block {
        let mut attrs = PhpArray::new();
        attrs.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
        Block {
            name: Some(b"core/post-author".to_vec()),
            attrs: Value::Array(attrs),
            inner_blocks: Vec::new(),
            inner_html: Vec::new(),
            inner_content: Vec::new(),
        }
    }

    #[test]
    fn bool_attr_matches_rest_is_boolean() {
        assert!(bool_attr(
            &block_with("isLink", Value::Bool(true)),
            "isLink",
            false
        ));
        assert!(!bool_attr(
            &block_with("isLink", Value::Bool(false)),
            "isLink",
            true
        ));
        assert!(bool_attr(
            &block_with("isLink", Value::Int(1)),
            "isLink",
            false
        ));
        assert!(!bool_attr(
            &block_with("isLink", Value::Int(0)),
            "isLink",
            true
        ));
        assert!(!bool_attr(
            &block_with("isLink", Value::String(b"0".to_vec())),
            "isLink",
            true
        ));
        assert!(bool_attr(
            &block_with("isLink", Value::String(b"false".to_vec())),
            "isLink",
            false
        ));
        assert!(!bool_attr(
            &block_with("isLink", Value::String(b"yes".to_vec())),
            "isLink",
            false
        ));
        assert!(bool_attr(
            &block_with("showAvatar", Value::Null),
            "showAvatar",
            true
        ));
    }

    #[test]
    fn avatar_size_matches_schema_and_get_avatar_data() {
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::Null)),
            Some(48)
        );
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::String(b"bad".to_vec()))),
            Some(48)
        );
        assert_eq!(avatar_size(&block_with("avatarSize", Value::Int(0))), None);
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::Float(0.0))),
            None
        );
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::String(b"0".to_vec()))),
            None
        );
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::String(b"0.0".to_vec()))),
            Some(0)
        );
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::Float(0.5))),
            Some(0)
        );
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::Int(-24))),
            Some(24)
        );
        assert_eq!(
            avatar_size(&block_with("avatarSize", Value::String(b"64".to_vec()))),
            Some(64)
        );
    }

    #[test]
    fn author_support_table() {
        assert!(post_type_supports_author(b"post"));
        assert!(post_type_supports_author(b"page"));
        assert!(post_type_supports_author(b"attachment"));
        assert!(!post_type_supports_author(b"wp_block"));
        assert!(!post_type_supports_author(b"nav_menu_item"));
    }
}
