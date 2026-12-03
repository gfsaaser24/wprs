//! post-template.php tags (7.1.4) over the global post and the main query:
//! get_the_ID(), the_ID(), the_title(), the_title_attribute(),
//! get_the_guid(), has_excerpt(), get_post_parent(), has_post_parent(),
//! is_page_template() with get_page_template_slug(), post_custom() and
//! wp_link_pages().
use crate::Ctx;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;

type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    wprs_feeds::content::field(row, name)
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } => false,
        other => !other.to_bool(),
    }
}

/// get_post( $post ): the global post for an empty argument.
pub(crate) fn get_post(ctx: &mut Ctx, post: &Value) -> Result<Option<Row>> {
    if php_empty(post) {
        return Ok(ctx.feed.post.clone());
    }
    let id = post.to_int();
    if id <= 0 {
        return Ok(None);
    }
    wprs_theme::classic::post::get_post(ctx, id).map_err(err)
}

/// get_the_ID(): the global post's ID or `false`.
pub(crate) fn get_the_id(ctx: &mut Ctx) -> Value {
    match &ctx.feed.post {
        Some(post) => Value::Int(Value::String(field(post, "ID")).to_int()),
        None => Value::Bool(false),
    }
}

/// get_the_title( $post ) for a post argument (`''` without a post).
fn get_the_title(ctx: &mut Ctx, post: &Value) -> Result<Vec<u8>> {
    match get_post(ctx, post)? {
        Some(row) => wprs_theme::classic::post::get_the_title_of(ctx, &row).map_err(err),
        None => Ok(Vec::new()),
    }
}

/// the_title( $before, $after, $display ): ( return, echo ).
pub(crate) fn the_title(
    ctx: &mut Ctx,
    before: &[u8],
    after: &[u8],
    display: bool,
) -> Result<(Value, Vec<u8>)> {
    let title = get_the_title(ctx, &Value::Null)?;
    if title.is_empty() {
        return Ok((Value::Null, Vec::new()));
    }
    let title = [before, &title, after].concat();
    Ok(if display {
        (Value::Null, title)
    } else {
        (Value::String(title), Vec::new())
    })
}

/// the_title_attribute( $args ): ( return, echo ).
pub(crate) fn the_title_attribute(ctx: &mut Ctx, args: &Value) -> Result<(Value, Vec<u8>)> {
    let given =
        wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(PhpArray::new()));
    let get = |name: &str| {
        given
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .cloned()
    };
    let before = get("before").map_or_else(Vec::new, |v| v.to_string_bytes());
    let after = get("after").map_or_else(Vec::new, |v| v.to_string_bytes());
    let echo = get("echo").is_none_or(|v| v.to_bool());
    let title = match get("post") {
        None => get_the_title(ctx, &Value::Null)?,
        Some(post) => get_the_title(ctx, &post)?,
    };
    if title.is_empty() {
        return Ok((Value::Null, Vec::new()));
    }
    let title = [before.as_slice(), &title, &after].concat();
    let title =
        wprs_feeds::content::esc_attr(ctx, &wprs_php::tags::strip_tags(&title)).map_err(err)?;
    Ok(if echo {
        (Value::Null, title)
    } else {
        (Value::String(title), Vec::new())
    })
}

/// get_the_guid( $post )
pub(crate) fn get_the_guid(ctx: &mut Ctx, post: &Value) -> Result<Value> {
    let row = get_post(ctx, post)?;
    let guid = row.as_ref().map_or_else(Vec::new, |r| field(r, "guid"));
    let id = row
        .as_ref()
        .map_or(0, |r| Value::String(field(r, "ID")).to_int());
    Ok(wprs_hooks::apply_filters(
        ctx,
        "get_the_guid",
        Value::String(guid),
        &[Value::Int(id)],
    ))
}

/// has_excerpt( $post )
pub(crate) fn has_excerpt(ctx: &mut Ctx, post: &Value) -> Result<bool> {
    Ok(get_post(ctx, post)?.is_some_and(|r| !php_empty(&Value::String(field(&r, "post_excerpt")))))
}

/// get_post_parent( $post )
pub(crate) fn get_post_parent(ctx: &mut Ctx, post: &Value) -> Result<Option<Row>> {
    let Some(row) = get_post(ctx, post)? else {
        return Ok(None);
    };
    let parent = Value::String(field(&row, "post_parent"));
    if php_empty(&parent) {
        return Ok(None);
    }
    get_post(ctx, &Value::Int(parent.to_int()))
}

/// has_post_parent( $post )
pub(crate) fn has_post_parent(ctx: &mut Ctx, post: &Value) -> Result<bool> {
    Ok(get_post_parent(ctx, post)?.is_some())
}

/// get_post_meta( $id, $key, true ) as stored.
fn single_meta(ctx: &mut Ctx, id: i64, key: &str) -> Result<Value> {
    let p = wprs_query::QueryContext::table_prefix(ctx);
    let rows = wprs_query::QueryContext::query_column(
        ctx,
        &format!("SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '{key}' ORDER BY meta_id ASC LIMIT 1"),
    )
    .map_err(err)?;
    Ok(rows.first().map_or(Value::String(Vec::new()), |v| {
        wprs_php::storage::decode_stored(v)
    }))
}

/// get_page_template_slug( $post ): `false` without a post.
pub(crate) fn get_page_template_slug(ctx: &mut Ctx, post: &Value) -> Result<Value> {
    let Some(row) = get_post(ctx, post)? else {
        return Ok(Value::Bool(false));
    };
    let id = Value::String(field(&row, "ID")).to_int();
    let template = single_meta(ctx, id, "_wp_page_template")?;
    if !template.to_bool() || template == Value::String(b"default".to_vec()) {
        return Ok(Value::String(Vec::new()));
    }
    Ok(template)
}

/// is_page_template( $template )
pub(crate) fn is_page_template(ctx: &mut Ctx, template: &Value) -> Result<bool> {
    let Some(main) = ctx.theme.main.clone() else {
        return Ok(false);
    };
    if !main.flags.is_singular {
        return Ok(false);
    }
    let queried = wprs_query::wp_query::get_queried_object(ctx, &main)
        .map_err(err)?
        .1;
    // get_page_template_slug( 0 ) reads the global post.
    let page_template = get_page_template_slug(ctx, &Value::Int(queried))?;
    if php_empty(template) {
        return Ok(page_template.to_bool());
    }
    if *template == page_template {
        return Ok(true);
    }
    if let Value::Array(list) = template {
        let has = |v: &Value| list.iter().any(|(_, x)| x == v);
        if (has(&Value::String(b"default".to_vec())) && !page_template.to_bool())
            || has(&page_template)
        {
            return Ok(true);
        }
    }
    Ok(*template == Value::String(b"default".to_vec()) && !page_template.to_bool())
}

/// post_custom( $key ): the global post's meta values for the key.
pub(crate) fn post_custom(ctx: &mut Ctx, key: &Value) -> Result<Value> {
    let Some(post) = ctx.feed.post.clone() else {
        return Ok(Value::Bool(false));
    };
    let id = Value::String(field(&post, "ID")).to_int();
    if id == 0 {
        return Ok(Value::Bool(false));
    }
    let wanted = key.to_string_bytes();
    let p = wprs_query::QueryContext::table_prefix(ctx);
    let rows = wprs_query::QueryContext::query_rows(
        ctx,
        &format!(
            "SELECT meta_key, meta_value FROM {p}postmeta WHERE post_id = {id} ORDER BY meta_id ASC"
        ),
    )
    .map_err(err)?;
    // update_meta_cache() keeps the stored strings; the wprs store keeps
    // structured values as JSON, which serialize back to PHP's form.
    let values: Vec<Value> = rows
        .iter()
        .filter(|r| field(r, "meta_key") == wanted)
        .map(|r| {
            let raw = field(r, "meta_value");
            match wprs_php::storage::decode_stored(&raw) {
                Value::String(s) => Value::String(s),
                other => {
                    Value::String(wprs_php::storage::php_serialize(&other).unwrap_or_default())
                }
            }
        })
        .collect();
    Ok(match values.len() {
        0 => Value::Bool(false),
        1 => values.into_iter().next().unwrap_or(Value::Null),
        _ => {
            let mut a = PhpArray::new();
            for (i, v) in values.into_iter().enumerate() {
                a.insert(Key::Int(i as i64), v);
            }
            Value::Array(a)
        }
    })
}

/// wp_link_pages( $args ) for the global post: ( return, echo ).
pub(crate) fn wp_link_pages(ctx: &mut Ctx, args: &Value) -> Result<(Value, Vec<u8>)> {
    let given =
        wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(PhpArray::new()));
    let echo = given
        .get(&Key::from_bytes(b"echo".to_vec()))
        .is_none_or(|v| v.to_bool());
    let Some(post) = ctx.feed.post.clone() else {
        // No setup_postdata(): `$multipage` is unset, so the output is ''.
        let html = wprs_hooks::apply_filters(
            ctx,
            "wp_link_pages",
            Value::String(Vec::new()),
            std::slice::from_ref(args),
        )
        .to_string_bytes();
        return Ok((
            Value::String(html.clone()),
            if echo { html } else { Vec::new() },
        ));
    };
    let names: Vec<String> = given
        .iter()
        .map(|(k, _)| match k {
            Key::Int(n) => n.to_string(),
            Key::String(s) => String::from_utf8_lossy(s).into_owned(),
        })
        .collect();
    let overrides: Vec<(&str, Value)> = names
        .iter()
        .zip(given.iter())
        .map(|(n, (_, v))| (n.as_str(), v.clone()))
        .collect();
    let html = wprs_feeds::content::wp_link_pages_with(ctx, &post, &overrides).map_err(err)?;
    Ok((
        Value::String(html.clone()),
        if echo { html } else { Vec::new() },
    ))
}
