//! `wp term` (wp-cli/entity-command Term_Command, WP-CLI 2.11.0).
//!
//! list, get, create, update, delete, recount, generate and migrate.
//! `wp term meta` lives in `term_meta.rs`.

use super::format::{Formatter, arg_string, out, truthy};
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext as _, Row};

const BY: Param = Param {
    name: "by",
    desc: "Explicitly handle the term value as a slug or id.",
    options: &["slug", "id"],
    default: Some("id"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "term create",
        alias: None,
        synopsis: "<taxonomy> <term> [--slug=<slug>] [--description=<description>] [--parent=<term-id>] [--porcelain]",
        params: &[],
        run: Some(create),
    },
    Command {
        path: "term delete",
        alias: None,
        synopsis: "<taxonomy> <term>... [--by=<field>]",
        params: &[BY],
        run: Some(delete),
    },
    Command {
        path: "term generate",
        alias: None,
        synopsis: "<taxonomy> [--count=<number>] [--max_depth=<number>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["progress", "ids"],
            default: Some("progress"),
        }],
        run: Some(generate),
    },
    Command {
        path: "term get",
        alias: None,
        synopsis: "<taxonomy> <term> [--by=<field>] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[
            BY,
            Param {
                name: "format",
                desc: "Render output in a particular format.",
                options: &["table", "csv", "json", "yaml"],
                default: Some("table"),
            },
        ],
        run: Some(get),
    },
    Command {
        path: "term list",
        alias: None,
        synopsis: "<taxonomy>... [--<field>=<value>] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "ids", "json", "count", "yaml"],
            default: Some("table"),
        }],
        run: Some(list),
    },
    Command {
        path: "term meta",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "term migrate",
        alias: None,
        synopsis: "<term> [--by=<field>] [--from=<taxonomy>] [--to=<taxonomy>]",
        params: &[BY],
        run: Some(migrate),
    },
    Command {
        path: "term recount",
        alias: None,
        synopsis: "<taxonomy>...",
        params: &[],
        run: Some(recount),
    },
    Command {
        path: "term update",
        alias: None,
        synopsis: "<taxonomy> <term> [--by=<field>] [--name=<name>] [--slug=<slug>] [--description=<description>] [--parent=<term-id>]",
        params: &[BY],
        run: Some(update),
    },
];

/// Term_Command::$fields.
const FIELDS: &[&str] = &[
    "term_id",
    "term_taxonomy_id",
    "name",
    "slug",
    "description",
    "parent",
    "count",
];

/// WP_Term's properties in declaration order; sanitize_term( 'raw' ) casts
/// the int fields.
const TERM_VARS: &[&str] = &[
    "term_id",
    "name",
    "slug",
    "term_group",
    "term_taxonomy_id",
    "taxonomy",
    "description",
    "parent",
    "count",
];

pub(super) fn query_error(e: wprs_query::QueryError) -> Halt {
    match e {
        wprs_query::QueryError::Unsupported(what) => unsupported(format_args!("{what}")),
        e => super::error(&format!("wprs: the term query failed: {e}")),
    }
}

pub(super) fn rest_error(e: wprs_rest::RestError) -> Halt {
    match e {
        wprs_rest::RestError::Unsupported(part) => unsupported(part),
        wprs_rest::RestError::Database => super::error("wprs: the term write failed."),
    }
}

fn text(row: &Row, name: &str) -> Vec<u8> {
    super::post::row_text(row, name).to_vec()
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

/// get_object_vars( WP_Term ) plus the `url` WP-CLI adds.
fn term_vars(cli: &mut Cli, row: &Row) -> Result<PhpArray, Halt> {
    let mut vars = wp_term_vars(row);
    let url = wprs_feeds::permalinks::get_term_link(&mut cli.ctx, row)
        .map_err(|e| unsupported(format_args!("get_term_link here ({e})")))?;
    vars.insert(Key::from_bytes(b"url".to_vec()), Value::String(url));
    Ok(vars)
}

/// get_object_vars( WP_Term ) of a raw term.
pub(super) fn wp_term_vars(row: &Row) -> PhpArray {
    let mut vars = PhpArray::new();
    for name in TERM_VARS {
        let bytes = text(row, name);
        let value = if matches!(
            *name,
            "term_id" | "term_group" | "term_taxonomy_id" | "parent" | "count"
        ) {
            Value::Int(int(&bytes))
        } else {
            Value::String(bytes)
        };
        vars.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    vars.insert(
        Key::from_bytes(b"filter".to_vec()),
        Value::String(b"raw".to_vec()),
    );
    vars
}

fn slug_error(e: wprs_formatting::escaping::EscapeError<()>) -> Halt {
    match e {
        wprs_formatting::escaping::EscapeError::Unsupported(part) => unsupported(part),
        wprs_formatting::escaping::EscapeError::Context(()) => unsupported("sanitize_title here"),
    }
}

fn taxonomy_exists(name: &str) -> bool {
    wprs_model::registry::taxonomy(name.as_bytes()).is_some()
}

fn sql_list(values: &[String]) -> String {
    values
        .iter()
        .map(|v| {
            format!(
                "'{}'",
                String::from_utf8_lossy(&wprs_db::esc_sql(v.as_bytes()))
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// wp_parse_id_list.
fn parse_id_list(list: &str) -> Vec<i64> {
    let mut ids = Vec::new();
    for part in list
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
    {
        let id = int(part.as_bytes()).saturating_abs();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// get_term( (int) $id, $taxonomy ).
fn get_term(cli: &mut Cli, id: i64, taxonomy: &str) -> Result<Option<Row>, Halt> {
    wprs_query::cache::get_term(&mut cli.ctx, id, Some(taxonomy)).map_err(query_error)
}

/// get_term_by( $field, $value, $taxonomy ) for 'id' and 'slug'.
pub(super) fn get_term_by(
    cli: &mut Cli,
    by: &str,
    value: &str,
    taxonomy: &str,
) -> Result<Option<Row>, Halt> {
    if !taxonomy_exists(taxonomy) {
        return Ok(None);
    }
    if by != "slug" {
        // 'id' (any other field is refused by the synopsis).
        return get_term(cli, int(value.as_bytes()), taxonomy);
    }
    if value.is_empty() {
        return Ok(None);
    }
    let slug = wprs_formatting::slug::sanitize_title::<_, ()>(&mut cli.ctx, value.as_bytes(), b"")
        .map_err(slug_error)?;
    let slug = String::from_utf8_lossy(&slug).into_owned();
    let prefix = wprs_query::QueryContext::table_prefix(&cli.ctx);
    let ids = wprs_query::QueryContext::query_column(
        &mut cli.ctx,
        &format!(
            "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE tt.taxonomy IN ({}) AND t.slug IN ({}) LIMIT 1",
            sql_list(&[taxonomy.to_string()]),
            sql_list(&[slug])
        ),
    )
    .map_err(query_error)?;
    match ids.first() {
        Some(id) => get_term(cli, int(id), taxonomy),
        None => Ok(None),
    }
}

fn by(assoc: &Assoc) -> String {
    assoc.get("by").map_or("id".into(), arg_string)
}

fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(row) = get_term_by(cli, &by(assoc), &args[1], &args[0])? else {
        return Err(cli.error("Term doesn't exist."));
    };
    let item = term_vars(cli, &row)?;
    let mut assoc = assoc.clone();
    // `empty( $assoc_args['fields'] )`: every property of the term.
    if assoc
        .get("fields")
        .is_some_and(|fields| !truthy(&arg_string(fields)))
    {
        assoc.remove("fields");
    }
    let keys: Vec<String> = item
        .iter()
        .map(|(key, _)| match key {
            Key::Int(n) => n.to_string(),
            Key::String(s) => String::from_utf8_lossy(s).into_owned(),
        })
        .collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    Formatter::new(&assoc, &keys)
        .prefix("term")
        .display_item(cli, item)
}

/// The get_terms() arguments wprs ports for `wp term list`.
const LIST_ARGS: &[&str] = &[
    "hide_empty",
    "hierarchical",
    "include",
    "exclude",
    "parent",
    "slug",
    "number",
    "offset",
    "orderby",
    "order",
    "term_id",
];

/// WP_Term_Query::parse_orderby without meta clauses.
fn parse_orderby(orderby: &str, include: &[i64]) -> String {
    let orderby = orderby.to_ascii_lowercase();
    match orderby.as_str() {
        "term_id" | "name" | "slug" | "term_group" => format!("t.{orderby}"),
        "count" | "parent" | "taxonomy" | "term_taxonomy_id" | "description" => {
            format!("tt.{orderby}")
        }
        "include" if !include.is_empty() => format!(
            "FIELD( t.term_id, {} )",
            include
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ),
        "none" => String::new(),
        "" | "id" => "t.term_id".into(),
        _ => "t.name".into(),
    }
}

/// Term_Command::list_ over get_terms( $taxonomies, $assoc_args ).
fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    for taxonomy in args {
        if !taxonomy_exists(taxonomy) {
            return Err(cli.error(&format!("Taxonomy {taxonomy} doesn't exist.")));
        }
    }
    let mut formatter = Formatter::new(assoc, FIELDS).prefix("term");
    let mut query: Vec<(&str, String)> = Vec::new();
    for (key, value) in assoc.iter() {
        if matches!(key.as_str(), "format" | "fields" | "field") {
            continue;
        }
        if !LIST_ARGS.contains(&key.as_str()) {
            return Err(unsupported(format!("wp term list --{key}")));
        }
        let value = match value {
            Arg::Str(s) => s.clone(),
            Arg::Bool(true) => "1".into(),
            Arg::Bool(false) => String::new(),
        };
        let key = LIST_ARGS.iter().find(|k| **k == key).copied().unwrap_or("");
        query.push((key, value));
    }
    let arg = |name: &str| {
        query
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.clone())
    };
    let rows = match arg("term_id").filter(|v| truthy(v)) {
        Some(term_id) => match get_term_by(cli, "id", &term_id, &args[0])? {
            Some(row) => vec![row],
            None => return Err(unsupported("wp term list --term_id for a missing term")),
        },
        None => get_terms(cli, args, &arg)?,
    };
    let mut items = Vec::new();
    for row in &rows {
        items.push(term_vars(cli, row)?);
    }
    if formatter.format() == "ids" {
        let ids: Vec<String> = rows
            .iter()
            .map(|row| int(&text(row, "term_id")).to_string())
            .collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    formatter.display_items(cli, items)
}

/// WP_Term_Query::get_terms for the ported arguments, with `hide_empty`
/// defaulting to false (Term_Command's default).
fn get_terms(
    cli: &mut Cli,
    taxonomies: &[String],
    arg: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<Row>, Halt> {
    let hierarchical: Vec<&String> = taxonomies
        .iter()
        .filter(|t| wprs_model::registry::taxonomy(t.as_bytes()).is_some_and(|t| t.hierarchical))
        .collect();
    let has_hierarchical = !hierarchical.is_empty();
    let hierarchical_mode = has_hierarchical && arg("hierarchical").is_none_or(|v| truthy(&v));
    let hide_empty = arg("hide_empty").is_some_and(|v| truthy(&v));
    let include = arg("include").map_or(Vec::new(), |v| parse_id_list(&v));
    let number = arg("number").map_or(0, |v| int(v.as_bytes()).saturating_abs());
    let offset = arg("offset").map_or(0, |v| int(v.as_bytes()).saturating_abs());
    let orderby = parse_orderby(&arg("orderby").unwrap_or("name".into()), &include);
    let order = match arg("order") {
        None => "ASC",
        Some(o) if o.eq_ignore_ascii_case("asc") => "ASC",
        Some(_) => "DESC",
    };
    let prefix = wprs_query::QueryContext::table_prefix(&cli.ctx);
    let parent = arg("parent").filter(|p| !p.is_empty());
    // The "queried parent has no descendants" shortcut (_get_term_hierarchy
    // holds only hierarchical taxonomies).
    if let Some(parent) = parent.as_ref().filter(|p| truthy(p)) {
        let parent = int(parent.as_bytes());
        let found = if has_hierarchical {
            let names: Vec<String> = hierarchical.iter().map(|t| t.to_string()).collect();
            !wprs_query::QueryContext::query_column(
                &mut cli.ctx,
                &format!(
                    "SELECT term_id FROM {prefix}term_taxonomy WHERE parent = {parent} AND taxonomy IN ({}) LIMIT 1",
                    sql_list(&names)
                ),
            )
            .map_err(query_error)?
            .is_empty()
        } else {
            false
        };
        if !found {
            return Ok(Vec::new());
        }
    }
    let mut wheres = vec![format!("tt.taxonomy IN ({})", sql_list(taxonomies))];
    if !include.is_empty() {
        wheres.push(format!(
            "t.term_id IN ( {} )",
            include
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ));
    } else if let Some(exclude) = arg("exclude").filter(|v| truthy(v)) {
        let ids = parse_id_list(&exclude);
        if !ids.is_empty() {
            wheres.push(format!(
                "t.term_id NOT IN ({})",
                ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
            ));
        }
    }
    if let Some(slug) = arg("slug").filter(|v| !v.is_empty()) {
        let slug =
            wprs_formatting::slug::sanitize_title::<_, ()>(&mut cli.ctx, slug.as_bytes(), b"")
                .map_err(slug_error)?;
        wheres.push(format!("t.slug IN ('{}')", String::from_utf8_lossy(&slug)));
    }
    if let Some(parent) = &parent {
        wheres.push(format!("tt.parent = '{}'", int(parent.as_bytes())));
    }
    if hide_empty && !hierarchical_mode {
        wheres.push("tt.count > 0".into());
    }
    let order_sql = if orderby.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {orderby} {order}")
    };
    // Hierarchical queries slice after the query; the others LIMIT it
    // (the same rows either way).
    let limit = if number > 0 && !hierarchical_mode && parent.is_none() {
        if offset > 0 {
            format!(" LIMIT {offset},{number}")
        } else {
            format!(" LIMIT {number}")
        }
    } else {
        String::new()
    };
    let ids = wprs_query::QueryContext::query_column(
        &mut cli.ctx,
        &format!(
            "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE {}{order_sql}{limit}",
            wheres.join(" AND ")
        ),
    )
    .map_err(query_error)?;
    let ids: Vec<i64> = ids.iter().map(|id| int(id)).collect();
    let mut rows = Vec::new();
    for id in ids {
        let row = wprs_query::cache::get_term(&mut cli.ctx, id, None).map_err(query_error)?;
        match row {
            Some(row) => rows.push(row),
            None => return Err(unsupported("get_terms over shared terms")),
        }
    }
    if hide_empty && hierarchical_mode {
        let names: Vec<String> = hierarchical.iter().map(|t| t.to_string()).collect();
        let all_tt = wprs_query::QueryContext::query_rows(
            &mut cli.ctx,
            &format!(
                "SELECT term_id, parent, count, taxonomy FROM {prefix}term_taxonomy WHERE taxonomy IN ({})",
                sql_list(&names)
            ),
        )
        .map_err(query_error)?;
        let mut children_map: std::collections::HashMap<(Vec<u8>, i64), Vec<i64>> =
            std::collections::HashMap::new();
        let mut count_map: std::collections::HashMap<(Vec<u8>, i64), i64> =
            std::collections::HashMap::new();
        for tt in &all_tt {
            let tid = int(&text(tt, "term_id"));
            let pid = int(&text(tt, "parent"));
            let cnt = int(&text(tt, "count"));
            let tax = text(tt, "taxonomy");
            count_map.insert((tax.clone(), tid), cnt);
            if pid != 0 {
                children_map.entry((tax, pid)).or_default().push(tid);
            }
        }
        rows.retain(|row| {
            let cnt = int(&text(row, "count"));
            if cnt > 0 {
                return true;
            }
            let tid = int(&text(row, "term_id"));
            let tax = text(row, "taxonomy");
            let mut stack = children_map
                .get(&(tax.clone(), tid))
                .cloned()
                .unwrap_or_default();
            let mut seen = std::collections::HashSet::new();
            while let Some(child_id) = stack.pop() {
                if !seen.insert(child_id) {
                    continue;
                }
                if count_map
                    .get(&(tax.clone(), child_id))
                    .copied()
                    .unwrap_or(0)
                    > 0
                {
                    return true;
                }
                if let Some(grandchildren) = children_map.get(&(tax.clone(), child_id)) {
                    stack.extend_from_slice(grandchildren);
                }
            }
            false
        });
    }
    if number > 0 && hierarchical_mode {
        let offset = offset as usize;
        rows = if offset >= rows.len() {
            Vec::new()
        } else {
            rows.into_iter()
                .skip(offset)
                .take(number as usize)
                .collect()
        };
    }
    Ok(rows)
}

/// Term_Command::create over wp_insert_term().
fn create(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (taxonomy, name) = (&args[0], &args[1]);
    let slug = match assoc.get("slug") {
        Some(slug) => arg_string(slug).into_bytes(),
        None => wprs_formatting::slug::sanitize_title::<_, ()>(&mut cli.ctx, name.as_bytes(), b"")
            .map_err(slug_error)?,
    };
    let description = assoc
        .get("description")
        .map_or(Vec::new(), |d| arg_string(d).into_bytes());
    let parent = assoc.get("parent").map_or("0".into(), arg_string);
    let parent_value = Value::String(parent.clone().into_bytes());
    // `$assoc_args['parent'] > 0`: a numeric string compares as a number,
    // any other string compares with "0" as a string.
    let positive = match parent_value.numeric_value() {
        Some(Value::Int(n)) => n > 0,
        Some(Value::Float(f)) => f > 0.0,
        Some(_) => false,
        None => parent.as_str() > "0",
    };
    if positive {
        let id = parent_value.to_int();
        let exists = id != 0
            && wprs_query::cache::get_term(&mut cli.ctx, id, None)
                .map_err(query_error)?
                .is_some();
        if !exists {
            return Err(cli.error("Parent term does not exist."));
        }
    }
    if !taxonomy_exists(taxonomy) {
        return Err(cli.error("Invalid taxonomy."));
    }
    let result = wprs_rest::wp_insert_term(
        &mut cli.ctx,
        taxonomy,
        name.as_bytes(),
        &slug,
        &description,
        parent_value.to_int(),
    )
    .map_err(rest_error)?;
    match result {
        Err(e) => Err(cli.error(&e.message)),
        Ok(id)
            if assoc
                .get("porcelain")
                .is_some_and(|p| truthy(&arg_string(p))) =>
        {
            cli.line(id.to_string().as_bytes());
            Ok(())
        }
        Ok(id) => {
            cli.success(&format!("Created {taxonomy} {id}."));
            Ok(())
        }
    }
}

/// A whole-number argument; anything PHP would juggle otherwise stays
/// unported.
fn whole_number(assoc: &Assoc, name: &str, default: i64) -> Result<i64, Halt> {
    match assoc.get(name) {
        None => Ok(default),
        Some(value) => {
            let text = arg_string(value);
            match text.parse::<i64>() {
                Ok(n) if text.trim() == text => Ok(n),
                _ => Err(unsupported(format!("wp term generate --{name}={text}"))),
            }
        }
    }
}

/// Term_Command::generate: `count` terms "{singular_name} {index}" with
/// the slug "{label-slug}-{index}", numbered after the highest
/// term_taxonomy_id. With max_depth 1 the random parent choice never
/// changes the parent, so the run is deterministic; deeper trees are not.
fn generate(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let taxonomy = &args[0];
    let count = whole_number(assoc, "count", 100)?;
    let max_depth = whole_number(assoc, "max_depth", 1)?;
    let Some(tax) = wprs_model::registry::taxonomy(taxonomy.as_bytes()) else {
        return Err(cli.error(&format!("'{taxonomy}' is not a registered taxonomy.")));
    };
    // labels->singular_name, then sanitize_title_with_dashes( $label ).
    let (label, slug) = match taxonomy.as_str() {
        "category" => ("Category", "category"),
        "post_tag" => ("Tag", "tag"),
        "link_category" => ("Link Category", "link-category"),
        "wp_pattern_category" => ("Pattern Category", "pattern-category"),
        _ => return Err(unsupported(format!("wp term generate {taxonomy}"))),
    };
    if tax.hierarchical && max_depth > 1 {
        return Err(unsupported(
            "wp term generate --max_depth above 1 (random parents)",
        ));
    }
    let format = assoc
        .get("format")
        .map_or_else(|| "progress".to_owned(), arg_string);
    if format == "progress" && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        return Err(unsupported("wp term generate's progress bar on a terminal"));
    }
    let prefix = cli.ctx.table_prefix();
    let max_id = wprs_query::QueryContext::query_rows(
        &mut cli.ctx,
        &format!(
            "SELECT term_taxonomy_id FROM {prefix}term_taxonomy ORDER BY term_taxonomy_id DESC LIMIT 1"
        ),
    )
    .map_err(|e| super::error(&format!("wprs: could not read the term ids: {e}")))?
    .first()
    .map(|row| int(&text(row, "term_taxonomy_id")))
    .unwrap_or_default();
    let mut out = Vec::new();
    for index in max_id + 1..=max_id + count {
        let name = format!("{label} {index}");
        let term_slug = format!("{slug}-{index}");
        let result = wprs_rest::wp_insert_term_suspended(
            &mut cli.ctx,
            taxonomy,
            name.as_bytes(),
            term_slug.as_bytes(),
            0,
        )
        .map_err(rest_error)?;
        match result {
            // WP_CLI::warning( $term ): error_to_string() quotes scalar data.
            Err(e) => match e.term_id {
                Some(id) => cli.warning(&format!("{} \"{id}\"", e.message)),
                None => cli.warning(&e.message),
            },
            Ok(id) if format == "ids" => {
                out.extend_from_slice(id.to_string().as_bytes());
                if index < max_id + count {
                    out.push(b' ');
                }
            }
            Ok(_) => {}
        }
    }
    if !out.is_empty() {
        use std::io::Write as _;
        let _ = std::io::stdout().lock().write_all(&out);
    }
    // wp_suspend_cache_invalidation( false ), then clean_term_cache().
    wprs_rest::clean_term_cache(&mut cli.ctx, taxonomy).map_err(rest_error)?;
    Ok(())
}

/// Term_Command::update over wp_update_term().
fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (taxonomy, term) = (&args[0], &args[1]);
    let Some(row) = get_term_by(cli, &by(assoc), term, taxonomy)? else {
        return Err(cli.error("Term doesn't exist."));
    };
    let bytes = |name: &str| assoc.get(name).map(|v| arg_string(v).into_bytes());
    let update = wprs_rest::TermUpdate {
        name: bytes("name"),
        slug: bytes("slug"),
        description: bytes("description"),
        parent: bytes("parent").map(|p| Value::String(p).to_int()),
    };
    let id = int(&text(&row, "term_id"));
    match wprs_rest::wp_update_term(&mut cli.ctx, taxonomy, id, &update).map_err(rest_error)? {
        Err(e) => Err(cli.error(&e.message)),
        Ok(_) => {
            cli.success("Term updated.");
            Ok(())
        }
    }
}

/// Term_Command::delete over wp_delete_term(), then
/// Utils\report_batch_operation_results( 'term', 'delete', ... ).
/// Term_Command::recount: get_terms( $taxonomy, hide_empty false ), then
/// wp_update_term_count over their term_taxonomy_ids.
fn recount(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    for taxonomy in args {
        if !taxonomy_exists(taxonomy) {
            cli.warning(&format!("Taxonomy {taxonomy} does not exist."));
            continue;
        }
        let tt_ids: Vec<i64> = get_terms(cli, std::slice::from_ref(taxonomy), &|_| None)?
            .iter()
            .map(|row| int(&text(row, "term_taxonomy_id")))
            .collect();
        // wp_update_term_count returns early for an empty list.
        if !tt_ids.is_empty() {
            wprs_rest::update_term_count(&mut cli.ctx, &tt_ids, taxonomy).map_err(rest_error)?;
        }
        cli.success(&format!("Updated {taxonomy} term count."));
    }
    Ok(())
}

fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let taxonomy = &args[0];
    let terms = &args[1..];
    let by = by(assoc);
    let mut successes = 0;
    for arg in terms {
        let mut term_id = arg.clone();
        if by == "slug" {
            match get_term_by(cli, "slug", arg, taxonomy)? {
                Some(row) => term_id = int(&text(&row, "term_id")).to_string(),
                None => {
                    cli.warning(&format!("{taxonomy} {arg} doesn't exist."));
                    continue;
                }
            }
        }
        let id = int(term_id.as_bytes());
        // term_exists( $term, $taxonomy ) finds nothing in an unregistered
        // taxonomy.
        let deleted = if taxonomy_exists(taxonomy) {
            wprs_rest::wp_delete_term(&mut cli.ctx, taxonomy, id).map_err(rest_error)?
        } else {
            wprs_rest::Deleted::Missing
        };
        if deleted == wprs_rest::Deleted::Deleted {
            cli.log(format!("Deleted {taxonomy} {term_id}.").as_bytes());
            successes += 1;
        } else {
            cli.warning(&format!("{taxonomy} {term_id} doesn't exist."));
        }
    }
    let total = terms.len();
    if successes > 0 {
        cli.success(&format!("Deleted {successes} of {total} terms."));
    } else {
        let noun = if total > 1 { "Terms" } else { "Term" };
        cli.success(&format!("{noun} already deleted."));
    }
    Ok(())
}

/// PHP stripslashes() / wp_unslash() on a byte string.
fn unslash(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            out.push(if bytes[i + 1] == b'0' {
                0
            } else {
                bytes[i + 1]
            });
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// Term_Command::migrate: copy a term into `--to`, reassign matching posts
/// from `--from`, clean caches, and delete the old term.
fn migrate(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let term_reference = &args[0];
    let original_taxonomy = assoc.get("from").map_or_else(String::new, arg_string);
    let destination_taxonomy = assoc.get("to").map_or_else(String::new, arg_string);

    let Some(row) = get_term_by(cli, &by(assoc), term_reference, &original_taxonomy)? else {
        return Err(cli.error(&format!(
            "Taxonomy term '{term_reference}' for taxonomy '{original_taxonomy}' doesn't exist."
        )));
    };
    let Some(orig_tax) = wprs_model::registry::taxonomy(original_taxonomy.as_bytes()) else {
        return Err(cli.error(&format!(
            "Taxonomy term '{term_reference}' for taxonomy '{original_taxonomy}' doesn't exist."
        )));
    };

    if !taxonomy_exists(&destination_taxonomy) {
        return Err(cli.error("Invalid taxonomy."));
    }

    let old_term_id = int(&text(&row, "term_id"));
    let name = unslash(&text(&row, "name"));
    let raw_slug = text(&row, "slug");
    let slug_arg = unslash(&raw_slug);
    let description = unslash(&text(&row, "description"));
    let slug_str = String::from_utf8_lossy(&raw_slug).into_owned();

    let new_term_id = match wprs_rest::wp_insert_term(
        &mut cli.ctx,
        &destination_taxonomy,
        &name,
        &slug_arg,
        &description,
        0,
    )
    .map_err(rest_error)?
    {
        Ok(id) => id,
        Err(e) => return Err(cli.error(&e.message)),
    };

    // get_objects_in_term( $term->term_id, $original_taxonomy->name ) (ORDER BY tr.object_id ASC).
    let prefix = wprs_query::QueryContext::table_prefix(&cli.ctx);
    let post_ids: Vec<i64> = wprs_query::QueryContext::query_column(
        &mut cli.ctx,
        &format!(
            "SELECT tr.object_id FROM {prefix}term_relationships AS tr INNER JOIN {prefix}term_taxonomy AS tt ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ({}) AND tt.term_id IN ('{old_term_id}') ORDER BY tr.object_id ASC",
            sql_list(&[orig_tax.name.to_string()])
        ),
    )
    .map_err(query_error)?
    .iter()
    .map(|id| int(id))
    .collect();

    for &post_id in &post_ids {
        let post_type = wprs_query::cache::get_post(&mut cli.ctx, post_id)
            .map_err(query_error)?
            .map(|p| String::from_utf8_lossy(super::post::row_text(&p, "post_type")).into_owned());
        if let Some(ref post_type) = post_type
            && orig_tax.object_type.contains(&post_type.as_str())
        {
            match wprs_rest::wp_set_object_terms_mixed(
                &mut cli.ctx,
                post_id,
                &[wprs_rest::ObjectTerm::Id(new_term_id)],
                &destination_taxonomy,
                true,
            )
            .map_err(rest_error)?
            {
                Ok(_) => {
                    cli.log(format!("Term '{slug_str}' assigned to post {post_id}.").as_bytes());
                }
                Err(e) => {
                    return Err(cli.error(&format!(
                        "Failed to assign the term '{slug_str}' to the post {post_id}. Reason: {}",
                        e.message
                    )));
                }
            }
        }
        wprs_query::cache::clean_post_cache(&mut cli.ctx, &[post_id]);
    }

    // clean_term_cache( $term->term_id ) with empty $taxonomy looks up
    // term_taxonomy_id IN ($old_term_id) and runs clean_taxonomy_cache()
    // on each matching taxonomy (which deletes + rebuilds {$tax}_children
    // for hierarchical taxonomies).
    let cache_taxonomies = wprs_query::QueryContext::query_column(
        &mut cli.ctx,
        &format!(
            "SELECT DISTINCT taxonomy FROM {prefix}term_taxonomy WHERE term_taxonomy_id = {old_term_id}"
        ),
    )
    .map_err(query_error)?;
    wprs_query::cache::clean_term_cache(&mut cli.ctx, &[old_term_id]);
    for tax_bytes in cache_taxonomies {
        let tax_name = String::from_utf8_lossy(&tax_bytes);
        if wprs_model::registry::taxonomy(&tax_bytes).is_some_and(|t| t.hierarchical) {
            wprs_rest::clean_term_cache(&mut cli.ctx, &tax_name).map_err(rest_error)?;
        }
    }
    cli.log(format!("Term '{slug_str}' migrated.").as_bytes());

    let _ =
        wprs_rest::wp_delete_term(&mut cli.ctx, orig_tax.name, old_term_id).map_err(rest_error)?;

    cli.log(
        format!("Old instance of term '{slug_str}' removed from its original taxonomy.").as_bytes(),
    );
    let post_count = post_ids.len();
    let post_plural = if post_count == 1 { "post" } else { "posts" };
    cli.success(&format!(
        "Migrated the term '{slug_str}' from taxonomy '{}' to taxonomy '{destination_taxonomy}' for {post_count} {post_plural}.",
        orig_tax.name
    ));
    Ok(())
}
