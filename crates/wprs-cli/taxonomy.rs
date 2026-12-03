//! `wp taxonomy list|get` (wp-cli/entity-command Taxonomy_Command, WP-CLI
//! 2.11.0), single site, over the core taxonomy registrations.

use super::format::Formatter;
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_model::registry;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

const FORMAT_DESC: &str = "Render output in a particular format.";

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "taxonomy get",
        alias: None,
        synopsis: "<taxonomy> [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: FORMAT_DESC,
            options: &["table", "csv", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(get),
    },
    Command {
        path: "taxonomy list",
        alias: None,
        synopsis: "[--<field>=<value>] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: FORMAT_DESC,
            options: &["table", "csv", "json", "count", "yaml"],
            default: Some("table"),
        }],
        run: Some(list),
    },
];

/// Taxonomy_Command::$fields.
const FIELDS: &[&str] = &[
    "name",
    "label",
    "description",
    "object_type",
    "show_tagcloud",
    "hierarchical",
    "public",
];

/// The WP_Taxonomy properties this port does not model; naming one as a
/// field or filter is unsupported rather than an invalid field.
const UNMODELLED: &[&str] = &[
    "publicly_queryable",
    "show_ui",
    "show_in_menu",
    "show_in_nav_menus",
    "show_in_quick_edit",
    "show_admin_column",
    "meta_box_cb",
    "meta_box_sanitize_cb",
    "rewrite",
    "query_var",
    "update_count_callback",
    "show_in_rest",
    "rest_base",
    "rest_namespace",
    "rest_controller_class",
    "rest_controller",
    "default_term",
    "sort",
    "args",
];

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn string(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// A list array of strings.
fn list_array<'a>(items: impl Iterator<Item = &'a str>) -> PhpArray {
    let mut array = PhpArray::new();
    for (i, item) in items.enumerate() {
        array.insert(Key::Int(i as i64), string(item));
    }
    array
}

/// The text of a string value (the values here are never other scalars).
fn text(value: &Value) -> String {
    match value {
        Value::String(s) => String::from_utf8_lossy(s).into_owned(),
        Value::Bool(true) => "1".into(),
        Value::Int(n) => n.to_string(),
        _ => String::new(),
    }
}

/// `$formatter->fields`: `--fields`, else the defaults (`--field` leaves
/// them in place).
pub(super) fn formatter_fields(assoc: &Assoc, defaults: &[&str]) -> Vec<String> {
    match assoc.str("fields") {
        Some(list) => list.split(',').map(|f| f.trim().to_string()).collect(),
        None => defaults.iter().map(|f| f.to_string()).collect(),
    }
}

fn refuse_unmodelled(assoc: &Assoc, fields: &[String]) -> Result<(), Halt> {
    let field = assoc.str("field").map(str::to_string);
    match fields
        .iter()
        .chain(field.as_ref())
        .find(|f| UNMODELLED.contains(&f.as_str()))
    {
        Some(field) => Err(unsupported(format_args!(
            "the WP_Taxonomy property {field} in wp taxonomy"
        ))),
        None => Ok(()),
    }
}

/// get_taxonomy( $name ) as the array of the properties this port models;
/// `object_type` stays an array.
fn taxonomy(cli: &mut Cli, tax: &registry::Taxonomy) -> Result<PhpArray, Halt> {
    let Some(object) =
        wprs_rest::taxonomy_object(&mut cli.ctx, tax.name).map_err(super::term::rest_error)?
    else {
        return Err(unsupported(format_args!(
            "the {} taxonomy registration",
            tax.name
        )));
    };
    let object_type = list_array(tax.object_type.iter().copied());
    let mut item = PhpArray::new();
    item.insert(key("name"), string(tax.name));
    item.insert(key("label"), object.label);
    item.insert(key("labels"), object.labels);
    item.insert(key("description"), string(""));
    item.insert(key("public"), Value::Bool(object.public));
    item.insert(key("hierarchical"), Value::Bool(object.hierarchical));
    item.insert(key("show_tagcloud"), Value::Bool(object.show_tagcloud));
    item.insert(key("object_type"), Value::Array(object_type));
    item.insert(key("cap"), object.cap);
    item.insert(key("_builtin"), Value::Bool(true));
    Ok(item)
}

/// Taxonomy_Command::get_counts: string counts from the database, int 0
/// for a taxonomy without terms.
fn counts(cli: &mut Cli, names: &[&str]) -> Result<Vec<(String, Value)>, Halt> {
    let mut counts: Vec<(String, Value)> = names
        .iter()
        .map(|n| (n.to_string(), Value::Int(0)))
        .collect();
    if names.is_empty() {
        return Ok(counts);
    }
    let prefix = cli.ctx.table_prefix();
    let list = names
        .iter()
        .map(|n| format!("'{}'", n.replace('\\', "\\\\").replace('\'', "\\'")))
        .collect::<Vec<_>>()
        .join(",");
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT `taxonomy`, COUNT(*) AS `count`\n\t\t\tFROM {prefix}term_taxonomy\n\t\t\tWHERE `taxonomy` IN ({list})\n\t\t\tGROUP BY `taxonomy`"
        ))
        .map_err(|e| super::error(&format!("wprs: the taxonomy count query failed: {e}")))?;
    for row in rows {
        let mut cols = row.into_iter().map(|(_, v)| v.unwrap_or_default());
        let name = String::from_utf8_lossy(&cols.next().unwrap_or_default()).into_owned();
        let count = Value::String(cols.next().unwrap_or_default());
        match counts.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = count,
            None => counts.push((name, count)),
        }
    }
    Ok(counts)
}

/// PHP 8 loose `==` of a command-line filter value and a property.
pub(super) fn filter_matches(property: &Value, filter: &Value) -> bool {
    match (property, filter) {
        (Value::Bool(_), _) | (_, Value::Bool(_)) => property.to_bool() == filter.to_bool(),
        (Value::Array(a), Value::Array(b)) => {
            a.iter().count() == b.iter().count()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|w| filter_matches(v, w)))
        }
        (Value::Array(_), _) | (_, Value::Array(_)) => false,
        _ => property == filter,
    }
}

fn list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let fields = formatter_fields(assoc, FIELDS);
    refuse_unmodelled(assoc, &fields)?;
    let strict = match assoc.get("strict") {
        Some(Arg::Bool(b)) => *b,
        Some(Arg::Str(s)) => !s.is_empty() && s != "0",
        None => false,
    };
    // The Formatter takes format/fields/field; what is left filters.
    let mut filters: Vec<(String, Value)> = Vec::new();
    for (name, arg) in assoc.iter() {
        if matches!(name.as_str(), "format" | "fields" | "field" | "strict") {
            continue;
        }
        let value = match arg {
            Arg::Str(s) => string(s),
            Arg::Bool(b) => Value::Bool(*b),
        };
        filters.push((name.clone(), value));
    }
    let object_types: Option<Vec<String>> = filters
        .iter()
        .find(|(n, _)| n == "object_type")
        .map(|(_, v)| vec![text(v)]);
    let mut taxonomies = Vec::new();
    if strict {
        // get_taxonomies( $assoc_args, 'objects' ): every filter must match.
        for (name, _) in &filters {
            if UNMODELLED.contains(&name.as_str()) {
                return Err(unsupported(format_args!(
                    "filtering wp taxonomy list by {name}"
                )));
            }
        }
        for tax in registry::TAXONOMIES {
            let item = taxonomy(cli, tax)?;
            let all = filters.iter().all(|(name, value)| {
                let value = match (name.as_str(), &object_types) {
                    ("object_type", Some(types)) => {
                        Value::Array(list_array(types.iter().map(String::as_str)))
                    }
                    _ => value.clone(),
                };
                item.get(&key(name))
                    .is_some_and(|property| filter_matches(property, &value))
            });
            if all {
                taxonomies.push(item);
            }
        }
    } else {
        // get_object_taxonomies( $object_type ?: get_post_types(), 'objects' ).
        let objects: Vec<String> = match &object_types {
            Some(types) => types.clone(),
            None => registry::POST_TYPES
                .iter()
                .map(|t| t.name.to_string())
                .collect(),
        };
        for tax in registry::TAXONOMIES {
            if tax
                .object_type
                .iter()
                .any(|t| objects.iter().any(|o| o == t))
            {
                taxonomies.push(taxonomy(cli, tax)?);
            }
        }
    }
    let names: Vec<&str> = taxonomies
        .iter()
        .filter_map(|t| match t.get(&key("name")) {
            Some(Value::String(s)) => registry::taxonomy(s).map(|t| t.name),
            _ => None,
        })
        .collect();
    let counts = if !names.is_empty() && fields.iter().any(|f| f == "count") {
        counts(cli, &names)?
    } else {
        Vec::new()
    };
    let mut items = Vec::new();
    for (mut item, name) in taxonomies.into_iter().zip(&names) {
        let joined = match item.get(&key("object_type")) {
            Some(Value::Array(types)) => types
                .iter()
                .map(|(_, v)| text(v))
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        };
        item.insert(key("object_type"), string(&joined));
        let count = counts
            .iter()
            .find(|(n, _)| n == name)
            .map_or(Value::Int(0), |(_, c)| c.clone());
        item.insert(key("count"), count);
        items.push(item);
    }
    Formatter::new(assoc, FIELDS)
        .prefix("taxonomy")
        .display_items(cli, items)
}

fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(tax) = registry::taxonomy(args[0].as_bytes()) else {
        return Err(cli.error(&format!("Taxonomy {} doesn't exist.", args[0])));
    };
    let mut defaults = FIELDS.to_vec();
    defaults.extend(["labels", "cap"]);
    let mut assoc = assoc.clone();
    if assoc.str("fields").is_none_or(|f| f.is_empty() || f == "0") {
        assoc.remove("fields");
    }
    let fields = formatter_fields(&assoc, &defaults);
    refuse_unmodelled(&assoc, &fields)?;
    let count = if fields.iter().any(|f| f == "count") {
        counts(cli, &[tax.name])?
            .into_iter()
            .next()
            .map_or(Value::Int(0), |(_, c)| c)
    } else {
        Value::Int(0)
    };
    let object = taxonomy(cli, tax)?;
    let mut data = PhpArray::new();
    for name in [
        "name",
        "label",
        "description",
        "object_type",
        "show_tagcloud",
        "hierarchical",
        "public",
        "labels",
        "cap",
    ] {
        data.insert(
            key(name),
            object.get(&key(name)).cloned().unwrap_or(Value::Null),
        );
    }
    data.insert(key("count"), count);
    Formatter::new(&assoc, &defaults)
        .prefix("taxonomy")
        .display_item(cli, data)
}
