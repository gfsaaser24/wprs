//! `wp-includes/user.php` cache helpers: `clean_user_cache`,
//! `update_user_caches` and `wp_cache_set_users_last_changed`.

use wprs_hooks::do_action;
use wprs_php::Value;

use crate::{QueryContext, QueryError, Row, cache, wp_query::post_field};

fn field(row: &Row, name: &str) -> Vec<u8> {
    post_field(row, name).unwrap_or_default().to_vec()
}

fn key(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

/// `wp_cache_set_users_last_changed()`: `wp_cache_set_last_changed( 'users' )`.
pub fn wp_cache_set_users_last_changed<C: QueryContext>(ctx: &mut C) {
    let before = ctx.cache().get_last_changed(b"users");
    let after = ctx.cache().set_last_changed(b"users");
    do_action(
        ctx,
        "wp_cache_set_last_changed",
        &[
            key(b"users"),
            Value::String(after.to_string().into_bytes()),
            Value::String(before.to_string().into_bytes()),
        ],
    );
}

/// `clean_user_cache( $user )` for a user ID.
pub fn clean_user_cache<C: QueryContext>(ctx: &mut C, user: &Value) -> Result<(), QueryError> {
    let id = user.to_int();
    let Some(row) = cache::get_user(ctx, id)? else {
        return Ok(());
    };
    let nicename = field(&row, "user_nicename");
    let email = field(&row, "user_email");
    {
        let cache = ctx.cache();
        let _ = cache.delete(&key(&nicename), b"userslugs");
        if !email.is_empty() {
            let _ = cache.delete(&key(&email), b"useremail");
        }
        // wp_cache_delete( $user->ID, 'users' ), 'userlogins' and 'user_meta'.
        cache.clean_user_cache(&[id]);
    }
    wp_cache_set_users_last_changed(ctx);
    do_action(ctx, "clean_user_cache", &[Value::Int(id), Value::Int(id)]);
    Ok(())
}

/// `update_user_caches( $user )` for a `users` row.
pub fn update_user_caches<C: QueryContext>(ctx: &mut C, user: &Row) {
    let id = Value::String(field(user, "ID")).to_int();
    let login = field(user, "user_login");
    let nicename = field(user, "user_nicename");
    let email = field(user, "user_email");
    let cache = ctx.cache();
    cache.add_user(id, user.clone(), Some(login));
    let _ = cache.add(&key(&nicename), Value::Int(id), b"userslugs", 0);
    if !email.is_empty() {
        let _ = cache.add(&key(&email), Value::Int(id), b"useremail", 0);
    }
}

/// `WP_User::get_data_by( $field, $value )`: the `users` row, from the object
/// cache when it is there, otherwise from the database (and then cached).
pub fn get_data_by<C: QueryContext>(
    ctx: &mut C,
    field: &[u8],
    value: &Value,
) -> Result<Option<Row>, QueryError> {
    // 'ID' is an alias of 'id'.
    let field: &[u8] = if field == b"ID" { b"id" } else { field };
    let mut value = value.clone();
    if field == b"id" {
        // Only numeric values, cast to a positive int.
        let Some(numeric) = value.numeric_value() else {
            return Ok(None);
        };
        let id = numeric.to_int();
        if id < 1 {
            return Ok(None);
        }
        value = Value::Int(id);
    } else {
        if matches!(value, Value::Array(_) | Value::Object { .. }) {
            return Err(QueryError::Unsupported(
                "get_data_by with a non-scalar value",
            ));
        }
        value = Value::String(wprs_php::functions::trim_default(&value.to_string_bytes()).to_vec());
    }
    if !value.to_bool() {
        return Ok(None);
    }
    let (cached_id, db_field): (Option<i64>, &str) = match field {
        b"id" => (Some(value.to_int()), "ID"),
        b"slug" => (cache_lookup(ctx, &value, b"userslugs"), "user_nicename"),
        b"email" => (cache_lookup(ctx, &value, b"useremail"), "user_email"),
        b"login" => {
            let login = wprs_formatting::slug::sanitize_user::<_, QueryError>(
                ctx,
                &value.to_string_bytes(),
                false,
            )
            .map_err(|_| QueryError::Unsupported("sanitize_user in get_data_by"))?;
            value = Value::String(login.clone());
            (ctx.cache().get_user_id_by_login(&login), "user_login")
        }
        _ => return Ok(None),
    };
    if let Some(id) = cached_id
        && let Some(row) = ctx.cache().get_user(id)
    {
        return Ok(Some(row));
    }
    let prefix = ctx.table_prefix();
    let quoted = String::from_utf8_lossy(&wprs_db::esc_sql(&value.to_string_bytes())).into_owned();
    let Some(row) = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE {db_field} = '{quoted}'"
        ))?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    update_user_caches(ctx, &row);
    Ok(Some(row))
}

/// `wp_cache_get( $key, $group )` holding a user ID.
fn cache_lookup<C: QueryContext>(ctx: &mut C, key: &Value, group: &[u8]) -> Option<i64> {
    ctx.cache()
        .get(key, group, false)
        .ok()
        .filter(|found| found.found)
        .map(|found| found.value.to_int())
}
