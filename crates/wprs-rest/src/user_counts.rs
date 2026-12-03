//! wp-includes/post.php::get_posts_by_author_sql and
//! wp-includes/user.php::count_user_posts, count_many_users_posts and
//! count_users, with their `pre_count_*`, `pub_priv_sql_capability` and
//! `get_usernumposts` hooks. The posts/users object caches are not modelled
//! (they only skip a repeated query).
use crate::{RestContext, RestError};
use wprs_auth::capabilities::{CapabilityContext, post_type as post_type_caps};
use wprs_hooks::{apply_filters, apply_filters_deprecated};
use wprs_php::{Key, PhpArray, Value};

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

fn key(name: &[u8]) -> Key {
    Key::from_bytes(name.to_vec())
}

/// `(array) $post_type` with array_unique() and sort() on strings.
fn sorted_types(post_type: &Value) -> Result<Vec<Vec<u8>>, RestError> {
    let items: Vec<Value> = match post_type {
        Value::Array(list) => list.iter().map(|(_, v)| v.clone()).collect(),
        other => vec![other.clone()],
    };
    let mut types: Vec<Vec<u8>> = Vec::new();
    for item in items {
        let Value::String(name) = item else {
            return Err(RestError::Unsupported("non-string post type".into()));
        };
        if !types.contains(&name) {
            types.push(name);
        }
    }
    types.sort();
    Ok(types)
}

/// `get_posts_by_author_sql( $post_type, $full, $post_author, $public_only )`.
pub fn get_posts_by_author_sql<C: RestContext>(
    ctx: &mut C,
    post_types: &[Vec<u8>],
    full: bool,
    post_author: Option<i64>,
    public_only: &Value,
) -> Result<Vec<u8>, RestError> {
    let mut clauses: Vec<String> = Vec::new();
    for name in post_types {
        let Some(caps) = post_type_caps(name) else {
            continue;
        };
        let read_private = caps
            .get("read_private_posts")
            .unwrap_or("read_private_posts");
        let cap = apply_filters_deprecated(
            ctx,
            "pub_priv_sql_capability",
            &[text(b"")],
            b"3.2.0",
            b"",
            b"",
            false,
        );
        let cap = if cap.to_bool() {
            true
        } else {
            crate::can(ctx, read_private.as_bytes(), &[])?
        };
        let mut status_sql = "post_status = 'publish'".to_owned();
        if matches!(public_only, Value::Bool(false)) {
            let user = CapabilityContext::current_user_id(ctx) as i64;
            if cap {
                status_sql.push_str(" OR post_status = 'private'");
            } else if user != 0 {
                match post_author {
                    Some(author) if full => {
                        if user == author {
                            status_sql.push_str(" OR post_status = 'private'");
                        }
                    }
                    _ => status_sql.push_str(&format!(
                        " OR post_status = 'private' AND post_author = {user}"
                    )),
                }
            }
        }
        clauses.push(format!(
            "( post_type = '{}' AND ( {status_sql} ) )",
            String::from_utf8_lossy(name)
        ));
    }
    if clauses.is_empty() {
        return Ok(if full {
            b"WHERE 1 = 0".to_vec()
        } else {
            b"1 = 0".to_vec()
        });
    }
    let mut sql = format!("( {} )", clauses.join(" OR "));
    if let Some(author) = post_author {
        sql.push_str(&format!(" AND post_author = {author}"));
    }
    if full {
        sql = format!("WHERE {sql}");
    }
    Ok(sql.into_bytes())
}

/// `count_user_posts( $userid, $post_type, $public_only )`: the count string
/// from `get_var()`, or what `get_usernumposts` returns.
pub fn count_user_posts<C: RestContext>(
    ctx: &mut C,
    user_id: &Value,
    post_type: &Value,
    public_only: &Value,
) -> Result<Value, RestError> {
    let types = sorted_types(post_type)?;
    let author = match user_id {
        Value::Int(id) => *id,
        other => other.to_int(),
    };
    let where_clause = get_posts_by_author_sql(ctx, &types, true, Some(author), public_only)?;
    let prefix = ctx.table_prefix();
    let rows = ctx.query_column(&format!(
        "SELECT COUNT(*) FROM {prefix}posts {}",
        String::from_utf8_lossy(&where_clause)
    ))?;
    let count = rows.into_iter().next().map_or(Value::Null, Value::String);
    let mut list = PhpArray::new();
    for (i, name) in types.iter().enumerate() {
        list.insert(Key::Int(i as i64), text(name));
    }
    Ok(apply_filters(
        ctx,
        "get_usernumposts",
        count,
        &[user_id.clone(), Value::Array(list), public_only.clone()],
    ))
}

/// `count_many_users_posts( $users, $post_type, $public_only )`.
pub fn count_many_users_posts<C: RestContext>(
    ctx: &mut C,
    users: &Value,
    post_type: &Value,
    public_only: &Value,
) -> Result<Value, RestError> {
    let Value::Array(list) = users else {
        return Ok(Value::Array(PhpArray::new()));
    };
    if list.is_empty() {
        return Ok(Value::Array(PhpArray::new()));
    }
    let pre = apply_filters(
        ctx,
        "pre_count_many_users_posts",
        Value::Null,
        &[users.clone(), post_type.clone(), public_only.clone()],
    );
    if !matches!(pre, Value::Null) {
        return Ok(pre);
    }
    let mut ids: Vec<i64> = Vec::new();
    for (_, user) in list.iter() {
        let id = user.to_int();
        if id != 0 && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    let types = sorted_types(post_type)?;
    let where_clause = get_posts_by_author_sql(ctx, &types, true, None, public_only)?;
    let prefix = ctx.table_prefix();
    let userlist: Vec<String> = ids.iter().map(i64::to_string).collect();
    let rows = ctx.query_rows(&format!(
        "SELECT post_author, COUNT(*) AS n FROM {prefix}posts {} AND post_author IN ({}) GROUP BY post_author",
        String::from_utf8_lossy(&where_clause),
        userlist.join(",")
    ))?;
    let mut count = PhpArray::new();
    for id in &ids {
        count.insert(Key::Int(*id), Value::Int(0));
    }
    for row in rows {
        let cell = |name: &str| {
            row.iter()
                .find(|(column, _)| column == name)
                .and_then(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        count.insert(key(&cell("post_author")), Value::String(cell("n")));
    }
    Ok(Value::Array(count))
}

/// `count_users( $strategy, $site_id )` on a single site.
pub fn count_users<C: RestContext>(
    ctx: &mut C,
    strategy: &[u8],
    site_id: &Value,
) -> Result<Value, RestError> {
    let site_id = if site_id.to_bool() {
        site_id.clone()
    } else {
        Value::Int(1)
    };
    let pre = apply_filters(
        ctx,
        "pre_count_users",
        Value::Null,
        &[text(strategy), site_id],
    );
    if !matches!(pre, Value::Null) {
        return Ok(pre);
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}usermeta INNER JOIN {prefix}users ON user_id = ID WHERE meta_key = '{prefix}capabilities'"
    ))?;
    let mut avail = PhpArray::new();
    let total;
    if strategy == b"time" {
        let (roles, _) =
            wprs_auth::roles::all(ctx).map_err(|e| RestError::Unsupported(e.to_string()))?;
        total = rows.len() as i64;
        for (role, _) in roles.iter() {
            let role = match role {
                Key::Int(i) => i.to_string().into_bytes(),
                Key::String(s) => s.clone(),
            };
            // `meta_value LIKE '%"role"%'` (case-insensitive collation).
            let needle: Vec<u8> = [b"\"".as_slice(), &role, b"\""]
                .concat()
                .to_ascii_lowercase();
            let count = rows
                .iter()
                .filter(|raw| {
                    let hay = raw.to_ascii_lowercase();
                    hay.windows(needle.len()).any(|w| w == needle.as_slice())
                })
                .count() as i64;
            if count > 0 {
                avail.insert(key(&role), Value::Int(count));
            }
        }
        let none = rows
            .iter()
            .filter(|raw| raw.as_slice() == b"a:0:{}" || raw.as_slice() == b"[]")
            .count() as i64;
        avail.insert(key(b"none"), Value::Int(none));
    } else {
        // The caps of every user, unserialized.
        let users = ctx.query_column(&format!(
            "SELECT meta_value FROM {prefix}usermeta WHERE meta_key = '{prefix}capabilities'"
        ))?;
        total = users.len() as i64;
        avail.insert(key(b"none"), Value::Int(0));
        for raw in &users {
            let Value::Array(caps) = wprs_php::decode_stored(raw) else {
                continue;
            };
            if caps.is_empty() {
                let none = avail.get(&key(b"none")).map_or(0, Value::to_int);
                avail.insert(key(b"none"), Value::Int(none + 1));
            }
            for (role, _) in caps.iter() {
                let slot = match role {
                    Key::Int(i) => Key::Int(*i),
                    Key::String(s) => key(s),
                };
                let n = avail.get(&slot).map_or(0, Value::to_int);
                avail.insert(slot, Value::Int(n + 1));
            }
        }
    }
    let mut result = PhpArray::new();
    result.insert(key(b"total_users"), Value::Int(total));
    result.insert(key(b"avail_roles"), Value::Array(avail));
    Ok(Value::Array(result))
}
