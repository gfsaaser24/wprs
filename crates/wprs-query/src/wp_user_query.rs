//! wp-includes/class-wp-user-query.php: fill_query_vars, prepare_query,
//! query, parse_orderby, parse_order and get_search_sql on a single site
//! (blog_id 1), for `fields` 'all' or 'ID' (the IDs of the matching users).
//! The query hooks fire without the query object (callbacks cannot change
//! the query vars); `users_pre_query` results refuse.
//!
//! The role and capability clauses and the deprecated `who=authors` clause
//! are assigned to WP_Meta_Query::$queries unsanitized, as in PHP: the
//! re-parse after each assignment finds no `meta_*` variables and returns
//! early, so `has_or_relation` keeps its earlier value and no DISTINCT is
//! added for them.
use crate::meta_query::MetaQuery;
use crate::{QueryContext, QueryError, sql_text};
use wprs_php::{Key, PhpArray, Value};

/// The matching user IDs (in query order) and FOUND_ROWS() when counted.
#[derive(Debug, Clone, Default)]
pub struct UserQueryResult {
    pub ids: Vec<i64>,
    pub total: i64,
    /// The SELECT statement, as `$this->request` holds it.
    pub request: String,
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn get<'a>(array: &'a PhpArray, name: &str) -> &'a Value {
    array.get(&key(name)).unwrap_or(&Value::Null)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// PHP string conversion of a scalar; arrays refuse.
fn scalar(value: &Value, what: &'static str) -> Result<Vec<u8>, QueryError> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => Err(QueryError::Unsupported(what)),
    }
}

/// The values of an array (or `(array)` of a scalar), in order.
fn as_list(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    }
}

/// array_map( 'esc_sql', $list ) joined with "','".
fn esc_join(value: &Value, what: &'static str) -> Result<String, QueryError> {
    let Value::Array(list) = value else {
        return Err(QueryError::Unsupported(what));
    };
    let mut out = Vec::new();
    for (_, v) in list.iter() {
        out.push(sql_text(&wprs_db::esc_sql(&scalar(v, what)?))?);
    }
    Ok(out.join("','"))
}

/// wpdb::prepare( '%s', $text ).
fn quote(text: &[u8]) -> Result<String, QueryError> {
    Ok(format!("'{}'", sql_text(&wprs_db::esc_sql(text))?))
}

/// wp_parse_id_list.
fn parse_id_list(value: &Value) -> Result<Vec<i64>, QueryError> {
    let items: Vec<Value> = match value {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        Value::String(s) => s
            .split(|c| matches!(c, b',' | b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
            .filter(|p| !p.is_empty())
            .map(|p| Value::String(p.to_vec()))
            .collect(),
        Value::Int(_) => vec![value.clone()],
        _ => return Err(QueryError::Unsupported("non-list user ID lists")),
    };
    let mut out = Vec::new();
    for item in items {
        if matches!(item, Value::Array(_)) {
            return Err(QueryError::Unsupported("nested user ID lists"));
        }
        let id = item.to_int().unsigned_abs() as i64;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

/// array_unique over string-like values (first occurrence kept).
fn unique(values: Vec<Value>) -> Result<Vec<Vec<u8>>, QueryError> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for v in values {
        let s = scalar(&v, "non-scalar role names")?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out)
}

fn trim(bytes: &[u8]) -> &[u8] {
    let ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = bytes.iter().position(|c| !ws(c)).unwrap_or(bytes.len());
    let end = bytes.iter().rposition(|c| !ws(c)).map_or(start, |i| i + 1);
    &bytes[start..end]
}

/// is_numeric() for a PHP string.
fn is_numeric(text: &[u8]) -> bool {
    Value::String(text.to_vec()).numeric_value().is_some()
}

/// WP_User_Query::parse_order.
fn parse_order(order: &Value) -> &'static str {
    match order {
        Value::String(s) if !s.is_empty() && s != b"0" && s.eq_ignore_ascii_case(b"ASC") => "ASC",
        _ => "DESC",
    }
}

/// A `"<role>"` LIKE clause on the capabilities meta.
fn cap_clause(cap_key: &str, role: &[u8], compare: &str) -> Value {
    let mut clause = PhpArray::new();
    clause.insert(key("key"), text(cap_key));
    clause.insert(
        key("value"),
        Value::String([b"\"".as_slice(), role, b"\""].concat()),
    );
    clause.insert(key("compare"), text(compare));
    Value::Array(clause)
}

fn push(array: &mut PhpArray, value: Value) {
    let next = array
        .iter()
        .filter_map(|(k, _)| match k {
            Key::Int(n) => Some(*n + 1),
            Key::String(_) => None,
        })
        .max()
        .unwrap_or(0)
        .max(0);
    array.insert(Key::Int(next), value);
}

fn relation(name: &str) -> PhpArray {
    let mut array = PhpArray::new();
    array.insert(key("relation"), text(name));
    array
}

/// `$this->meta_query->queries = ...` followed by the no-op re-parse.
fn append_queries(meta: &mut MetaQuery, extra: Value) {
    if meta.queries.is_empty() {
        meta.queries = match extra {
            Value::Array(a) => a,
            other => {
                let mut a = PhpArray::new();
                a.insert(Key::Int(0), other);
                a
            }
        };
    } else {
        let mut pair = PhpArray::new();
        pair.insert(Key::Int(0), Value::Array(meta.queries.clone()));
        pair.insert(Key::Int(1), extra);
        let mut outer = relation("AND");
        outer.insert(Key::Int(0), Value::Array(pair));
        meta.queries = outer;
    }
}

/// `WP_User_Query::fill_query_vars( $args )` on a single site: `wp_parse_args`
/// over the defaults.
pub fn fill_query_vars(args: &PhpArray) -> PhpArray {
    let mut qv = PhpArray::new();
    let empty = || Value::Array(PhpArray::new());
    for (name, value) in [
        ("blog_id", Value::Int(1)),
        ("role", text("")),
        ("role__in", empty()),
        ("role__not_in", empty()),
        ("capability", text("")),
        ("capability__in", empty()),
        ("capability__not_in", empty()),
        ("meta_key", text("")),
        ("meta_value", text("")),
        ("meta_compare", text("")),
        ("include", empty()),
        ("exclude", empty()),
        ("search", text("")),
        ("search_columns", empty()),
        ("orderby", text("login")),
        ("order", text("ASC")),
        ("offset", text("")),
        ("number", text("")),
        ("paged", Value::Int(1)),
        ("count_total", Value::Bool(true)),
        ("fields", text("all")),
        ("who", text("")),
        ("has_published_posts", Value::Null),
        ("nicename", text("")),
        ("nicename__in", empty()),
        ("nicename__not_in", empty()),
        ("login", text("")),
        ("login__in", empty()),
        ("login__not_in", empty()),
        ("cache_results", Value::Bool(true)),
    ] {
        qv.insert(key(name), value);
    }
    for (k, v) in args.iter() {
        qv.insert(k.clone(), v.clone());
    }
    qv
}

/// new WP_User_Query( $args ) on the current (only) site.
pub fn query<C: QueryContext>(ctx: &mut C, args: &PhpArray) -> Result<UserQueryResult, QueryError> {
    // `pre_get_users` (the query object by reference; its query vars are
    // filled again afterwards, which this fill stands for).
    wprs_hooks::do_action(ctx, "pre_get_users", &[]);
    let mut qv = fill_query_vars(args);
    let prefix = ctx.table_prefix();
    let users = format!("{prefix}users");
    match get(&qv, "fields") {
        Value::String(f) if f == b"all" || f.eq_ignore_ascii_case(b"id") => {}
        _ => {
            return Err(QueryError::Unsupported(
                "WP_User_Query fields other than all or ID",
            ));
        }
    }
    let mut fields = format!("{users}.ID");
    if get(&qv, "count_total").to_bool() {
        fields = format!("SQL_CALC_FOUND_ROWS {fields}");
    }
    let mut from = format!("FROM {users}");
    let mut wheres = String::from("WHERE 1=1");
    let include = if get(&qv, "include").to_bool() {
        parse_id_list(get(&qv, "include"))?
    } else {
        Vec::new()
    };
    let mut blog_id = get(&qv, "blog_id").to_int().unsigned_abs();
    let published = get(&qv, "has_published_posts").clone();
    if published.to_bool() && blog_id != 0 {
        if matches!(published, Value::Bool(true)) {
            return Err(QueryError::Unsupported(
                "has_published_posts over the public post types",
            ));
        }
        let types = as_list(&published)
            .iter()
            .map(|t| quote(&scalar(t, "non-scalar post types")?))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        if blog_id != 1 {
            return Err(QueryError::Unsupported("user queries for other sites"));
        }
        let posts = format!("{prefix}posts");
        wheres.push_str(&format!(
            " AND {users}.ID IN ( SELECT DISTINCT {posts}.post_author FROM {posts} WHERE {posts}.post_status = 'publish' AND {posts}.post_type IN ( {types} ) )"
        ));
    }
    for (column, var) in [("user_nicename", "nicename"), ("user_login", "login")] {
        let value = get(&qv, var);
        if !matches!(value, Value::String(s) if s.is_empty()) {
            let value = scalar(value, "non-scalar user query fields")?;
            wheres.push_str(&format!(" AND {column} = {}", quote(&value)?));
        }
        for (suffix, op) in [("__in", "IN"), ("__not_in", "NOT IN")] {
            let list = get(&qv, &format!("{var}{suffix}"));
            if list.to_bool() {
                let joined = esc_join(list, "non-array user query lists")?;
                wheres.push_str(&format!(" AND {column} {op} ( '{joined}' )"));
            }
        }
    }
    // Meta query.
    let mut meta = MetaQuery::parse_query_vars(&qv)?;
    if matches!(get(&qv, "who"), Value::String(s) if s == b"authors") && blog_id != 0 {
        let mut who = PhpArray::new();
        who.insert(key("key"), text(&format!("{prefix}user_level")));
        who.insert(key("value"), Value::Int(0));
        who.insert(key("compare"), text("!="));
        qv.insert(key("blog_id"), Value::Int(0));
        blog_id = 0;
        if meta.queries.is_empty() {
            let mut list = PhpArray::new();
            list.insert(Key::Int(0), Value::Array(who));
            meta.queries = list;
        } else {
            append_queries(&mut meta, Value::Array(who));
        }
    }
    // Roles.
    let roles: Vec<Value> = match get(&qv, "role") {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        Value::String(s) if !s.is_empty() && s != b"0" => s
            .split(|c| *c == b',')
            .map(|r| Value::String(trim(r).to_vec()))
            .collect(),
        _ => Vec::new(),
    };
    let mut role_in = as_list(get(&qv, "role__in"));
    let mut role_not_in = as_list(get(&qv, "role__not_in"));
    let wants_caps = ["capability", "capability__in", "capability__not_in"]
        .iter()
        .any(|n| get(&qv, n).to_bool());
    let available: PhpArray = if wants_caps {
        match wprs_options::get(ctx, &format!("{prefix}user_roles"), None)? {
            Value::Array(roles) => roles,
            _ => return Err(QueryError::Unsupported("a non-array user_roles option")),
        }
    } else {
        PhpArray::new()
    };
    let capabilities: Vec<Value> = match get(&qv, "capability") {
        v if !v.to_bool() => Vec::new(),
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        Value::String(s) => s
            .split(|c| *c == b',')
            .map(|r| Value::String(trim(r).to_vec()))
            .collect(),
        _ => Vec::new(),
    };
    let cap_in = if get(&qv, "capability__in").to_bool() {
        as_list(get(&qv, "capability__in"))
    } else {
        Vec::new()
    };
    let cap_not_in = if get(&qv, "capability__not_in").to_bool() {
        as_list(get(&qv, "capability__not_in"))
    } else {
        Vec::new()
    };
    let mut caps_with_roles: Vec<(Vec<u8>, Vec<Vec<u8>>)> = Vec::new();
    for (role, data) in available.iter() {
        let role = match role {
            Key::String(s) => s.clone(),
            Key::Int(n) => n.to_string().into_bytes(),
        };
        let role_caps: Vec<Vec<u8>> = match data {
            Value::Array(d) => match d.get(&key("capabilities")) {
                Some(Value::Array(caps)) => caps
                    .iter()
                    .filter(|(_, v)| v.to_bool())
                    .map(|(k, _)| match k {
                        Key::String(s) => s.clone(),
                        Key::Int(n) => n.to_string().into_bytes(),
                    })
                    .collect(),
                _ => {
                    return Err(QueryError::Unsupported(
                        "roles without a capabilities array",
                    ));
                }
            },
            _ => return Err(QueryError::Unsupported("non-array role data")),
        };
        // in_array( $cap, $role_caps, true ): string keys compare to string caps.
        let has = |cap: &Value| -> Result<bool, QueryError> {
            match cap {
                Value::String(c) => Ok(role_caps.iter().any(|rc| rc == c && !is_int_key(rc))),
                Value::Int(n) => Ok(role_caps
                    .iter()
                    .any(|rc| is_int_key(rc) && *rc == n.to_string().into_bytes())),
                _ => Err(QueryError::Unsupported("non-scalar capability names")),
            }
        };
        for cap in &capabilities {
            if has(cap)? {
                let name = scalar(cap, "non-scalar capability names")?;
                match caps_with_roles.iter_mut().find(|(c, _)| *c == name) {
                    Some((_, list)) => list.push(role.clone()),
                    None => caps_with_roles.push((name, vec![role.clone()])),
                }
                break;
            }
        }
        for cap in &cap_in {
            if has(cap)? {
                role_in.push(Value::String(role.clone()));
                break;
            }
        }
        for cap in &cap_not_in {
            if has(cap)? {
                role_not_in.push(Value::String(role.clone()));
                break;
            }
        }
    }
    role_in.extend(cap_in);
    role_not_in.extend(cap_not_in);
    let roles = unique(roles)?;
    let role_in = unique(role_in)?;
    let role_not_in = unique(role_not_in)?;
    let cap_key = format!("{prefix}capabilities");
    if blog_id != 0 && !capabilities.is_empty() {
        let mut clauses = relation("AND");
        for cap in &capabilities {
            let cap = scalar(cap, "non-scalar capability names")?;
            let mut clause = relation("OR");
            push(&mut clause, cap_clause(&cap_key, &cap, "LIKE"));
            if let Some((_, roles)) = caps_with_roles.iter().find(|(c, _)| *c == cap) {
                for role in roles {
                    push(&mut clause, cap_clause(&cap_key, role, "LIKE"));
                }
            }
            push(&mut clauses, Value::Array(clause));
        }
        if meta.queries.is_empty() {
            push(&mut meta.queries, Value::Array(clauses));
        } else {
            let mut wrapped = PhpArray::new();
            wrapped.insert(Key::Int(0), Value::Array(clauses));
            append_queries(&mut meta, Value::Array(wrapped));
        }
    }
    if blog_id != 0 && (!roles.is_empty() || !role_in.is_empty() || !role_not_in.is_empty()) {
        let mut role_queries = PhpArray::new();
        for (list, rel, compare) in [
            (&roles, "AND", "LIKE"),
            (&role_in, "OR", "LIKE"),
            (&role_not_in, "AND", "NOT LIKE"),
        ] {
            if list.is_empty() {
                continue;
            }
            let mut clauses = relation(rel);
            for role in list {
                push(&mut clauses, cap_clause(&cap_key, role, compare));
            }
            push(&mut role_queries, Value::Array(clauses));
        }
        role_queries.insert(key("relation"), text("AND"));
        append_queries(&mut meta, Value::Array(role_queries));
    }
    if !meta.queries.is_empty() {
        let sql = meta.get_sql(ctx, "user", &users, "ID")?;
        from.push_str(&sql.join);
        wheres.push_str(&sql.where_);
        if meta.has_or_relation() {
            fields = format!("DISTINCT {fields}");
        }
    }
    // Sorting.
    let order_text = scalar(get(&qv, "order"), "non-scalar orders")?.to_ascii_uppercase();
    qv.insert(key("order"), Value::String(order_text.clone()));
    let order = parse_order(&Value::String(order_text));
    let orderby = get(&qv, "orderby").clone();
    let ordersby: Vec<(Value, Value)> = if !orderby.to_bool() {
        vec![(text("user_login"), text(order))]
    } else if let Value::Array(list) = &orderby {
        list.iter()
            .filter(|(_, v)| v.to_bool())
            .map(|(k, v)| match k {
                Key::Int(_) => (v.clone(), text(order)),
                Key::String(s) => (Value::String(s.clone()), v.clone()),
            })
            .collect()
    } else {
        // preg_split( '/[,\s]+/' ) keeps empty pieces, which `! $_value` skips.
        scalar(&orderby, "non-scalar orderby")?
            .split(|c| matches!(c, b',' | b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
            .filter(|p| !p.is_empty() && *p != b"0")
            .map(|p| (Value::String(p.to_vec()), text(order)))
            .collect()
    };
    let mut orderby_array: Vec<String> = Vec::new();
    for (field, field_order) in ordersby {
        let field = scalar(&field, "non-scalar orderby")?;
        let parsed = parse_orderby(&qv, &meta, &users, &prefix, &field)?;
        if parsed.is_empty() {
            continue;
        }
        if field == b"nicename__in" || field == b"login__in" {
            orderby_array.push(parsed);
        } else {
            orderby_array.push(format!("{parsed} {}", parse_order(&field_order)));
        }
    }
    if orderby_array.is_empty() {
        orderby_array.push(format!("user_login {order}"));
    }
    let orderby_sql = format!("ORDER BY {}", orderby_array.join(", "));
    // Limit.
    let number = get(&qv, "number").to_int();
    let limit = if number > 0 {
        let offset = get(&qv, "offset");
        let start = if offset.to_bool() {
            offset.to_int()
        } else {
            number * (get(&qv, "paged").to_int() - 1)
        };
        format!("LIMIT {start}, {number}")
    } else {
        String::new()
    };
    // Search.
    let search = match get(&qv, "search") {
        Value::Null => Vec::new(),
        v => trim(&scalar(v, "non-scalar user searches")?).to_vec(),
    };
    if !search.is_empty() && search != b"0" {
        let leading = search.first() == Some(&b'*');
        let trailing = search.last() == Some(&b'*');
        let mut term = search.clone();
        if leading || trailing {
            let start = term.iter().position(|c| *c != b'*').unwrap_or(term.len());
            let end = term
                .iter()
                .rposition(|c| *c != b'*')
                .map_or(start, |e| e + 1);
            term = term[start..end].to_vec();
        }
        const VALID: [&str; 6] = [
            "ID",
            "user_login",
            "user_email",
            "user_url",
            "user_nicename",
            "display_name",
        ];
        let mut columns: Vec<&str> = Vec::new();
        let requested = get(&qv, "search_columns");
        if requested.to_bool() {
            for column in as_list(requested) {
                let column = scalar(&column, "non-scalar search columns")?;
                if let Some(valid) = VALID.iter().find(|v| v.as_bytes() == column.as_slice()) {
                    columns.push(valid);
                }
            }
        }
        if columns.is_empty() {
            columns = if term.contains(&b'@') {
                vec!["user_email"]
            } else if is_numeric(&term) {
                vec!["user_login", "ID"]
            } else if term.starts_with(b"http://") || term.starts_with(b"https://") {
                vec!["user_url"]
            } else {
                vec![
                    "user_login",
                    "user_url",
                    "user_email",
                    "user_nicename",
                    "display_name",
                ]
            };
        }
        let mut defaults = PhpArray::new();
        for column in &columns {
            push(&mut defaults, text(column));
        }
        let filtered = wprs_hooks::apply_filters(
            ctx,
            "user_search_columns",
            Value::Array(defaults),
            &[Value::String(term.clone())],
        );
        let Value::Array(filtered) = filtered else {
            return Err(QueryError::Unsupported(
                "non-array user_search_columns results",
            ));
        };
        let mut columns: Vec<Vec<u8>> = Vec::new();
        for (_, column) in filtered.iter() {
            columns.push(scalar(column, "non-scalar search columns")?);
        }
        let mut escaped = Vec::new();
        for c in &term {
            if matches!(c, b'_' | b'%' | b'\\') {
                escaped.push(b'\\');
            }
            escaped.push(*c);
        }
        let like = [
            if leading { b"%".as_slice() } else { b"" },
            &escaped,
            if trailing { b"%".as_slice() } else { b"" },
        ]
        .concat();
        let searches = columns
            .iter()
            .map(|column| {
                let name = sql_text(column)?;
                if column == b"ID" {
                    Ok(format!("{name} = {}", quote(&term)?))
                } else {
                    Ok(format!("{name} LIKE {}", quote(&like)?))
                }
            })
            .collect::<Result<Vec<_>, QueryError>>()?;
        wheres.push_str(&format!(" AND ({})", searches.join(" OR ")));
    }
    if !include.is_empty() {
        let ids: Vec<String> = include.iter().map(i64::to_string).collect();
        wheres.push_str(&format!(" AND {users}.ID IN ({})", ids.join(",")));
    } else if get(&qv, "exclude").to_bool() {
        let ids: Vec<String> = parse_id_list(get(&qv, "exclude"))?
            .iter()
            .map(i64::to_string)
            .collect();
        wheres.push_str(&format!(" AND {users}.ID NOT IN ({})", ids.join(",")));
    }
    if let Value::Array(dq) = get(&qv, "date_query")
        && !dq.is_empty()
    {
        return Err(QueryError::Unsupported("user date queries"));
    }
    let request = format!(
        "SELECT {fields}\n\t\t\t\t {from}\n\t\t\t\t {wheres}\n\t\t\t\t {orderby_sql}\n\t\t\t\t {limit}"
    );
    // `pre_user_query` ends prepare_query; query() asks `users_pre_query`
    // for short-circuited results first.
    wprs_hooks::do_action(ctx, "pre_user_query", &[]);
    if !matches!(
        wprs_hooks::apply_filters(ctx, "users_pre_query", Value::Null, &[]),
        Value::Null
    ) {
        return Err(QueryError::Unsupported("users_pre_query results"));
    }
    let ids = ctx
        .query_column(&request)?
        .into_iter()
        .map(|id| Value::String(id).to_int())
        .collect();
    let total = if get(&qv, "count_total").to_bool() {
        let found = match wprs_hooks::apply_filters(
            ctx,
            "found_users_query",
            text("SELECT FOUND_ROWS()"),
            &[],
        ) {
            Value::String(sql) => sql_text(&sql)?,
            _ => {
                return Err(QueryError::Unsupported(
                    "non-string found_users_query results",
                ));
            }
        };
        ctx.query_column(&found)?
            .first()
            .map_or(0, |n| Value::String(n.clone()).to_int())
    } else {
        0
    };
    Ok(UserQueryResult {
        ids,
        total,
        request,
    })
}

/// Whether PHP would have turned this array key into an integer.
fn is_int_key(text: &[u8]) -> bool {
    matches!(Key::from_bytes(text.to_vec()), Key::Int(_))
}

/// WP_User_Query::parse_orderby.
fn parse_orderby(
    qv: &PhpArray,
    meta: &MetaQuery,
    users: &str,
    prefix: &str,
    orderby: &[u8],
) -> Result<String, QueryError> {
    let name = String::from_utf8_lossy(orderby).into_owned();
    let meta_key = get(qv, "meta_key");
    Ok(match name.as_str() {
        "login" | "nicename" | "email" | "url" | "registered" => format!("user_{name}"),
        "user_login" | "user_nicename" | "user_email" | "user_url" | "user_registered" => name,
        "name" | "display_name" => "display_name".into(),
        "post_count" => return Err(QueryError::Unsupported("users ordered by post_count")),
        "ID" | "id" => "ID".into(),
        _ if name == "meta_value"
            || matches!(meta_key, Value::String(k) if k.as_slice() == orderby) =>
        {
            return Err(QueryError::Unsupported("users ordered by meta_value"));
        }
        "meta_value_num" => format!("{prefix}usermeta.meta_value+0"),
        "include" if get(qv, "include").to_bool() => {
            let ids: Vec<String> = parse_id_list(get(qv, "include"))?
                .iter()
                .map(i64::to_string)
                .collect();
            format!("FIELD( {users}.ID, {} )", ids.join(","))
        }
        "nicename__in" => format!(
            "FIELD( user_nicename, '{}' )",
            esc_join_or_empty(get(qv, "nicename__in"))?
        ),
        "login__in" => format!(
            "FIELD( user_login, '{}' )",
            esc_join_or_empty(get(qv, "login__in"))?
        ),
        _ => {
            if meta.clauses.iter().any(|(k, _)| k.as_bytes() == orderby) {
                return Err(QueryError::Unsupported("users ordered by a meta clause"));
            }
            String::new()
        }
    })
}

fn esc_join_or_empty(value: &Value) -> Result<String, QueryError> {
    match value {
        Value::Array(a) if a.is_empty() => Ok(String::new()),
        Value::Null => Err(QueryError::Unsupported("orderby lists without values")),
        v => esc_join(v, "non-array user query lists"),
    }
}

/// `WP_User_Query::generate_cache_key( $deprecated, $sql )`: `get_users:<md5>`
/// over the request with wpdb's placeholder escapes turned back into `%`.
pub fn generate_cache_key(request: &str) -> String {
    format!(
        "get_users:{}",
        wprs_php::functions::md5_hex(request.as_bytes())
    )
}

/// A `WP_User_Query` object's accessors: the public `$query_vars`, the
/// `results` and `total_users` compat fields, and the magic methods around
/// them. The query itself runs through [`query`].
#[derive(Debug, Clone)]
pub struct UserQueryObject {
    pub query_vars: PhpArray,
    results: Option<Value>,
    total_users: Option<i64>,
}

/// `E_USER_DEPRECATED`.
const E_USER_DEPRECATED: i64 = 16384;

impl UserQueryObject {
    /// `new WP_User_Query( $query )`: a non-empty query is prepared and run.
    pub fn new<C: QueryContext>(ctx: &mut C, query: &PhpArray) -> Result<Self, QueryError> {
        let mut object = Self {
            query_vars: PhpArray::new(),
            results: Some(Value::Null),
            total_users: Some(0),
        };
        if !query.is_empty() {
            object.query_vars = fill_query_vars(query);
            let result = self::query(ctx, query)?;
            let mut ids = PhpArray::new();
            for (i, id) in result.ids.iter().enumerate() {
                ids.insert(
                    Key::Int(i as i64),
                    Value::String(id.to_string().into_bytes()),
                );
            }
            object.results = Some(Value::Array(ids));
            object.total_users = Some(result.total);
        }
        Ok(object)
    }

    /// `WP_User_Query::get( $query_var )`.
    pub fn get(&self, query_var: &Value) -> Value {
        self.query_vars
            .get(&Key::from_bytes(query_var.to_string_bytes()))
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// `WP_User_Query::set( $query_var, $value )`.
    pub fn set(&mut self, query_var: &Value, value: Value) {
        self.query_vars
            .insert(Key::from_bytes(query_var.to_string_bytes()), value);
    }

    fn compat(name: &[u8]) -> bool {
        name == b"results" || name == b"total_users"
    }

    fn deprecated<C: QueryContext>(ctx: &mut C, method: &str, what: &str, name: &[u8]) {
        let message = format!(
            "{what} `{}` is not declared. {} a dynamic property is deprecated since version 6.4.0! Instead, declare the property on the class.",
            String::from_utf8_lossy(name),
            match method {
                "__get" => "Getting",
                "__set" => "Setting",
                "__isset" => "Checking `isset()` on",
                _ => "Unsetting",
            }
        );
        let _ = wprs_hooks::wp_trigger_error(
            ctx,
            format!("WP_User_Query::{method}").as_bytes(),
            message.as_bytes(),
            E_USER_DEPRECATED,
            false,
            |_, text| text.to_vec(),
        );
    }

    /// `WP_User_Query::__get( $name )`.
    pub fn magic_get<C: QueryContext>(&mut self, ctx: &mut C, name: &[u8]) -> Value {
        if Self::compat(name) {
            return if name == b"results" {
                self.results.clone().unwrap_or(Value::Null)
            } else {
                self.total_users.map_or(Value::Null, Value::Int)
            };
        }
        Self::deprecated(ctx, "__get", "The property", name);
        Value::Null
    }

    /// `WP_User_Query::__set( $name, $value )`.
    pub fn magic_set<C: QueryContext>(&mut self, ctx: &mut C, name: &[u8], value: Value) {
        if Self::compat(name) {
            if name == b"results" {
                self.results = Some(value);
            } else {
                self.total_users = Some(value.to_int());
            }
            return;
        }
        Self::deprecated(ctx, "__set", "The property", name);
    }

    /// `WP_User_Query::__isset( $name )`.
    pub fn magic_isset<C: QueryContext>(&mut self, ctx: &mut C, name: &[u8]) -> bool {
        if Self::compat(name) {
            let value = if name == b"results" {
                self.results.as_ref()
            } else {
                None
            };
            return if name == b"results" {
                value.is_some_and(|v| !matches!(v, Value::Null))
            } else {
                self.total_users.is_some()
            };
        }
        Self::deprecated(ctx, "__isset", "The property", name);
        false
    }

    /// `WP_User_Query::__unset( $name )`.
    pub fn magic_unset<C: QueryContext>(&mut self, ctx: &mut C, name: &[u8]) {
        if Self::compat(name) {
            if name == b"results" {
                self.results = None;
            } else {
                self.total_users = None;
            }
            return;
        }
        Self::deprecated(ctx, "__unset", "A property", name);
    }

    /// `WP_User_Query::__call( $name, $arguments )` for names other than
    /// `get_search_sql`, which returns false.
    pub fn magic_call(&self, name: &[u8]) -> Value {
        let _ = name;
        Value::Bool(false)
    }

    /// `WP_User_Query::get_cache_last_changed( $args )`: how many
    /// `last_changed` tokens the cache key mixes in (users, and posts when
    /// the query counts published posts or orders by `post_count`).
    pub fn cache_last_changed_groups(args: &PhpArray) -> Vec<&'static str> {
        let mut groups = vec!["users"];
        let orderby = get(args, "orderby");
        let ordersby: Vec<Vec<u8>> = if !orderby.to_bool() {
            vec![b"user_login".to_vec()]
        } else if let Value::Array(list) = orderby {
            list.iter().map(|(_, v)| v.to_string_bytes()).collect()
        } else {
            orderby
                .to_string_bytes()
                .split(|b| *b == b',' || b.is_ascii_whitespace())
                .filter(|part| !part.is_empty())
                .map(<[u8]>::to_vec)
                .collect()
        };
        if get(args, "has_published_posts").to_bool()
            || ordersby.iter().any(|o| o.as_slice() == b"post_count")
        {
            groups.push("posts");
        }
        groups
    }
}
