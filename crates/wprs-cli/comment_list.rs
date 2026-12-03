//! `wp comment list` (Comment_Command::list_, WP-CLI 2.11.0) over
//! WP_Comment_Query::get_comment_ids for the query vars that need no meta
//! query, hierarchy or filters.

use super::comment::{comment_item, query_error};
use super::format::{Formatter, out, truthy};
use super::{Arg, Assoc, Cli, Halt, unsupported};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

/// Comment_Command::$obj_fields.
const FIELDS: &[&str] = &[
    "comment_ID",
    "comment_post_ID",
    "comment_date",
    "comment_approved",
    "comment_author",
    "comment_author_email",
];

/// WP_Comment_Query::parse_orderby's allowed keys without a meta query.
const ORDERBY_KEYS: &[&str] = &[
    "comment_agent",
    "comment_approved",
    "comment_author",
    "comment_author_email",
    "comment_author_IP",
    "comment_author_url",
    "comment_content",
    "comment_date",
    "comment_date_gmt",
    "comment_ID",
    "comment_karma",
    "comment_parent",
    "comment_post_ID",
    "comment_type",
    "user_id",
];

/// The query vars this port reads; any other `--<field>` fails explicitly.
const QUERY_VARS: &[&str] = &[
    "author_email",
    "author_url",
    "author__in",
    "author__not_in",
    "comment__in",
    "comment__not_in",
    "karma",
    "meta_compare",
    "meta_compare_key",
    "meta_key",
    "meta_type",
    "meta_type_key",
    "meta_value",
    "number",
    "offset",
    "order",
    "orderby",
    "paged",
    "parent",
    "parent__in",
    "parent__not_in",
    "post_author",
    "post_author__in",
    "post_author__not_in",
    "post_id",
    "post_name",
    "post_parent",
    "post_status",
    "post_type",
    "post__in",
    "post__not_in",
    "search",
    "status",
    "type",
    "type__in",
    "type__not_in",
    "user_id",
];

/// A query var as WP_Comment_Query sees it after
/// process_csv_arguments_to_arrays.
enum Var {
    Str(String),
    List(Vec<String>),
}

impl Var {
    /// PHP `empty()`.
    fn is_empty(&self) -> bool {
        match self {
            Var::Str(s) => !truthy(s),
            Var::List(l) => l.is_empty(),
        }
    }
    /// `(array) $value`.
    fn to_list(&self) -> Vec<String> {
        match self {
            Var::Str(s) => vec![s.clone()],
            Var::List(l) => l.clone(),
        }
    }
    fn scalar(&self, name: &str) -> Result<&str, Halt> {
        match self {
            Var::Str(s) => Ok(s),
            Var::List(_) => Err(unsupported(format_args!(
                "wp comment list --{name} as a list"
            ))),
        }
    }
}

/// `(string)` of a flag or value.
fn arg_text(arg: &Arg) -> String {
    match arg {
        Arg::Str(s) => s.clone(),
        Arg::Bool(true) => "1".into(),
        Arg::Bool(false) => String::new(),
    }
}

fn int(s: &str) -> i64 {
    Value::String(s.as_bytes().to_vec()).to_int()
}

/// `$wpdb->prepare( '%s', $value )`.
fn quote(s: &str) -> String {
    format!(
        "'{}'",
        String::from_utf8_lossy(&wprs_db::esc_sql(s.as_bytes()))
    )
}

/// wp_parse_id_list over an exploded list.
fn id_list(values: &[String]) -> String {
    let mut ids: Vec<i64> = Vec::new();
    for value in values {
        for part in value
            .split(|c: char| c == ',' || c.is_ascii_whitespace())
            .filter(|p| !p.is_empty())
        {
            let id = int(part).saturating_abs();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    // An empty list still gives `IN (  )` in PHP; keep the source's SQL.
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// wp_parse_list on a string: split on commas and whitespace, drop empties.
fn parse_list(s: &str) -> Vec<String> {
    s.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Comment_Command::list_.
pub(super) fn list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut formatter = Formatter::new(assoc, FIELDS).prefix("comment");
    let format = formatter.format().to_string();
    let mut vars: Vec<(String, Var)> = Vec::new();
    for (key, arg) in assoc.iter() {
        match key.as_str() {
            "format" | "field" => continue,
            // WP_Comment_Query reads `fields` only for 'ids'.
            "fields" => {
                if arg_text(arg) == "ids" {
                    return Err(unsupported("wp comment list --fields=ids"));
                }
                continue;
            }
            "count" if format == "count" => continue,
            _ => {}
        }
        if !QUERY_VARS.contains(&key.as_str()) {
            return Err(unsupported(format_args!("wp comment list --{key}")));
        }
        let text = arg_text(arg);
        // process_csv_arguments_to_arrays: keys holding "__" are exploded.
        let var = if key.contains("__") {
            Var::List(text.split(',').map(str::to_string).collect())
        } else {
            Var::Str(text)
        };
        vars.push((key.clone(), var));
    }
    let get = |name: &str| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v);
    let count = format == "count";

    let prefix = cli.ctx.table_prefix();
    let comments = format!("{prefix}comments");
    let posts = format!("{prefix}posts");
    let mut meta_qv = PhpArray::new();
    for name in [
        "meta_key",
        "meta_value",
        "meta_compare",
        "meta_type",
        "meta_compare_key",
        "meta_type_key",
    ] {
        if let Some(v) = get(name) {
            let s = v.scalar(name)?;
            meta_qv.insert(
                Key::from_bytes(name.as_bytes().to_vec()),
                Value::String(s.as_bytes().to_vec()),
            );
        }
    }
    let meta_key = get("meta_key")
        .map(|v| v.scalar("meta_key"))
        .transpose()?
        .unwrap_or("");
    let mut meta_query =
        wprs_query::meta_query::MetaQuery::parse_query_vars(&meta_qv).map_err(query_error)?;
    let meta_sql = meta_query
        .get_sql(&mut cli.ctx, "comment", &comments, "comment_ID")
        .map_err(query_error)?;
    let mut where_: Vec<String> = Vec::new();

    // comment_approved clauses.
    let statuses = match get("status") {
        Some(v) => match v {
            Var::Str(s) => parse_list(s),
            Var::List(_) => unreachable!("status holds no `__`"),
        },
        None => vec!["all".into()],
    };
    let statuses = if statuses.is_empty() {
        vec!["all".into()]
    } else {
        statuses
    };
    if !statuses.iter().any(|s| s == "any") {
        let clauses: Vec<String> = statuses
            .iter()
            .map(|status| match status.as_str() {
                "hold" => "comment_approved = '0'".to_string(),
                "approve" => "comment_approved = '1'".to_string(),
                "all" | "" => "( comment_approved = '0' OR comment_approved = '1' )".to_string(),
                other => format!("comment_approved = {}", quote(other)),
            })
            .collect();
        where_.push(format!("( {} )", clauses.join(" OR ")));
    }

    let order = match get("order") {
        Some(v) if v.scalar("order")?.eq_ignore_ascii_case("ASC") => "ASC",
        None => "DESC",
        Some(_) => "DESC",
    };
    let orderby_text = match get("orderby") {
        Some(v) => v.scalar("orderby")?.to_string(),
        None => String::new(),
    };
    let orderby = if orderby_text == "none" {
        String::new()
    } else if truthy(&orderby_text) {
        let mut clauses: Vec<String> = Vec::new();
        let mut found_id = false;
        for value in orderby_text.split([',', ' ', '\t', '\n', '\r', '\x0b', '\x0c']) {
            if !truthy(value) {
                continue;
            }
            if matches!(value, "comment_ID" | "comment__in") {
                found_id = true;
            }
            if value == "comment__in" {
                let list = get("comment__in")
                    .map(|v| id_list(&v.to_list()))
                    .unwrap_or_default();
                clauses.push(format!("FIELD( {comments}.comment_ID, {list} )"));
                continue;
            }
            if !meta_key.is_empty() && (value == meta_key || value == "meta_value") {
                clauses.push(format!("{prefix}commentmeta.meta_value {order}"));
                continue;
            }
            if !meta_key.is_empty() && value == "meta_value_num" {
                clauses.push(format!("{prefix}commentmeta.meta_value+0 {order}"));
                continue;
            }
            if ORDERBY_KEYS.contains(&value) {
                clauses.push(format!("{comments}.{value} {order}"));
            }
        }
        if clauses.is_empty() {
            clauses.push(format!("{comments}.comment_date_gmt {order}"));
        }
        if !found_id {
            // Inherit a comment_date(_gmt) clause's order, else DESC (the
            // source's str_contains( 'ASC', $clause ) argument order).
            let id_order = clauses
                .iter()
                .find_map(|c| {
                    let at = c.find("comment_date")?;
                    let rest = c[at + "comment_date".len()..].trim_start_matches("_gmt");
                    rest.strip_prefix(' ')
                        .and_then(|r| ["ASC", "DESC"].into_iter().find(|o| r.starts_with(o)))
                })
                .unwrap_or("DESC");
            clauses.push(format!("{comments}.comment_ID {id_order}"));
        }
        clauses.join(", ")
    } else {
        format!("{comments}.comment_date_gmt {order}")
    };

    let absint = |name: &str| -> Result<u64, Halt> {
        Ok(match get(name) {
            Some(v) => int(v.scalar(name)?).unsigned_abs(),
            None => 0,
        })
    };
    let number = absint("number")?;
    let offset = absint("offset")?;
    let paged = match get("paged") {
        Some(v) => int(v.scalar("paged")?).unsigned_abs(),
        None => 1,
    };
    let limits = if number == 0 {
        String::new()
    } else if offset != 0 {
        format!("LIMIT {offset},{number}")
    } else if paged == 0 {
        return Err(unsupported(
            "wp comment list --paged=0 (negative LIMIT in PHP)",
        ));
    } else {
        format!("LIMIT {},{number}", number * (paged - 1))
    };

    let post_id = absint("post_id")?;
    if post_id != 0 {
        where_.push(format!("comment_post_ID = {post_id}"));
    }
    for (name, sql) in [
        ("comment__in", format!("{comments}.comment_ID IN")),
        ("comment__not_in", format!("{comments}.comment_ID NOT IN")),
        ("parent__in", "comment_parent IN".into()),
        ("parent__not_in", "comment_parent NOT IN".into()),
        ("post__in", "comment_post_ID IN".into()),
        ("post__not_in", "comment_post_ID NOT IN".into()),
    ] {
        if let Some(v) = get(name).filter(|v| !v.is_empty()) {
            where_.push(format!("{sql} ( {} )", id_list(&v.to_list())));
        }
    }
    for (name, column) in [
        ("author_email", "comment_author_email"),
        ("author_url", "comment_author_url"),
    ] {
        if let Some(v) = get(name) {
            let v = v.scalar(name)?;
            if !v.is_empty() {
                where_.push(format!("{column} = {}", quote(v)));
            }
        }
    }
    if let Some(v) = get("karma") {
        let v = v.scalar("karma")?;
        if !v.is_empty() {
            where_.push(format!("comment_karma = {}", int(v)));
        }
    }

    // comment_type: 'type', 'type__in', 'type__not_in'.
    let mut types_in: Vec<String> = Vec::new();
    for name in ["type", "type__in"] {
        match get(name) {
            Some(v) => types_in.extend(v.to_list()),
            // (array) '' and (array) array().
            None if name == "type" => types_in.push(String::new()),
            None => {}
        }
    }
    let mut types_not_in = get("type__not_in").map(Var::to_list).unwrap_or_default();
    if !types_in.iter().any(|t| t == "all" || t == "note")
        && !types_not_in.iter().any(|t| t == "note")
    {
        types_not_in.push("note".into());
    }
    for (operator, raw) in [("IN", types_in), ("NOT IN", types_not_in)] {
        let mut seen: Vec<String> = Vec::new();
        let mut sql: Vec<String> = Vec::new();
        for kind in raw {
            if seen.contains(&kind) {
                continue;
            }
            seen.push(kind.clone());
            match kind.as_str() {
                "" | "all" => {}
                "comment" | "comments" => sql.extend(["''".to_string(), "'comment'".to_string()]),
                "pings" => sql.extend(["'pingback'".to_string(), "'trackback'".to_string()]),
                other => sql.push(quote(other)),
            }
        }
        if !sql.is_empty() {
            where_.push(format!("comment_type {operator} ({})", sql.join(", ")));
        }
    }

    if let Some(v) = get("parent") {
        let v = v.scalar("parent")?;
        if !v.is_empty() {
            where_.push(format!("comment_parent = {}", int(v)));
        }
    }
    if let Some(v) = get("user_id") {
        let v = v.scalar("user_id")?;
        if !v.is_empty() {
            where_.push(format!("user_id = {}", int(v)));
        }
    }
    if let Some(v) = get("search") {
        let search = v.scalar("search")?;
        if !search.is_empty() {
            // get_search_sql: '%' . esc_like( $search ) . '%' on each column.
            let mut like = String::from("%");
            for c in search.chars() {
                if matches!(c, '_' | '%' | '\\') {
                    like.push('\\');
                }
                like.push(c);
            }
            like.push('%');
            let like = quote(&like);
            let searches: Vec<String> = [
                "comment_author",
                "comment_author_email",
                "comment_author_url",
                "comment_author_IP",
                "comment_content",
            ]
            .iter()
            .map(|c| format!("{c} LIKE {like}"))
            .collect();
            where_.push(format!("({})", searches.join(" OR ")));
        }
    }

    let mut join_posts = false;
    for name in ["post_author", "post_name", "post_parent"] {
        if let Some(v) = get(name) {
            let v = v.scalar(name)?;
            if truthy(v) {
                join_posts = true;
                where_.push(format!(" {posts}.{name} IN ({})", quote(v)));
            }
        }
    }
    for name in ["post_status", "post_type"] {
        if let Some(v) = get(name) {
            let v = v.scalar(name)?;
            if truthy(v) {
                let values: Vec<&str> = v.split(',').collect();
                if values.contains(&"any") {
                    continue;
                }
                join_posts = true;
                let values: Vec<String> = values.into_iter().map(quote).collect();
                where_.push(format!(" {posts}.{name} IN ({})", values.join(",")));
            }
        }
    }
    for (name, sql) in [
        ("author__in", "user_id IN"),
        ("author__not_in", "user_id NOT IN"),
        ("post_author__in", "post_author IN"),
        ("post_author__not_in", "post_author NOT IN"),
    ] {
        if let Some(v) = get(name).filter(|v| !v.is_empty()) {
            if name.starts_with("post_") {
                join_posts = true;
            }
            where_.push(format!("{sql} ( {} )", id_list(&v.to_list())));
        }
    }

    let mut join = if join_posts {
        format!("JOIN {posts} ON {posts}.ID = {comments}.comment_post_ID")
    } else {
        String::new()
    };
    let mut groupby = String::new();
    if !meta_sql.join.is_empty() || !meta_sql.where_.is_empty() {
        join.push_str(&meta_sql.join);
        let stripped = meta_sql.where_.trim_start();
        let stripped = stripped
            .strip_prefix("AND")
            .map(str::trim_start)
            .unwrap_or(stripped);
        if !stripped.is_empty() {
            where_.push(stripped.to_string());
        }
        if !count {
            groupby = format!("GROUP BY {comments}.comment_ID");
        }
    }
    let where_ = if where_.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_.join(" AND "))
    };
    let orderby = if orderby.is_empty() {
        String::new()
    } else {
        format!("ORDER BY {orderby}")
    };
    let fields = if count {
        "COUNT(*)".to_string()
    } else {
        format!("{comments}.comment_ID")
    };
    let sql =
        format!("SELECT  {fields} FROM {comments} {join} {where_} {groupby} {orderby} {limits}");
    let column = cli
        .ctx
        .query_column(&sql)
        .map_err(|e| super::error(&format!("wprs: the comment query failed: {e}")))?;
    if count {
        let n = column
            .first()
            .map_or(0, |v| int(&String::from_utf8_lossy(v)));
        out(n.to_string().as_bytes());
        return Ok(());
    }
    let ids: Vec<i64> = column
        .iter()
        .map(|v| int(&String::from_utf8_lossy(v)))
        .collect();
    if format == "ids" {
        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    wprs_query::cache::prime_comment_caches(&mut cli.ctx, &ids).map_err(query_error)?;
    let mut items = Vec::new();
    for id in ids {
        if let Some(row) = super::comment::get_comment(cli, id)? {
            items.push(comment_item(cli, &row)?);
        }
    }
    formatter.display_items(cli, items)
}
