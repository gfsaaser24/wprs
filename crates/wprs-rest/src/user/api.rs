//! `wp-includes/user.php` helpers: `validate_username`, `wp_get_password_hint`,
//! `wp_get_user_contact_methods`, `_wp_get_user_contactmethods`,
//! `_get_additional_user_keys`, `get_user_count`, `wp_is_large_user_count`,
//! `wp_is_password_reset_allowed_for_user`, `get_blogs_of_user`,
//! `is_user_member_of_blog`, `add_user_meta`, `update_user_meta`,
//! `delete_user_option` and `get_users`.

use crate::post_writes::model_error;
use crate::{RestContext, RestError};
use wprs_hooks::apply_filters;
use wprs_model::meta::{self, MetaType};
use wprs_php::{Key, PhpArray, Value};

fn put(arr: &mut PhpArray, key: &str, value: Value) {
    arr.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn user_id_u64(id: i64) -> u64 {
    u64::try_from(id).unwrap_or(0)
}

/// `validate_username( $username )`.
pub fn validate_username<C: RestContext>(ctx: &mut C, username: &[u8]) -> Result<Value, RestError> {
    let sanitized = wprs_formatting::slug::sanitize_user::<C, ()>(ctx, username, true)
        .map_err(|_| RestError::Unsupported("sanitize_user".into()))?;
    let valid = sanitized == username && !sanitized.is_empty() && sanitized != b"0";
    Ok(apply_filters(
        ctx,
        "validate_username",
        Value::Bool(valid),
        &[Value::String(username.to_vec())],
    ))
}

/// `wp_get_password_hint()`.
pub fn wp_get_password_hint<C: RestContext>(ctx: &mut C) -> Value {
    let hint = text(
        "Hint: The password should be at least twelve characters long. To make it stronger, use upper and lower case letters, numbers, and symbols like ! \" ? $ % ^ &amp; ).",
    );
    apply_filters(ctx, "password_hint", hint, &[])
}

/// `wp_get_user_contact_methods( $user = null )`.
pub fn wp_get_user_contact_methods<C: RestContext>(ctx: &mut C, user: &Value) -> Value {
    apply_filters(
        ctx,
        "user_contactmethods",
        Value::Array(PhpArray::new()),
        std::slice::from_ref(user),
    )
}

/// `_get_additional_user_keys( $user )`.
pub fn get_additional_user_keys<C: RestContext>(ctx: &mut C, user: &Value) -> Value {
    let mut keys = PhpArray::new();
    let mut next = 0i64;
    for key in [
        "first_name",
        "last_name",
        "nickname",
        "description",
        "rich_editing",
        "syntax_highlighting",
        "infinite_scrolling",
        "comment_shortcuts",
        "admin_color",
        "use_ssl",
        "show_admin_bar_front",
        "locale",
    ] {
        keys.insert(Key::Int(next), text(key));
        next += 1;
    }
    if let Value::Array(methods) = wp_get_user_contact_methods(ctx, user) {
        for (key, _) in methods.iter() {
            keys.insert(
                Key::Int(next),
                match key {
                    Key::Int(n) => Value::Int(*n),
                    Key::String(s) => Value::String(s.clone()),
                },
            );
            next += 1;
        }
    }
    Value::Array(keys)
}

/// `get_user_count()` on a single site: `(int) get_option( 'user_count', -1 )`.
pub fn get_user_count<C: RestContext>(ctx: &mut C) -> Result<i64, RestError> {
    Ok(match wprs_options::get(ctx, "user_count", None)? {
        Value::Null | Value::Bool(false) => -1,
        other => other.to_int(),
    })
}

/// `wp_is_large_user_count()` on a single site.
pub fn wp_is_large_user_count<C: RestContext>(ctx: &mut C) -> Result<Value, RestError> {
    let count = get_user_count(ctx)?;
    Ok(apply_filters(
        ctx,
        "wp_is_large_user_count",
        Value::Bool(count > 10000),
        &[Value::Int(count), Value::Null],
    ))
}

/// `wp_is_password_reset_allowed_for_user( $user )` for a user ID.
pub fn wp_is_password_reset_allowed_for_user<C: RestContext>(
    ctx: &mut C,
    user: &Value,
) -> Result<Value, RestError> {
    let Some(found) =
        wprs_auth::capabilities::get_userdata(ctx, user).map_err(|_| RestError::Database)?
    else {
        return Ok(Value::Bool(false));
    };
    Ok(apply_filters(
        ctx,
        "allow_password_reset",
        Value::Bool(true),
        &[Value::Int(found.id)],
    ))
}

/// `get_blogs_of_user( $user_id, $all = false )` on a single site.
pub fn get_blogs_of_user<C: RestContext>(
    ctx: &mut C,
    user_id: &Value,
    all: bool,
) -> Result<Value, RestError> {
    let id = user_id.to_int();
    if id == 0 {
        return Ok(Value::Array(PhpArray::new()));
    }
    let sites = apply_filters(
        ctx,
        "pre_get_blogs_of_user",
        Value::Null,
        &[Value::Int(id), Value::Bool(all)],
    );
    if !matches!(sites, Value::Null) {
        return Ok(sites);
    }
    let prefix = ctx.table_prefix();
    // get_user_meta( $user_id ) reads absint( $user_id ).
    let meta_id = id.unsigned_abs();
    let has_meta = !ctx
        .query_column(&format!(
            "SELECT umeta_id FROM {prefix}usermeta WHERE user_id = {meta_id} LIMIT 1"
        ))?
        .is_empty();
    if !has_meta {
        return Ok(Value::Array(PhpArray::new()));
    }
    let mut site = PhpArray::new();
    put(&mut site, "userblog_id", Value::Int(1));
    put(
        &mut site,
        "blogname",
        wprs_options::get(ctx, "blogname", None)?,
    );
    put(&mut site, "domain", text(""));
    put(&mut site, "path", text(""));
    put(&mut site, "site_id", Value::Int(1));
    put(
        &mut site,
        "siteurl",
        wprs_options::get(ctx, "siteurl", None)?,
    );
    put(&mut site, "archived", Value::Int(0));
    put(&mut site, "spam", Value::Int(0));
    put(&mut site, "deleted", Value::Int(0));
    let mut sites = PhpArray::new();
    sites.insert(
        Key::Int(1),
        Value::Object {
            class: "stdClass".to_owned(),
            properties: site,
        },
    );
    Ok(Value::Array(sites))
}

/// `is_user_member_of_blog( $user_id )` on a single site: whether the user exists.
pub fn is_user_member_of_blog<C: RestContext>(
    ctx: &mut C,
    user_id: &Value,
) -> Result<bool, RestError> {
    let mut id = user_id.to_int();
    if id == 0 {
        id = i64::try_from(wprs_auth::capabilities::CapabilityContext::current_user_id(
            ctx,
        ))
        .unwrap_or(0);
    }
    if id == 0 {
        return Ok(false);
    }
    Ok(wprs_auth::capabilities::get_userdata(ctx, &Value::Int(id))
        .map_err(|_| RestError::Database)?
        .is_some())
}

/// `add_user_meta( $user_id, $meta_key, $meta_value, $unique = false )`.
pub fn add_user_meta<C: RestContext>(
    ctx: &mut C,
    user_id: &Value,
    key: &[u8],
    value: Value,
    unique: bool,
) -> Result<Value, RestError> {
    if !user_id.numeric_value().is_some() {
        return Ok(Value::Bool(false));
    }
    let id = user_id_u64(user_id.to_int().abs());
    Ok(
        match meta::add(ctx, MetaType::User, id, key, value, unique).map_err(model_error)? {
            Some(meta_id) => Value::Int(meta_id as i64),
            None => Value::Bool(false),
        },
    )
}

/// `update_user_meta( $user_id, $meta_key, $meta_value )`.
pub fn update_user_meta<C: RestContext>(
    ctx: &mut C,
    user_id: &Value,
    key: &[u8],
    value: Value,
) -> Result<Value, RestError> {
    if !user_id.numeric_value().is_some() {
        return Ok(Value::Bool(false));
    }
    let id = user_id_u64(user_id.to_int().abs());
    meta::update_value(ctx, MetaType::User, id, key, value).map_err(model_error)
}

/// `delete_user_option( $user_id, $option_name, $is_global = false )` for
/// the single site's table prefix.
pub fn delete_user_option<C: RestContext>(
    ctx: &mut C,
    user_id: &Value,
    option_name: &[u8],
    is_global: bool,
) -> Result<Value, RestError> {
    let mut name = Vec::new();
    if !is_global {
        name.extend_from_slice(ctx.table_prefix().as_bytes());
    }
    name.extend_from_slice(option_name);
    if !user_id.numeric_value().is_some() {
        return Ok(Value::Bool(false));
    }
    let id = user_id_u64(user_id.to_int().abs());
    Ok(Value::Bool(
        meta::delete(ctx, MetaType::User, id, &name).map_err(model_error)?,
    ))
}

/// `get_users( $args )` for `fields` of `ID`, `all` (the users' IDs) or a
/// single `users` column.
pub fn get_users<C: RestContext>(ctx: &mut C, args: &Value) -> Result<Value, RestError> {
    let mut parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Null);
    put(&mut parsed, "count_total", Value::Bool(false));
    let fields = parsed.get_bytes(b"fields").cloned();
    if let Some(Value::String(name)) = &fields
        && name != b"ID"
        && name != b"id"
        && name != b"all"
    {
        // A single column: the query selects IDs, the column is read per user.
        put(&mut parsed, "fields", text("ID"));
    }
    let result = wprs_query::user_query::query(ctx, &parsed).map_err(|error| match error {
        wprs_query::QueryError::Unsupported(why) => RestError::Unsupported(why.into()),
        _ => RestError::Database,
    })?;
    let mut out = PhpArray::new();
    match fields {
        None | Some(Value::Null) => {
            for (i, id) in result.ids.iter().enumerate() {
                out.insert(Key::Int(i as i64), Value::Int(*id));
            }
        }
        Some(Value::String(name)) if name == b"ID" || name == b"id" || name == b"all" => {
            for (i, id) in result.ids.iter().enumerate() {
                let value = if name == b"all" {
                    Value::Int(*id)
                } else {
                    Value::String(id.to_string().into_bytes())
                };
                out.insert(Key::Int(i as i64), value);
            }
        }
        Some(Value::String(name)) => {
            let column = String::from_utf8_lossy(&name).into_owned();
            if !column
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Err(RestError::Unsupported(
                    "get_users with an arbitrary fields value".into(),
                ));
            }
            let prefix = ctx.table_prefix();
            for (i, id) in result.ids.iter().enumerate() {
                let value = ctx
                    .query_column(&format!(
                        "SELECT {column} FROM {prefix}users WHERE ID = {id}"
                    ))?
                    .into_iter()
                    .next()
                    .map_or(Value::Null, Value::String);
                out.insert(Key::Int(i as i64), value);
            }
        }
        Some(_) => {
            return Err(RestError::Unsupported(
                "get_users with an array fields value".into(),
            ));
        }
    }
    Ok(Value::Array(out))
}

fn user_row_field(row: &wprs_query::Row, name: &str) -> Vec<u8> {
    row.iter()
        .find(|(k, _)| k == name)
        .and_then(|(_, v)| v.clone())
        .unwrap_or_default()
}

/// `wp_list_users( $args )` with `echo` off, for the HTML list without feed
/// links (feeds need the author feed URLs).
pub fn wp_list_users<C: RestContext>(ctx: &mut C, args: &Value) -> Result<Value, RestError> {
    let mut defaults = PhpArray::new();
    for (name, value) in [
        ("orderby", text("name")),
        ("order", text("ASC")),
        ("number", text("")),
        ("exclude_admin", Value::Bool(true)),
        ("show_fullname", Value::Bool(false)),
        ("feed", text("")),
        ("feed_image", text("")),
        ("feed_type", text("")),
        ("echo", Value::Bool(true)),
        ("style", text("list")),
        ("html", Value::Bool(true)),
        ("exclude", text("")),
        ("include", text("")),
    ] {
        put(&mut defaults, name, value);
    }
    let parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Array(defaults));
    let get = |name: &str| {
        parsed
            .get_bytes(name.as_bytes())
            .cloned()
            .unwrap_or(Value::Null)
    };
    if get("feed").to_bool() || get("feed_image").to_bool() {
        return Err(RestError::Unsupported("wp_list_users feed links".into()));
    }
    if get("echo").to_bool() {
        return Err(RestError::Unsupported("wp_list_users echo".into()));
    }
    let mut query_args = PhpArray::new();
    for name in ["orderby", "order", "number", "exclude", "include"] {
        if parsed.get_bytes(name.as_bytes()).is_some() {
            put(&mut query_args, name, get(name));
        }
    }
    put(&mut query_args, "fields", text("ID"));
    let query_args = apply_filters(
        ctx,
        "wp_list_users_args",
        Value::Array(query_args),
        &[Value::Array(parsed.clone())],
    );
    let users = get_users(ctx, &query_args)?;
    let Value::Array(users) = users else {
        return Ok(text(""));
    };
    let prefix = ctx.table_prefix();
    let mut out: Vec<u8> = Vec::new();
    for (_, id) in users.iter() {
        let id = id.to_int();
        let Some(user) = ctx
            .query_rows(&format!(
                "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
            ))?
            .into_iter()
            .next()
        else {
            continue;
        };
        let display_name = user_row_field(&user, "display_name");
        if get("exclude_admin").to_bool() && display_name == b"admin" {
            continue;
        }
        let meta = |ctx: &mut C, key: &str| -> Result<Vec<u8>, RestError> {
            Ok(ctx
                .query_column(&format!(
                    "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {id} AND meta_key = '{key}' ORDER BY umeta_id ASC LIMIT 1"
                ))?
                .into_iter()
                .next()
                .unwrap_or_default())
        };
        let name = if get("show_fullname").to_bool() {
            let first = meta(ctx, "first_name")?;
            let last = meta(ctx, "last_name")?;
            if !first.is_empty() && !last.is_empty() {
                [first, b" ".to_vec(), last].concat()
            } else {
                display_name
            }
        } else {
            display_name
        };
        if !get("html").to_bool() {
            out.extend_from_slice(&name);
            out.extend_from_slice(b", ");
            continue;
        }
        let list = matches!(get("style"), Value::String(s) if s == b"list");
        if list {
            out.extend_from_slice(b"<li>");
        }
        out.extend_from_slice(&name);
        out.extend_from_slice(if list { b"</li>" } else { b", " });
    }
    while out.last().is_some_and(|b| *b == b',' || *b == b' ') {
        out.pop();
    }
    Ok(Value::String(out))
}

/// `_wp_privacy_account_request_confirmed_message( $request_id )`.
pub fn wp_privacy_account_request_confirmed_message<C: RestContext>(
    ctx: &mut C,
    request_id: i64,
) -> Result<Value, RestError> {
    let prefix = ctx.table_prefix();
    let action = ctx
        .query_column(&format!(
            "SELECT post_name FROM {prefix}posts WHERE ID = {} AND post_type = 'user_request' LIMIT 1",
            request_id.abs()
        ))?
        .into_iter()
        .next();
    let mut message = b"<p class=\"success\">Action has been confirmed.</p><p>The site administrator has been notified and will fulfill your request as soon as possible.</p>".to_vec();
    match action.as_deref() {
        Some(b"export_personal_data") => {
            message = b"<p class=\"success\">Thanks for confirming your export request.</p><p>The site administrator has been notified. You will receive a link to download your export via email when they fulfill your request.</p>".to_vec();
        }
        Some(b"remove_personal_data") => {
            message = b"<p class=\"success\">Thanks for confirming your erasure request.</p><p>The site administrator has been notified. You will receive an email confirmation when they erase your data.</p>".to_vec();
        }
        _ => {}
    }
    Ok(apply_filters(
        ctx,
        "user_request_action_confirmed_message",
        Value::String(message),
        &[Value::Int(request_id)],
    ))
}

/// `_wp_privacy_account_request_confirmed( $request_id )`.
pub fn wp_privacy_account_request_confirmed<C: RestContext>(
    ctx: &mut C,
    request_id: i64,
) -> Result<(), RestError> {
    let prefix = ctx.table_prefix();
    let status = ctx
        .query_column(&format!(
            "SELECT post_status FROM {prefix}posts WHERE ID = {} AND post_type = 'user_request' LIMIT 1",
            request_id.abs()
        ))?
        .into_iter()
        .next();
    let Some(status) = status else {
        return Ok(());
    };
    if status != b"request-pending" && status != b"request-failed" {
        return Ok(());
    }
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    meta::update_value(
        ctx,
        MetaType::Post,
        user_id_u64(request_id),
        b"_wp_user_request_confirmed_timestamp",
        Value::Int(now),
    )
    .map_err(model_error)?;
    let local = crate::post_writes::site_time(ctx, now)?;
    ctx.update_rows(
        "posts",
        &[
            ("post_status", wprs_db::Field::text("request-confirmed")),
            ("post_modified", wprs_db::Field::Text(local)),
            (
                "post_modified_gmt",
                wprs_db::Field::Text(wprs_php::date::gmdate_mysql(now).into_bytes()),
            ),
        ],
        &[("ID", wprs_db::Field::Int(request_id))],
    )
    .map_err(model_error)?;
    wprs_query::cache::clean_post_cache(ctx, &[request_id]);
    Ok(())
}

/// `wp-includes/user.php::get_user( $user_id )`: `get_user_by( 'id', $user_id )`,
/// the user's ID or `false`.
pub fn get_user<C: RestContext>(ctx: &mut C, user_id: &Value) -> Result<Value, RestError> {
    // WP_User::get_data_by(): only numeric values, cast to a positive int.
    let Some(numeric) = user_id.numeric_value() else {
        return Ok(Value::Bool(false));
    };
    let id = numeric.to_int();
    if id < 1 {
        return Ok(Value::Bool(false));
    }
    Ok(match wprs_query::cache::get_user(ctx, id)? {
        Some(_) => Value::Int(id),
        None => Value::Bool(false),
    })
}

/// `new WP_User_Query( $args )`: `[ get_results() IDs, get_total(), request ]`
/// (the request with its whitespace runs collapsed).
pub fn user_query_info<C: RestContext>(ctx: &mut C, args: &Value) -> Result<Value, RestError> {
    let parsed = wprs_formatting::query_arg::wp_parse_args(ctx, args, &Value::Null);
    let result = wprs_query::user_query::query(ctx, &parsed).map_err(|error| match error {
        wprs_query::QueryError::Unsupported(why) => RestError::Unsupported(why.into()),
        _ => RestError::Database,
    })?;
    let mut ids = PhpArray::new();
    for (i, id) in result.ids.iter().enumerate() {
        ids.insert(Key::Int(i as i64), Value::Int(*id));
    }
    let request = result
        .request
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = PhpArray::new();
    out.insert(Key::Int(0), Value::Array(ids));
    out.insert(Key::Int(1), Value::Int(result.total));
    out.insert(Key::Int(2), Value::String(request.into_bytes()));
    out.insert(
        Key::Int(3),
        Value::String(wprs_query::user_query::generate_cache_key(&result.request).into_bytes()),
    );
    Ok(Value::Array(out))
}

/// A `( meta_key, meta_value )` usermeta row.
type UserMetaPair = (Vec<u8>, Vec<u8>);

/// The usermeta rows of one user, in `umeta_id` order.
fn user_meta_pairs<C: RestContext>(
    ctx: &mut C,
    user_id: i64,
) -> Result<Vec<UserMetaPair>, RestError> {
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "SELECT meta_key, meta_value FROM {prefix}usermeta WHERE user_id = {user_id} ORDER BY umeta_id ASC"
    ))?;
    Ok(rows
        .iter()
        .map(|row| {
            (
                user_row_field(row, "meta_key"),
                user_row_field(row, "meta_value"),
            )
        })
        .collect())
}

/// `WP_User::$back_compat_keys[ $key ]` for this site's table prefix.
fn back_compat_key(prefix: &str, key: &[u8]) -> Vec<u8> {
    let name = String::from_utf8_lossy(key);
    let mapped = match name.as_ref() {
        "user_firstname" => "first_name".to_owned(),
        "user_lastname" => "last_name".to_owned(),
        "user_description" => "description".to_owned(),
        "user_level" => format!("{prefix}user_level"),
        other if other == format!("{prefix}usersettings") => format!("{prefix}user-settings"),
        other if other == format!("{prefix}usersettingstime") => {
            format!("{prefix}user-settings-time")
        }
        _ => return key.to_vec(),
    };
    mapped.into_bytes()
}

/// `( new WP_User( $id ) )->get( $key )` (no filter context): the `users`
/// column when `$key` names one, otherwise the user meta value.
pub fn wp_user_get<C: RestContext>(
    ctx: &mut C,
    user_id: i64,
    key: &[u8],
) -> Result<Value, RestError> {
    let Some(row) = wprs_query::cache::get_user(ctx, user_id)? else {
        return Ok(Value::Null);
    };
    if key == b"id" {
        return Ok(Value::Int(user_id));
    }
    if let Some(value) = wprs_query::wp_query::post_field(&row, &String::from_utf8_lossy(key)) {
        return Ok(Value::String(value.to_vec()));
    }
    crate::require_unhooked(ctx, "get_user_metadata")?;
    let prefix = ctx.table_prefix();
    let key = back_compat_key(&prefix, key);
    // get_user_meta( $id, '' ) returns every key; a key is matched as stored.
    let pairs = user_meta_pairs(ctx, user_id)?;
    if key.is_empty() || key == b"0" {
        let mut all = PhpArray::new();
        for (k, v) in pairs {
            let slot = Key::from_bytes(k);
            let mut list = match all.get(&slot) {
                Some(Value::Array(list)) => list.clone(),
                _ => PhpArray::new(),
            };
            let next = list.iter().count() as i64;
            list.insert(Key::Int(next), Value::String(v));
            all.insert(slot, Value::Array(list));
        }
        return Ok(Value::Array(all));
    }
    Ok(pairs
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(Value::String(Vec::new()), |(_, v)| {
            wprs_php::decode_stored(v)
        }))
}

/// `( new WP_User( $id ) )->has_prop( $key )` / `__isset( $key )`.
pub fn wp_user_isset<C: RestContext>(
    ctx: &mut C,
    user_id: i64,
    key: &[u8],
) -> Result<Value, RestError> {
    let Some(row) = wprs_query::cache::get_user(ctx, user_id)? else {
        return Ok(Value::Null);
    };
    let key: &[u8] = if key == b"id" { b"ID" } else { key };
    if wprs_query::wp_query::post_field(&row, &String::from_utf8_lossy(key)).is_some() {
        return Ok(Value::Bool(true));
    }
    crate::require_unhooked(ctx, "get_user_metadata")?;
    let prefix = ctx.table_prefix();
    let key = back_compat_key(&prefix, key);
    Ok(Value::Bool(
        user_meta_pairs(ctx, user_id)?
            .iter()
            .any(|(k, _)| *k == key),
    ))
}

/// `( new WP_User( $id ) )->to_array()`: the `users` row as an array.
pub fn wp_user_to_array<C: RestContext>(ctx: &mut C, user_id: i64) -> Result<Value, RestError> {
    let Some(row) = wprs_query::cache::get_user(ctx, user_id)? else {
        return Ok(Value::Null);
    };
    let mut out = PhpArray::new();
    for (name, value) in &row {
        out.insert(
            Key::from_bytes(name.as_bytes().to_vec()),
            value.clone().map_or(Value::Null, Value::String),
        );
    }
    Ok(Value::Array(out))
}
