//! Complete port of WordPress Bookmark APIs:
//! - `wp-includes/bookmark.php`: `get_bookmark`, `get_bookmark_field`, `get_bookmarks`,
//!   `sanitize_bookmark`, `sanitize_bookmark_field`, `clean_bookmark_cache`
//! - `wp-includes/bookmark-template.php`: `_walk_bookmarks`, `wp_list_bookmarks`
//! - `wp-admin/includes/bookmark.php`: `add_link`, `edit_link`, `get_default_link_to_edit`,
//!   `get_link_to_edit`, `wp_delete_link`, `wp_get_link_cats`, `wp_insert_link`,
//!   `wp_set_link_cats`, `wp_update_link`, `wp_link_manager_disabled_message`

use super::local_timestamp;
use crate::Ctx;
use crate::page_walkers::sanitize_html_class;
use wprs_auth::capabilities::current_user_can;
use wprs_formatting::{
    comment::{addslashes, stripslashes},
    escaping::{esc_attr, esc_html, esc_js},
    url::esc_url,
};
use wprs_hooks::{apply_filters_ref_array, do_action_ref_array};
use wprs_model::{Field, RowContext as _, taxonomy_api::TaxonomyRegistry};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{
    QueryContext as _, QueryError,
    taxonomy_functions::{self as tf, Output},
    term_writes,
};

const BOOKMARK_FIELDS: &[&str] = &[
    "link_id",
    "link_url",
    "link_name",
    "link_image",
    "link_target",
    "link_category",
    "link_description",
    "link_visible",
    "link_owner",
    "link_rating",
    "link_updated",
    "link_rel",
    "link_notes",
    "link_rss",
];

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn put(arr: &mut PhpArray, k: &str, v: Value) {
    arr.insert(Key::from_bytes(k.as_bytes().to_vec()), v);
}

fn push(arr: &mut PhpArray, v: Value) {
    arr.insert(Key::Int(arr.iter().count() as i64), v);
}

fn get_val<'a>(arr: &'a PhpArray, k: &str) -> Option<&'a Value> {
    arr.get_bytes(k.as_bytes())
}

fn php_empty(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) | Value::Int(0) => true,
        Value::Float(f) => *f == 0.0,
        Value::String(b) => b.is_empty() || b == b"0",
        Value::Array(a) => a.is_empty(),
        Value::Object { .. } | Value::Bool(true) | Value::Int(_) => false,
    }
}

fn wp_slash_value(v: Value) -> Value {
    match v {
        Value::String(b) => Value::String(addslashes(&b)),
        Value::Array(arr) => {
            let mut out = PhpArray::new();
            for (k, val) in arr.iter() {
                out.insert(k.clone(), wp_slash_value(val.clone()));
            }
            Value::Array(out)
        }
        other => other,
    }
}

fn wp_unslash_value(v: Value) -> Value {
    match v {
        Value::String(b) => Value::String(stripslashes(&b)),
        Value::Array(arr) => {
            let mut out = PhpArray::new();
            for (k, val) in arr.iter() {
                out.insert(k.clone(), wp_unslash_value(val.clone()));
            }
            Value::Array(out)
        }
        other => other,
    }
}

fn parse_id_list(v: &Value) -> Vec<i64> {
    let mut ids = Vec::new();
    match v {
        Value::Array(arr) => {
            for (_, item) in arr.iter() {
                let id = item.to_int().abs();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        Value::Int(n) => {
            ids.push(n.abs());
        }
        Value::String(b) => {
            let s = String::from_utf8_lossy(b);
            for part in s.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
                if part.is_empty() {
                    continue;
                }
                let id = Value::String(part.as_bytes().to_vec()).to_int().abs();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        _ => {}
    }
    ids
}

fn sql_escape_string(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in String::from_utf8_lossy(s).chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

fn esc_like(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &b in s {
        if matches!(b, b'\\' | b'%' | b'_') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

fn get_option_value(ctx: &mut Ctx, name: &str) -> Result<Value, QueryError> {
    wprs_options::get(ctx, name, None).map_err(|_| QueryError::Unsupported("option read failed"))
}

fn parse_args_with_defaults(args: &Value, defaults: &[(&str, Value)]) -> PhpArray {
    let mut out = PhpArray::new();
    for (k, v) in defaults {
        put(&mut out, k, v.clone());
    }
    match args {
        Value::Array(arr) => {
            for (k, v) in arr.iter() {
                out.insert(k.clone(), v.clone());
            }
        }
        Value::String(b) if !b.is_empty() => {
            let s = String::from_utf8_lossy(b);
            for pair in s.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                put(&mut out, k, text(v));
            }
        }
        _ => {}
    }
    out
}

/// `wp-includes/bookmark.php::sanitize_bookmark_field( $field, $value, $bookmark_id, $context )`
pub(crate) fn sanitize_bookmark_field(
    ctx: &mut Ctx,
    field: &str,
    mut value: Value,
    bookmark_id: i64,
    context: &str,
) -> Result<Value, QueryError> {
    let is_int_field = matches!(field, "link_id" | "link_rating");
    if is_int_field {
        value = Value::Int(value.to_int());
    }

    match field {
        "link_category" => {
            let mut out = PhpArray::new();
            match value {
                Value::Array(arr) => {
                    for (k, v) in arr.iter() {
                        out.insert(k.clone(), Value::Int(v.to_int().abs()));
                    }
                }
                Value::Null => {}
                other => {
                    push(&mut out, Value::Int(other.to_int().abs()));
                }
            }
            return Ok(Value::Array(out));
        }
        "link_visible" => {
            let filtered: Vec<u8> = value
                .to_string_bytes()
                .into_iter()
                .filter(|b| matches!(b, b'Y' | b'N' | b'y' | b'n'))
                .collect();
            value = Value::String(filtered);
        }
        "link_target" => {
            let b = value.to_string_bytes();
            if b != b"_top" && b != b"_blank" {
                value = Value::String(Vec::new());
            }
        }
        _ => {}
    }

    if context == "raw" {
        return Ok(value);
    }

    if context == "edit" {
        let hook = format!("edit_{field}");
        value = apply_filters_ref_array(ctx, &hook, &[value, Value::Int(bookmark_id)]);
        let bytes = value.to_string_bytes();
        value = if field == "link_notes" {
            esc_html(ctx, &bytes).map_err(|_| QueryError::Unsupported("esc_html failed"))?
        } else {
            esc_attr(ctx, &bytes).map_err(|_| QueryError::Unsupported("esc_attr failed"))?
        };
    } else if context == "db" {
        let hook = format!("pre_{field}");
        value = apply_filters_ref_array(ctx, &hook, &[value]);
    } else {
        value =
            apply_filters_ref_array(ctx, field, &[value, Value::Int(bookmark_id), text(context)]);
        if context == "attribute" {
            let bytes = value.to_string_bytes();
            value =
                esc_attr(ctx, &bytes).map_err(|_| QueryError::Unsupported("esc_attr failed"))?;
        } else if context == "js" {
            let bytes = value.to_string_bytes();
            value = esc_js(ctx, &bytes).map_err(|_| QueryError::Unsupported("esc_js failed"))?;
        }
    }

    if is_int_field {
        value = Value::Int(value.to_int());
    }

    Ok(value)
}

/// `wp-includes/bookmark.php::sanitize_bookmark( $bookmark, $context = 'display' )`
pub(crate) fn sanitize_bookmark(
    ctx: &mut Ctx,
    bookmark: &Value,
    context: &str,
) -> Result<Value, QueryError> {
    match bookmark {
        Value::Array(arr) => {
            let mut out = arr.clone();
            let link_id = get_val(&out, "link_id").map_or(0, Value::to_int);
            for &field in BOOKMARK_FIELDS {
                if let Some(val) = get_val(&out, field).cloned()
                    && !matches!(val, Value::Null)
                {
                    let sanitized = sanitize_bookmark_field(ctx, field, val, link_id, context)?;
                    put(&mut out, field, sanitized);
                }
            }
            Ok(Value::Array(out))
        }
        other => Ok(other.clone()),
    }
}

/// `wp-includes/bookmark.php::clean_bookmark_cache( $bookmark_id )`
pub(crate) fn clean_bookmark_cache(ctx: &mut Ctx, bookmark_id: i64) {
    let _ = ctx.cache.delete(&Value::Int(bookmark_id), b"bookmark");
    let _ = ctx.cache.delete(&text("get_bookmarks"), b"bookmark");
    ctx.cache
        .clean_object_term_cache(&[bookmark_id], Some("link_category"));
}

/// `wp-includes/bookmark.php::get_bookmark( $bookmark, $output = OBJECT, $filter = 'raw' )`
pub(crate) fn get_bookmark(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    bookmark: &Value,
    output: &str,
    filter: &str,
) -> Result<Value, QueryError> {
    let raw = if php_empty(bookmark) {
        return Ok(Value::Null);
    } else if matches!(bookmark, Value::Array(_) | Value::Object { .. }) {
        if let Value::Array(arr) = bookmark {
            let link_id = get_val(arr, "link_id").map_or(0, Value::to_int);
            let _ = ctx
                .cache
                .add(&Value::Int(link_id), bookmark.clone(), b"bookmark", 0);
        }
        bookmark.clone()
    } else {
        let id = bookmark.to_int();
        let cached = ctx
            .cache
            .get(&Value::Int(id), b"bookmark", false)
            .ok()
            .filter(|l| l.found)
            .map(|l| l.value);
        if let Some(val) = cached {
            val
        } else {
            let prefix = ctx.table_prefix();
            let rows = ctx.query_rows(&format!(
                "SELECT * FROM {prefix}links WHERE link_id = {id} LIMIT 1"
            ))?;
            let Some(row) = rows.into_iter().next() else {
                return Ok(Value::Null);
            };
            let mut arr = PhpArray::new();
            for (col, val) in row {
                let v = match val {
                    Some(b) => Value::String(b),
                    None => Value::Null,
                };
                arr.insert(Key::from_bytes(col.into_bytes()), v);
            }
            let cats = wp_get_link_cats(ctx, reg, id)?;
            put(&mut arr, "link_category", Value::Array(cats));
            let val = Value::Array(arr);
            let _ = ctx.cache.add(&Value::Int(id), val.clone(), b"bookmark", 0);
            val
        }
    };

    let sanitized = sanitize_bookmark(ctx, &raw, filter)?;
    if output == "ARRAY_N"
        && let Value::Array(arr) = sanitized
    {
        let mut numeric = PhpArray::new();
        for (_, v) in arr.iter() {
            push(&mut numeric, v.clone());
        }
        return Ok(Value::Array(numeric));
    }
    Ok(sanitized)
}

/// `wp-includes/bookmark.php::get_bookmark_field( $field, $bookmark, $context = 'display' )`
pub(crate) fn get_bookmark_field(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    field: &str,
    bookmark_id: i64,
    context: &str,
) -> Result<Value, QueryError> {
    let bm = get_bookmark(ctx, reg, &Value::Int(bookmark_id), "OBJECT", "raw")?;
    let Value::Array(arr) = bm else {
        return Ok(Value::String(Vec::new()));
    };
    let Some(val) = get_val(&arr, field).cloned() else {
        return Ok(Value::String(Vec::new()));
    };
    if matches!(val, Value::Null) {
        return Ok(Value::String(Vec::new()));
    }
    let link_id = get_val(&arr, "link_id").map_or(bookmark_id, Value::to_int);
    sanitize_bookmark_field(ctx, field, val, link_id, context)
}

/// `wp-includes/bookmark.php::get_bookmarks( $args = '' )`
pub(crate) fn get_bookmarks(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    args: &Value,
) -> Result<Value, QueryError> {
    let mut parsed_args = parse_args_with_defaults(
        args,
        &[
            ("orderby", text("name")),
            ("order", text("ASC")),
            ("limit", Value::Int(-1)),
            ("category", text("")),
            ("category_name", text("")),
            ("hide_invisible", Value::Int(1)),
            ("show_updated", Value::Int(0)),
            ("include", text("")),
            ("exclude", text("")),
            ("search", text("")),
        ],
    );

    let mut cache_key = Vec::new();
    for (k, v) in parsed_args.iter() {
        match k {
            Key::Int(i) => cache_key.extend_from_slice(i.to_string().as_bytes()),
            Key::String(b) => cache_key.extend_from_slice(b),
        }
        cache_key.push(b'=');
        cache_key.extend_from_slice(&v.to_string_bytes());
        cache_key.push(b';');
    }
    let orderby_raw = String::from_utf8_lossy(
        &get_val(&parsed_args, "orderby")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .to_ascii_lowercase();

    let mut cache_map = match ctx.cache.get(&text("get_bookmarks"), b"bookmark", false) {
        Ok(l) if l.found => match l.value {
            Value::Array(m) => m,
            _ => PhpArray::new(),
        },
        _ => PhpArray::new(),
    };

    if orderby_raw != "rand"
        && let Some(cached) = cache_map.get_bytes(&cache_key).cloned()
    {
        return Ok(apply_filters_ref_array(
            ctx,
            "get_bookmarks",
            &[cached, Value::Array(parsed_args)],
        ));
    }

    let mut inclusions = String::new();
    let include_val = get_val(&parsed_args, "include")
        .cloned()
        .unwrap_or(Value::Null);
    if !php_empty(&include_val) {
        put(&mut parsed_args, "exclude", text(""));
        put(&mut parsed_args, "category", text(""));
        put(&mut parsed_args, "category_name", text(""));
        let inclinks = parse_id_list(&include_val);
        for inclink in inclinks {
            if inclusions.is_empty() {
                inclusions = format!(" AND ( link_id = {inclink} ");
            } else {
                inclusions.push_str(&format!(" OR link_id = {inclink} "));
            }
        }
        if !inclusions.is_empty() {
            inclusions.push(')');
        }
    }

    let mut exclusions = String::new();
    let exclude_val = get_val(&parsed_args, "exclude")
        .cloned()
        .unwrap_or(Value::Null);
    if !php_empty(&exclude_val) {
        let exlinks = parse_id_list(&exclude_val);
        for exlink in exlinks {
            if exclusions.is_empty() {
                exclusions = format!(" AND ( link_id <> {exlink} ");
            } else {
                exclusions.push_str(&format!(" AND link_id <> {exlink} "));
            }
        }
        if !exclusions.is_empty() {
            exclusions.push(')');
        }
    }

    let cat_name_val = get_val(&parsed_args, "category_name")
        .cloned()
        .unwrap_or(Value::Null);
    if !php_empty(&cat_name_val) {
        let term = tf::get_term_by(
            ctx,
            reg,
            b"name",
            &cat_name_val,
            b"link_category",
            Output::Object,
            b"raw",
        )?;
        let term_id = match &term {
            Value::Array(a) => get_val(a, "term_id").map(Value::to_int),
            Value::Object { properties, .. } => properties.get_bytes(b"term_id").map(Value::to_int),
            _ => None,
        };
        if let Some(tid) = term_id {
            put(&mut parsed_args, "category", Value::Int(tid));
        } else {
            put(&mut parsed_args, "category", Value::Bool(false));
            cache_map.insert(Key::from_bytes(cache_key), Value::Array(PhpArray::new()));
            let _ = ctx.cache.set(
                &text("get_bookmarks"),
                Value::Array(cache_map),
                b"bookmark",
                0,
            );
            return Ok(apply_filters_ref_array(
                ctx,
                "get_bookmarks",
                &[Value::Array(PhpArray::new()), Value::Array(parsed_args)],
            ));
        }
    }

    let mut search_sql = String::new();
    let search_val = get_val(&parsed_args, "search")
        .cloned()
        .unwrap_or(Value::Null);
    if !php_empty(&search_val) {
        let raw_search = search_val.to_string_bytes();
        let mut like_bytes = Vec::with_capacity(raw_search.len() + 2);
        like_bytes.push(b'%');
        like_bytes.extend_from_slice(&esc_like(&raw_search));
        like_bytes.push(b'%');
        let escaped = sql_escape_string(&like_bytes);
        search_sql = format!(
            " AND ( (link_url LIKE '{escaped}') OR (link_name LIKE '{escaped}') OR (link_description LIKE '{escaped}') ) "
        );
    }

    let prefix = ctx.table_prefix();
    let mut category_query = String::new();
    let mut join = String::new();
    let cat_val = get_val(&parsed_args, "category")
        .cloned()
        .unwrap_or(Value::Null);
    if !php_empty(&cat_val) {
        let incats = parse_id_list(&cat_val);
        for incat in incats {
            if category_query.is_empty() {
                category_query = format!(" AND ( tt.term_id = {incat} ");
            } else {
                category_query.push_str(&format!(" OR tt.term_id = {incat} "));
            }
        }
        if !category_query.is_empty() {
            category_query.push_str(") AND taxonomy = 'link_category'");
            join = format!(
                " INNER JOIN {prefix}term_relationships AS tr ON ({prefix}links.link_id = tr.object_id) INNER JOIN {prefix}term_taxonomy as tt ON tt.term_taxonomy_id = tr.term_taxonomy_id"
            );
        }
    }

    let show_updated = get_val(&parsed_args, "show_updated").is_some_and(Value::to_bool);
    let recently_updated_test = if show_updated {
        ", IF (DATE_ADD(link_updated, INTERVAL 120 MINUTE) >= NOW(), 1,0) as recently_updated "
    } else {
        ""
    };
    let get_updated = if show_updated {
        ", UNIX_TIMESTAMP(link_updated) AS link_updated_f "
    } else {
        ""
    };

    let mut length = "";
    let mut orderby = match orderby_raw.as_str() {
        "length" => {
            length = ", CHAR_LENGTH(link_name) AS length";
            "length".to_string()
        }
        "rand" => "rand()".to_string(),
        "link_id" => format!("{prefix}links.link_id"),
        other => {
            const KEYS: &[&str] = &[
                "link_id",
                "link_name",
                "link_url",
                "link_visible",
                "link_rating",
                "link_owner",
                "link_updated",
                "link_notes",
                "link_description",
            ];
            let mut params = Vec::new();
            for part in other.split(',') {
                let p = part.trim();
                let prefixed = format!("link_{p}");
                if KEYS.contains(&prefixed.as_str()) {
                    params.push(prefixed);
                } else if KEYS.contains(&p) {
                    params.push(p.to_string());
                }
            }
            params.join(",")
        }
    };
    if orderby.is_empty() {
        orderby = "link_name".to_string();
    }

    let mut order = String::from_utf8_lossy(
        &get_val(&parsed_args, "order")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .to_ascii_uppercase();
    if !order.is_empty() && order != "ASC" && order != "DESC" {
        order = "ASC".to_string();
    }

    let hide_invisible = get_val(&parsed_args, "hide_invisible").is_some_and(Value::to_bool);
    let visible = if hide_invisible {
        "AND link_visible = 'Y'"
    } else {
        ""
    };

    let mut query = format!(
        "SELECT * {length} {recently_updated_test} {get_updated} FROM {prefix}links {join} WHERE 1=1 {visible} {category_query} {exclusions} {inclusions} {search_sql} ORDER BY {orderby} {order}"
    );
    let limit = get_val(&parsed_args, "limit").map_or(-1, Value::to_int);
    if limit != -1 {
        query.push_str(&format!(" LIMIT {}", limit.abs()));
    }

    let rows = ctx.query_rows(&query)?;
    let mut results = PhpArray::new();
    for row in rows {
        let mut obj = PhpArray::new();
        for (col, val) in row {
            let v = match val {
                Some(b) => Value::String(b),
                None => Value::Null,
            };
            obj.insert(Key::from_bytes(col.into_bytes()), v);
        }
        push(&mut results, Value::Array(obj));
    }

    let results_val = Value::Array(results);
    if orderby != "rand()" {
        cache_map.insert(Key::from_bytes(cache_key), results_val.clone());
        let _ = ctx.cache.set(
            &text("get_bookmarks"),
            Value::Array(cache_map),
            b"bookmark",
            0,
        );
    }

    Ok(apply_filters_ref_array(
        ctx,
        "get_bookmarks",
        &[results_val, Value::Array(parsed_args)],
    ))
}

/// `wp-includes/bookmark-template.php::_walk_bookmarks( $bookmarks, $args = '' )`
pub(crate) fn walk_bookmarks(
    ctx: &mut Ctx,
    bookmarks: &Value,
    args: &Value,
) -> Result<String, QueryError> {
    let parsed = parse_args_with_defaults(
        args,
        &[
            ("show_updated", Value::Int(0)),
            ("show_description", Value::Int(0)),
            ("show_images", Value::Int(1)),
            ("show_name", Value::Int(0)),
            ("before", text("<li>")),
            ("after", text("</li>")),
            ("between", text("\n")),
            ("show_rating", Value::Int(0)),
            ("link_before", text("")),
            ("link_after", text("")),
        ],
    );

    let show_updated = get_val(&parsed, "show_updated").is_some_and(Value::to_bool);
    let show_description = get_val(&parsed, "show_description").is_some_and(Value::to_bool);
    let show_images = get_val(&parsed, "show_images").is_some_and(Value::to_bool);
    let show_name = get_val(&parsed, "show_name").is_some_and(Value::to_bool);
    let show_rating = get_val(&parsed, "show_rating").is_some_and(Value::to_bool);
    let before = String::from_utf8_lossy(
        &get_val(&parsed, "before")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();
    let after = String::from_utf8_lossy(
        &get_val(&parsed, "after")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();
    let between = String::from_utf8_lossy(
        &get_val(&parsed, "between")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();
    let link_before = String::from_utf8_lossy(
        &get_val(&parsed, "link_before")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();
    let link_after = String::from_utf8_lossy(
        &get_val(&parsed, "link_after")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();

    let mut output = String::new();
    let Value::Array(list) = bookmarks else {
        return Ok(output);
    };

    for (_, bm_val) in list.iter() {
        let Value::Array(bm) = bm_val else {
            continue;
        };
        let recently_updated = get_val(bm, "recently_updated").is_some_and(Value::to_bool);
        let link_id = get_val(bm, "link_id").map_or(0, Value::to_int);
        output.push_str(&before);
        if show_updated && recently_updated {
            output.push_str("<em>");
        }

        let link_url = get_val(bm, "link_url").cloned().unwrap_or(Value::Null);
        let the_link = if !php_empty(&link_url) {
            let escaped = esc_url(ctx, link_url, Value::Null, Value::Null)
                .map_err(|_| QueryError::Unsupported("esc_url failed"))?;
            String::from_utf8_lossy(&escaped.to_string_bytes()).into_owned()
        } else {
            "#".to_string()
        };

        let raw_desc = get_val(bm, "link_description")
            .cloned()
            .unwrap_or_else(|| text(""));
        let san_desc =
            sanitize_bookmark_field(ctx, "link_description", raw_desc, link_id, "display")?;
        let desc = String::from_utf8_lossy(
            &esc_attr(ctx, &san_desc.to_string_bytes())
                .map_err(|_| QueryError::Unsupported("esc_attr failed"))?
                .to_string_bytes(),
        )
        .into_owned();

        let raw_name = get_val(bm, "link_name")
            .cloned()
            .unwrap_or_else(|| text(""));
        let san_name = sanitize_bookmark_field(ctx, "link_name", raw_name, link_id, "display")?;
        let name = String::from_utf8_lossy(
            &esc_attr(ctx, &san_name.to_string_bytes())
                .map_err(|_| QueryError::Unsupported("esc_attr failed"))?
                .to_string_bytes(),
        )
        .into_owned();

        let mut title = desc.clone();
        if show_updated {
            let updated_f_val = get_val(bm, "link_updated_f")
                .cloned()
                .unwrap_or_else(|| text(""));
            let updated_f_bytes = updated_f_val.to_string_bytes();
            if !updated_f_bytes.starts_with(b"00") {
                let fmt = String::from_utf8_lossy(
                    &get_option_value(ctx, "links_updated_date_format")?.to_string_bytes(),
                )
                .into_owned();
                let gmt_offset: f64 = String::from_utf8_lossy(
                    &get_option_value(ctx, "gmt_offset")?.to_string_bytes(),
                )
                .parse()
                .unwrap_or(0.0);
                let ts = updated_f_val.to_int() + (gmt_offset * 3600.0) as i64;
                let formatted = wprs_php::date::gmdate(&fmt, ts).unwrap_or_default();
                title.push_str(&format!(" (Last updated: {formatted})"));
            }
        }

        let alt = format!(
            " alt=\"{}{}\"",
            name,
            if show_description {
                format!(" {title}")
            } else {
                String::new()
            }
        );

        let title_attr = if !title.is_empty() {
            format!(" title=\"{title}\"")
        } else {
            String::new()
        };

        let rel_raw = get_val(bm, "link_rel")
            .map(Value::to_string_bytes)
            .unwrap_or_default();
        let rel_attr = if !rel_raw.is_empty() {
            let escaped =
                esc_attr(ctx, &rel_raw).map_err(|_| QueryError::Unsupported("esc_attr failed"))?;
            format!(
                " rel=\"{}\"",
                String::from_utf8_lossy(&escaped.to_string_bytes())
            )
        } else {
            String::new()
        };

        let target_raw = String::from_utf8_lossy(
            &get_val(bm, "link_target")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
        )
        .into_owned();
        let target_attr = if !target_raw.is_empty() {
            format!(" target=\"{target_raw}\"")
        } else {
            String::new()
        };

        output.push_str(&format!(
            "<a href=\"{the_link}\"{rel_attr}{title_attr}{target_attr}>"
        ));
        output.push_str(&link_before);

        let link_image = String::from_utf8_lossy(
            &get_val(bm, "link_image")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
        )
        .into_owned();
        if !link_image.is_empty() && show_images {
            if link_image.starts_with("http") {
                output.push_str(&format!("<img src=\"{link_image}\"{alt}{title_attr} />"));
            } else {
                let siteurl =
                    String::from_utf8_lossy(&get_option_value(ctx, "siteurl")?.to_string_bytes())
                        .into_owned();
                output.push_str(&format!(
                    "<img src=\"{siteurl}{link_image}\"{alt}{title_attr} />"
                ));
            }
            if show_name {
                output.push_str(&format!(" {name}"));
            }
        } else {
            output.push_str(&name);
        }

        output.push_str(&link_after);
        output.push_str("</a>");

        if show_updated && recently_updated {
            output.push_str("</em>");
        }

        if show_description && !desc.is_empty() {
            output.push_str(&between);
            output.push_str(&desc);
        }

        if show_rating {
            let raw_rating = get_val(bm, "link_rating").cloned().unwrap_or(Value::Int(0));
            let san_rating =
                sanitize_bookmark_field(ctx, "link_rating", raw_rating, link_id, "display")?;
            output.push_str(&between);
            output.push_str(&String::from_utf8_lossy(&san_rating.to_string_bytes()));
        }

        output.push_str(&after);
        output.push('\n');
    }

    Ok(output)
}

/// `wp-includes/bookmark-template.php::wp_list_bookmarks( $args = '' )`
pub(crate) fn wp_list_bookmarks(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    args: &Value,
) -> Result<String, QueryError> {
    let mut parsed = parse_args_with_defaults(
        args,
        &[
            ("orderby", text("name")),
            ("order", text("ASC")),
            ("limit", Value::Int(-1)),
            ("category", text("")),
            ("exclude_category", text("")),
            ("category_name", text("")),
            ("hide_invisible", Value::Int(1)),
            ("show_updated", Value::Int(0)),
            ("echo", Value::Int(1)),
            ("categorize", Value::Int(1)),
            ("title_li", text("Bookmarks")),
            ("title_before", text("<h2>")),
            ("title_after", text("</h2>")),
            ("category_orderby", text("name")),
            ("category_order", text("ASC")),
            ("class", text("linkcat")),
            ("category_before", text("<li id=\"%id\" class=\"%class\">")),
            ("category_after", text("</li>")),
        ],
    );

    let class_items: Vec<Vec<u8>> = match get_val(&parsed, "class") {
        Some(Value::Array(arr)) => arr.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        Some(other) => other
            .to_string_bytes()
            .split(|&b| b == b' ')
            .map(|s| s.to_vec())
            .collect(),
        None => Vec::new(),
    };
    let mut sanitized_classes = Vec::new();
    for item in class_items {
        let s = sanitize_html_class(ctx, &item);
        sanitized_classes.push(String::from_utf8_lossy(&s).into_owned());
    }
    let class_str = sanitized_classes.join(" ").trim().to_string();
    put(&mut parsed, "class", text(&class_str));

    let mut categorize = get_val(&parsed, "categorize").is_some_and(Value::to_bool);
    let mut cats_list: Vec<PhpArray> = Vec::new();
    if categorize {
        let mut term_args = PhpArray::new();
        put(&mut term_args, "taxonomy", text("link_category"));
        put(
            &mut term_args,
            "name__like",
            get_val(&parsed, "category_name")
                .cloned()
                .unwrap_or_else(|| text("")),
        );
        put(
            &mut term_args,
            "include",
            get_val(&parsed, "category")
                .cloned()
                .unwrap_or_else(|| text("")),
        );
        put(
            &mut term_args,
            "exclude",
            get_val(&parsed, "exclude_category")
                .cloned()
                .unwrap_or_else(|| text("")),
        );
        put(
            &mut term_args,
            "orderby",
            get_val(&parsed, "category_orderby")
                .cloned()
                .unwrap_or_else(|| text("name")),
        );
        put(
            &mut term_args,
            "order",
            get_val(&parsed, "category_order")
                .cloned()
                .unwrap_or_else(|| text("ASC")),
        );
        put(&mut term_args, "hierarchical", Value::Int(0));
        let cats = tf::get_terms(ctx, reg, &Value::Array(term_args), &text(""))?;
        if let Value::Array(arr) = cats {
            for (_, v) in arr.iter() {
                match v {
                    Value::Array(a) => cats_list.push(a.clone()),
                    Value::Object { properties, .. } => cats_list.push(properties.clone()),
                    _ => {}
                }
            }
        }
        if cats_list.is_empty() {
            categorize = false;
            put(&mut parsed, "categorize", Value::Bool(false));
        }
    }

    let category_before = String::from_utf8_lossy(
        &get_val(&parsed, "category_before")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();
    let category_after = String::from_utf8_lossy(
        &get_val(&parsed, "category_after")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();
    let title_before = String::from_utf8_lossy(
        &get_val(&parsed, "title_before")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();
    let title_after = String::from_utf8_lossy(
        &get_val(&parsed, "title_after")
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
    )
    .into_owned();

    let mut output = String::new();
    if categorize {
        for cat in cats_list {
            let term_id = get_val(&cat, "term_id").map_or(0, Value::to_int);
            let mut params = parsed.clone();
            put(&mut params, "category", Value::Int(term_id));
            let bookmarks = get_bookmarks(ctx, reg, &Value::Array(params))?;
            if php_empty(&bookmarks) {
                continue;
            }
            output.push_str(
                &category_before
                    .replace("%id", &format!("linkcat-{term_id}"))
                    .replace("%class", &class_str),
            );
            let cat_name_raw = get_val(&cat, "name").cloned().unwrap_or_else(|| text(""));
            let cat_name_val = apply_filters_ref_array(ctx, "link_category", &[cat_name_raw]);
            let cat_name = String::from_utf8_lossy(&cat_name_val.to_string_bytes()).into_owned();

            output.push_str(&title_before);
            output.push_str(&cat_name);
            output.push_str(&title_after);
            output.push_str("\n\t<ul class='xoxo blogroll'>\n");
            output.push_str(&walk_bookmarks(
                ctx,
                &bookmarks,
                &Value::Array(parsed.clone()),
            )?);
            output.push_str("\n\t</ul>\n");
            output.push_str(&category_after);
            output.push('\n');
        }
    } else {
        let bookmarks = get_bookmarks(ctx, reg, &Value::Array(parsed.clone()))?;
        if !php_empty(&bookmarks) {
            let title_li_val = get_val(&parsed, "title_li").cloned().unwrap_or(Value::Null);
            if !php_empty(&title_li_val) {
                let cat_str = String::from_utf8_lossy(
                    &get_val(&parsed, "category")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default(),
                )
                .into_owned();
                let title_li =
                    String::from_utf8_lossy(&title_li_val.to_string_bytes()).into_owned();
                output.push_str(
                    &category_before
                        .replace("%id", &format!("linkcat-{cat_str}"))
                        .replace("%class", &class_str),
                );
                output.push_str(&title_before);
                output.push_str(&title_li);
                output.push_str(&title_after);
                output.push_str("\n\t<ul class='xoxo blogroll'>\n");
                output.push_str(&walk_bookmarks(
                    ctx,
                    &bookmarks,
                    &Value::Array(parsed.clone()),
                )?);
                output.push_str("\n\t</ul>\n");
                output.push_str(&category_after);
                output.push('\n');
            } else {
                output.push_str(&walk_bookmarks(ctx, &bookmarks, &Value::Array(parsed))?);
            }
        }
    }

    let filtered = apply_filters_ref_array(ctx, "wp_list_bookmarks", &[text(&output)]);
    Ok(String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned())
}

/// `wp-admin/includes/bookmark.php::get_default_link_to_edit()`
pub(crate) fn get_default_link_to_edit(
    ctx: &mut Ctx,
    get_params: &PhpArray,
) -> Result<PhpArray, QueryError> {
    let mut link = PhpArray::new();
    let link_url = if let Some(val) = get_val(get_params, "linkurl")
        && !matches!(val, Value::Null)
    {
        let unslashed = wp_unslash_value(val.clone());
        esc_url(ctx, unslashed, Value::Null, Value::Null)
            .map_err(|_| QueryError::Unsupported("esc_url failed"))?
    } else {
        text("")
    };
    let link_name = if let Some(val) = get_val(get_params, "name")
        && !matches!(val, Value::Null)
    {
        let unslashed = wp_unslash_value(val.clone());
        esc_attr(ctx, &unslashed.to_string_bytes())
            .map_err(|_| QueryError::Unsupported("esc_attr failed"))?
    } else {
        text("")
    };
    put(&mut link, "link_url", link_url);
    put(&mut link, "link_name", link_name);
    put(&mut link, "link_visible", text("Y"));
    Ok(link)
}

/// `wp-admin/includes/bookmark.php::get_link_to_edit( $link )`
pub(crate) fn get_link_to_edit(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    link: &Value,
) -> Result<Value, QueryError> {
    get_bookmark(ctx, reg, link, "OBJECT", "edit")
}

/// `wp-admin/includes/bookmark.php::wp_get_link_cats( $link_id = 0 )`
pub(crate) fn wp_get_link_cats(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    link_id: i64,
) -> Result<PhpArray, QueryError> {
    let mut args = PhpArray::new();
    put(&mut args, "fields", text("ids"));
    let cats = tf::wp_get_object_terms(
        ctx,
        reg,
        &Value::Int(link_id),
        &text("link_category"),
        &Value::Array(args),
    )?;
    let mut out = PhpArray::new();
    let mut seen = Vec::new();
    if let Value::Array(arr) = cats {
        for (_, v) in arr.iter() {
            let id = v.to_int();
            if !seen.contains(&id) {
                seen.push(id);
                push(&mut out, Value::Int(id));
            }
        }
    }
    Ok(out)
}

/// `wp-admin/includes/bookmark.php::wp_set_link_cats( $link_id = 0, $link_categories = array() )`
pub(crate) fn wp_set_link_cats(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    link_id: i64,
    link_categories: &Value,
) -> Result<(), QueryError> {
    let mut cats = Vec::new();
    if let Value::Array(arr) = link_categories {
        for (_, v) in arr.iter() {
            let id = v.to_int();
            if !cats.contains(&id) {
                cats.push(id);
            }
        }
    }
    if cats.is_empty() {
        let def = get_option_value(ctx, "default_link_category")?.to_int();
        cats.push(def);
    }
    let mut arr = PhpArray::new();
    for id in cats {
        push(&mut arr, Value::Int(id));
    }
    let _ = term_writes::wp_set_object_terms(
        ctx,
        reg,
        link_id,
        &Value::Array(arr),
        b"link_category",
        false,
    )?;
    clean_bookmark_cache(ctx, link_id);
    Ok(())
}

/// `wp-admin/includes/bookmark.php::wp_insert_link( $linkdata, $wp_error = false )`
pub(crate) fn wp_insert_link(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    linkdata: &Value,
    _wp_error: bool,
) -> Result<i64, QueryError> {
    let parsed = parse_args_with_defaults(
        linkdata,
        &[
            ("link_id", Value::Int(0)),
            ("link_name", text("")),
            ("link_url", text("")),
            ("link_rating", Value::Int(0)),
        ],
    );
    let sanitized = sanitize_bookmark(ctx, &Value::Array(parsed), "db")?;
    let Value::Array(parsed_args) = wp_unslash_value(sanitized) else {
        return Ok(0);
    };

    let mut link_id = get_val(&parsed_args, "link_id").map_or(0, Value::to_int);
    let mut link_name = get_val(&parsed_args, "link_name")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let link_url = get_val(&parsed_args, "link_url")
        .map(Value::to_string_bytes)
        .unwrap_or_default();

    let update = link_id != 0;

    if String::from_utf8_lossy(&link_name).trim().is_empty() {
        if !String::from_utf8_lossy(&link_url).trim().is_empty() {
            link_name = link_url.clone();
        } else {
            return Ok(0);
        }
    }

    if String::from_utf8_lossy(&link_url).trim().is_empty() {
        return Ok(0);
    }

    let field_bytes = |name: &str, default: &[u8]| -> Vec<u8> {
        match get_val(&parsed_args, name) {
            Some(v) if !php_empty(v) => v.to_string_bytes(),
            _ => default.to_vec(),
        }
    };

    let link_rating = match get_val(&parsed_args, "link_rating") {
        Some(v) if !php_empty(v) => v.to_int(),
        _ => 0,
    };
    let link_image = field_bytes("link_image", b"");
    let link_target = field_bytes("link_target", b"");
    let link_visible = field_bytes("link_visible", b"Y");
    let link_owner = match get_val(&parsed_args, "link_owner") {
        Some(v) if !php_empty(v) => v.to_int(),
        _ => ctx.current_user_id() as i64,
    };
    let link_notes = field_bytes("link_notes", b"");
    let link_description = field_bytes("link_description", b"");
    let link_rss = field_bytes("link_rss", b"");
    let link_rel = field_bytes("link_rel", b"");
    let link_category = match get_val(&parsed_args, "link_category") {
        Some(Value::Array(a)) if !a.is_empty() => Value::Array(a.clone()),
        _ => {
            let def = get_option_value(ctx, "default_link_category")?;
            let mut a = PhpArray::new();
            push(&mut a, def);
            Value::Array(a)
        }
    };
    let link_updated =
        local_timestamp(ctx).map_err(|_| QueryError::Unsupported("local_timestamp failed"))?;

    let fields = [
        ("link_url", Field::Text(link_url)),
        ("link_name", Field::Text(link_name)),
        ("link_image", Field::Text(link_image)),
        ("link_target", Field::Text(link_target)),
        ("link_description", Field::Text(link_description)),
        ("link_visible", Field::Text(link_visible)),
        ("link_owner", Field::Int(link_owner)),
        ("link_rating", Field::Int(link_rating)),
        ("link_rel", Field::Text(link_rel)),
        ("link_notes", Field::Text(link_notes)),
        ("link_rss", Field::Text(link_rss)),
        ("link_updated", Field::text(link_updated)),
    ];

    if update {
        ctx.update_rows("links", &fields, &[("link_id", Field::Int(link_id))])
            .map_err(|_| QueryError::Unsupported("update link failed"))?;
    } else {
        link_id = ctx
            .insert_row("links", &fields)
            .map_err(|_| QueryError::Unsupported("insert link failed"))? as i64;
    }

    wp_set_link_cats(ctx, reg, link_id, &link_category)?;

    if update {
        do_action_ref_array(ctx, "edit_link", &[Value::Int(link_id)]);
    } else {
        do_action_ref_array(ctx, "add_link", &[Value::Int(link_id)]);
    }
    clean_bookmark_cache(ctx, link_id);

    Ok(link_id)
}

/// `wp-admin/includes/bookmark.php::wp_update_link( $linkdata )`
pub(crate) fn wp_update_link(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    linkdata: &PhpArray,
) -> Result<i64, QueryError> {
    let link_id = get_val(linkdata, "link_id").map_or(0, Value::to_int);
    let link = get_bookmark(ctx, reg, &Value::Int(link_id), "ARRAY_A", "raw")?;
    let Value::Array(link_slashed) = wp_slash_value(link) else {
        return Ok(0);
    };

    let link_cats = match get_val(linkdata, "link_category") {
        Some(Value::Array(a)) if !a.is_empty() => Value::Array(a.clone()),
        _ => get_val(&link_slashed, "link_category")
            .cloned()
            .unwrap_or_else(|| Value::Array(PhpArray::new())),
    };

    let mut merged = link_slashed;
    for (k, v) in linkdata.iter() {
        merged.insert(k.clone(), v.clone());
    }
    put(&mut merged, "link_category", link_cats);

    wp_insert_link(ctx, reg, &Value::Array(merged), false)
}

/// `wp-admin/includes/bookmark.php::wp_delete_link( $link_id )`
pub(crate) fn wp_delete_link(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    link_id: i64,
) -> Result<bool, QueryError> {
    do_action_ref_array(ctx, "delete_link", &[Value::Int(link_id)]);

    term_writes::wp_delete_object_term_relationships(ctx, reg, link_id, &text("link_category"))?;

    ctx.delete_rows("links", &[("link_id", Field::Int(link_id))])
        .map_err(|_| QueryError::Unsupported("delete link failed"))?;

    do_action_ref_array(ctx, "deleted_link", &[Value::Int(link_id)]);

    clean_bookmark_cache(ctx, link_id);

    Ok(true)
}

/// `wp-admin/includes/bookmark.php::edit_link( $link_id = 0 )`
pub(crate) fn edit_link(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    post_data: &PhpArray,
    link_id: i64,
) -> Result<Value, QueryError> {
    let can = current_user_can(ctx, b"manage_links", &[])
        .map_err(|_| QueryError::Unsupported("current_user_can failed"))?;
    if !can {
        let mut die = PhpArray::new();
        put(&mut die, "wp_die", Value::Bool(true));
        put(&mut die, "status", Value::Int(403));
        put(
            &mut die,
            "message",
            text(
                "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to edit the links for this site.</p>",
            ),
        );
        return Ok(Value::Array(die));
    }

    let mut post = post_data.clone();
    let raw_url = get_val(&post, "link_url")
        .cloned()
        .unwrap_or_else(|| text(""));
    let escaped_url = esc_url(ctx, raw_url, Value::Null, Value::Null)
        .map_err(|_| QueryError::Unsupported("esc_url failed"))?;
    put(&mut post, "link_url", escaped_url);

    let raw_name = get_val(&post, "link_name")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let escaped_name =
        esc_html(ctx, &raw_name).map_err(|_| QueryError::Unsupported("esc_html failed"))?;
    put(&mut post, "link_name", escaped_name);

    let raw_image = get_val(&post, "link_image")
        .map(Value::to_string_bytes)
        .unwrap_or_default();
    let escaped_image =
        esc_html(ctx, &raw_image).map_err(|_| QueryError::Unsupported("esc_html failed"))?;
    put(&mut post, "link_image", escaped_image);

    let raw_rss = get_val(&post, "link_rss")
        .cloned()
        .unwrap_or_else(|| text(""));
    let escaped_rss = esc_url(ctx, raw_rss, Value::Null, Value::Null)
        .map_err(|_| QueryError::Unsupported("esc_url failed"))?;
    put(&mut post, "link_rss", escaped_rss);

    let is_n =
        get_val(&post, "link_visible").is_some_and(|v| matches!(v, Value::String(b) if b == b"N"));
    if !is_n {
        put(&mut post, "link_visible", text("Y"));
    }

    let id = if link_id != 0 {
        put(&mut post, "link_id", Value::Int(link_id));
        wp_update_link(ctx, reg, &post)?
    } else {
        wp_insert_link(ctx, reg, &Value::Array(post), false)?
    };
    Ok(Value::Int(id))
}

/// `wp-admin/includes/bookmark.php::add_link()`
pub(crate) fn add_link(
    ctx: &mut Ctx,
    reg: &TaxonomyRegistry,
    post_data: &PhpArray,
) -> Result<Value, QueryError> {
    edit_link(ctx, reg, post_data, 0)
}

/// `wp-admin/includes/bookmark.php::wp_link_manager_disabled_message()`
pub(crate) fn wp_link_manager_disabled_message(
    ctx: &mut Ctx,
    pagenow: &str,
) -> Result<Option<String>, QueryError> {
    if !matches!(pagenow, "link-manager.php" | "link-add.php" | "link.php") {
        return Ok(None);
    }
    let msg = super::super::misc::link_disabled_message(ctx)
        .map_err(|_| QueryError::Unsupported("link_disabled_message failed"))?;
    Ok(Some(msg))
}

/// Port of `wp-includes/widgets/class-wp-widget-links.php::WP_Widget_Links`.
pub(crate) struct WpWidgetLinks;

fn replace_id_attr_with_placeholder(before_widget: &str) -> String {
    // preg_replace( '/ id="[^"]*"/', ' id="%id"', $args['before_widget'] )
    let mut out = String::with_capacity(before_widget.len());
    let mut rest = before_widget;
    while let Some(pos) = rest.find(" id=\"") {
        out.push_str(&rest[..pos]);
        let after_start = &rest[pos + 5..];
        if let Some(end) = after_start.find('"') {
            out.push_str(" id=\"%id\"");
            rest = &after_start[end + 1..];
        } else {
            out.push_str(" id=\"");
            rest = after_start;
            break;
        }
    }
    out.push_str(rest);
    out
}

fn php_cast_string(v: &Value) -> Vec<u8> {
    match v {
        Value::Null | Value::Bool(false) => Vec::new(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(f) => format!("{f}").into_bytes(),
        Value::String(b) => b.clone(),
        Value::Array(_) => b"Array".to_vec(),
        Value::Object { .. } => Vec::new(),
    }
}

fn wp_selected(helper: &Value, current: &Value) -> &'static str {
    if php_cast_string(helper) == php_cast_string(current) {
        " selected='selected'"
    } else {
        ""
    }
}

fn wp_checked(helper: &Value, current: bool) -> &'static str {
    if php_cast_string(helper) == php_cast_string(&Value::Bool(current)) {
        " checked='checked'"
    } else {
        ""
    }
}

impl WpWidgetLinks {
    /// `WP_Widget_Links::widget( $args, $instance )`
    pub(crate) fn widget(
        ctx: &mut Ctx,
        reg: &TaxonomyRegistry,
        args: &Value,
        instance: &Value,
    ) -> Result<String, QueryError> {
        let empty = PhpArray::new();
        let args_arr = match args {
            Value::Array(a) => a,
            _ => &empty,
        };
        let inst_arr = match instance {
            Value::Array(a) => a,
            _ => &empty,
        };
        let coalesce = |k: &str, default: Value| -> Value {
            inst_arr
                .get_bytes(k.as_bytes())
                .filter(|v| !matches!(v, Value::Null))
                .cloned()
                .unwrap_or(default)
        };
        let show_description = coalesce("description", Value::Bool(false));
        let show_name = coalesce("name", Value::Bool(false));
        let show_rating = coalesce("rating", Value::Bool(false));
        let show_images = coalesce("images", Value::Bool(true));
        let category = coalesce("category", Value::Bool(false));
        let orderby = coalesce("orderby", text("name"));
        let order = if orderby == text("rating") {
            text("DESC")
        } else {
            text("ASC")
        };
        let limit = coalesce("limit", Value::Int(-1));

        let before_widget_raw = String::from_utf8_lossy(
            &args_arr
                .get_bytes(b"before_widget")
                .map(Value::to_string_bytes)
                .unwrap_or_default(),
        )
        .into_owned();
        let before_widget = replace_id_attr_with_placeholder(&before_widget_raw);

        let mut widget_links_args = PhpArray::new();
        put(
            &mut widget_links_args,
            "title_before",
            args_arr
                .get_bytes(b"before_title")
                .cloned()
                .unwrap_or_else(|| text("")),
        );
        put(
            &mut widget_links_args,
            "title_after",
            args_arr
                .get_bytes(b"after_title")
                .cloned()
                .unwrap_or_else(|| text("")),
        );
        put(
            &mut widget_links_args,
            "category_before",
            text(&before_widget),
        );
        put(
            &mut widget_links_args,
            "category_after",
            args_arr
                .get_bytes(b"after_widget")
                .cloned()
                .unwrap_or_else(|| text("")),
        );
        put(&mut widget_links_args, "show_images", show_images);
        put(&mut widget_links_args, "show_description", show_description);
        put(&mut widget_links_args, "show_name", show_name);
        put(&mut widget_links_args, "show_rating", show_rating);
        put(&mut widget_links_args, "category", category);
        put(&mut widget_links_args, "class", text("linkcat widget"));
        put(&mut widget_links_args, "orderby", orderby);
        put(&mut widget_links_args, "order", order);
        put(&mut widget_links_args, "limit", limit);

        let filtered = apply_filters_ref_array(
            ctx,
            "widget_links_args",
            &[Value::Array(widget_links_args), instance.clone()],
        );
        wp_list_bookmarks(ctx, reg, &filtered)
    }

    /// `WP_Widget_Links::update( $new_instance, $old_instance )`
    pub(crate) fn update(new_instance: &Value, _old_instance: &Value) -> Value {
        let empty = PhpArray::new();
        let new_arr = match new_instance {
            Value::Array(a) => a,
            _ => &empty,
        };
        let mut instance = PhpArray::new();
        for field in ["images", "name", "description", "rating"] {
            let val = if new_arr
                .get_bytes(field.as_bytes())
                .is_some_and(|v| !matches!(v, Value::Null))
            {
                1
            } else {
                0
            };
            put(&mut instance, field, Value::Int(val));
        }
        let orderby = match new_arr.get_bytes(b"orderby") {
            Some(Value::String(b))
                if matches!(b.as_slice(), b"name" | b"rating" | b"id" | b"rand") =>
            {
                Value::String(b.clone())
            }
            _ => text("name"),
        };
        put(&mut instance, "orderby", orderby);
        let category = new_arr.get_bytes(b"category").map_or(0, Value::to_int);
        put(&mut instance, "category", Value::Int(category));
        let limit = match new_arr.get_bytes(b"limit") {
            Some(v) if !php_empty(v) => v.to_int(),
            _ => -1,
        };
        put(&mut instance, "limit", Value::Int(limit));
        Value::Array(instance)
    }

    /// `WP_Widget_Links::form( $instance )`
    pub(crate) fn form(
        ctx: &mut Ctx,
        reg: &TaxonomyRegistry,
        number: &str,
        instance: &Value,
    ) -> Result<String, QueryError> {
        let mut parsed = PhpArray::new();
        put(&mut parsed, "images", Value::Bool(true));
        put(&mut parsed, "name", Value::Bool(true));
        put(&mut parsed, "description", Value::Bool(false));
        put(&mut parsed, "rating", Value::Bool(false));
        put(&mut parsed, "category", Value::Bool(false));
        put(&mut parsed, "orderby", text("name"));
        put(&mut parsed, "limit", Value::Int(-1));
        if let Value::Array(arr) = instance {
            for (k, v) in arr.iter() {
                parsed.insert(k.clone(), v.clone());
            }
        }
        let mut term_args = PhpArray::new();
        put(&mut term_args, "taxonomy", text("link_category"));
        let link_cats = tf::get_terms(ctx, reg, &Value::Array(term_args), &text(""))?;
        let mut limit = get_val(&parsed, "limit").map_or(-1, Value::to_int);
        if limit == 0 {
            limit = -1;
        }
        let field_id = |f: &str| format!("widget-links-{number}-{f}");
        let field_name = |f: &str| format!("widget-links[{number}][{f}]");

        let cat_val = get_val(&parsed, "category")
            .cloned()
            .unwrap_or(Value::Bool(false));
        let orderby_val = get_val(&parsed, "orderby")
            .cloned()
            .unwrap_or_else(|| text("name"));
        let images_val = get_val(&parsed, "images")
            .cloned()
            .unwrap_or(Value::Bool(true));
        let name_val = get_val(&parsed, "name")
            .cloned()
            .unwrap_or(Value::Bool(true));
        let desc_val = get_val(&parsed, "description")
            .cloned()
            .unwrap_or(Value::Bool(false));
        let rating_val = get_val(&parsed, "rating")
            .cloned()
            .unwrap_or(Value::Bool(false));

        let mut out = String::new();
        out.push_str("\t\t<p>\n");
        out.push_str(&format!(
            "\t\t\t<label for=\"{}\">Select Link Category:</label>\n",
            field_id("category")
        ));
        out.push_str(&format!(
            "\t\t\t<select class=\"widefat\" id=\"{}\" name=\"{}\">\n",
            field_id("category"),
            field_name("category")
        ));
        out.push_str("\t\t\t\t<option value=\"\">All Links</option>\n\t\t\t\t");
        if let Value::Array(cats) = link_cats {
            for (_, cat) in cats.iter() {
                let props = match cat {
                    Value::Array(a) => Some(a),
                    Value::Object { properties, .. } => Some(properties),
                    _ => None,
                };
                if let Some(p) = props {
                    let tid = p.get_bytes(b"term_id").map_or(0, Value::to_int);
                    let raw_name = p
                        .get_bytes(b"name")
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    let esc_name = esc_html(ctx, &raw_name)
                        .map_err(|_| QueryError::Unsupported("esc_html failed"))?;
                    let esc_name_str =
                        String::from_utf8_lossy(&esc_name.to_string_bytes()).into_owned();
                    let sel = wp_selected(&cat_val, &Value::Int(tid));
                    out.push_str(&format!(
                        "\t\t\t\t\t<option value=\"{tid}\" {sel}>\n\t\t\t\t\t\t{esc_name_str}\t\t\t\t\t</option>\n\t\t\t\t"
                    ));
                }
            }
        }
        out.push_str("\t\t\t</select>\n");
        out.push_str(&format!(
            "\t\t\t<label for=\"{}\">Sort by:</label>\n",
            field_id("orderby")
        ));
        out.push_str(&format!(
            "\t\t\t<select name=\"{}\" id=\"{}\" class=\"widefat\">\n",
            field_name("orderby"),
            field_id("orderby")
        ));
        for (val, label) in [
            ("name", "Link title"),
            ("rating", "Link rating"),
            ("id", "Link ID"),
            ("rand", "Random"),
        ] {
            let sel = wp_selected(&orderby_val, &text(val));
            out.push_str(&format!(
                "\t\t\t\t<option value=\"{val}\"{sel}>{label}</option>\n"
            ));
        }
        out.push_str("\t\t\t</select>\n\t\t</p>\n\n\t\t<p>\n");
        for (idx, (field, val, label)) in [
            ("images", &images_val, "Show Link Image"),
            ("name", &name_val, "Show Link Name"),
            ("description", &desc_val, "Show Link Description"),
            ("rating", &rating_val, "Show Link Rating"),
        ]
        .iter()
        .enumerate()
        {
            if idx > 0 {
                out.push_str("\t\t\t<br />\n\n");
            }
            let chk = wp_checked(val, true);
            out.push_str(&format!(
                "\t\t\t<input class=\"checkbox\" type=\"checkbox\"{chk} id=\"{}\" name=\"{}\" />\n",
                field_id(field),
                field_name(field)
            ));
            out.push_str(&format!(
                "\t\t\t<label for=\"{}\">{label}</label>\n",
                field_id(field)
            ));
        }
        out.push_str("\t\t</p>\n\n\t\t<p>\n");
        out.push_str(&format!(
            "\t\t\t<label for=\"{}\">Number of links to show:</label>\n",
            field_id("limit")
        ));
        let limit_str = if limit != -1 {
            limit.to_string()
        } else {
            String::new()
        };
        out.push_str(&format!(
            "\t\t\t<input id=\"{}\" name=\"{}\" type=\"text\" value=\"{limit_str}\" size=\"3\" />\n",
            field_id("limit"),
            field_name("limit")
        ));
        out.push_str("\t\t</p>\n\t\t");
        Ok(out)
    }
}
