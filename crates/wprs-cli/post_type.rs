//! `wp post-type list|get` (wp-cli/entity-command Post_Type_Command, WP-CLI
//! 2.11.0), single site, over the core post type registrations.

use super::format::Formatter;
use super::taxonomy::{filter_matches, formatter_fields};
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_model::registry;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

const FORMAT_DESC: &str = "Render output in a particular format.";

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "post-type get",
        alias: None,
        synopsis: "<post-type> [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: FORMAT_DESC,
            options: &["table", "csv", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(get),
    },
    Command {
        path: "post-type list",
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

/// Post_Type_Command::$fields.
const FIELDS: &[&str] = &[
    "name",
    "label",
    "description",
    "hierarchical",
    "public",
    "capability_type",
];

/// The WP_Post_Type properties this port does not model; naming one as a
/// field or filter is unsupported rather than an invalid field. (`supports`
/// is unset by add_supports(), so it is not a property of a registered type.)
const UNMODELLED: &[&str] = &[
    "embeddable",
    "show_ui",
    "show_in_menu",
    "show_in_nav_menus",
    "show_in_admin_bar",
    "menu_position",
    "menu_icon",
    "register_meta_box_cb",
    "taxonomies",
    "has_archive",
    "query_var",
    "can_export",
    "delete_with_user",
    "template",
    "template_lock",
    "_edit_link",
    "rewrite",
    "show_in_rest",
    "rest_base",
    "rest_namespace",
    "rest_controller_class",
    "rest_controller",
    "revisions_rest_controller_class",
    "revisions_rest_controller",
    "autosave_rest_controller_class",
    "autosave_rest_controller",
    "late_route_registration",
];

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn string(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn refuse_unmodelled(assoc: &Assoc, fields: &[String]) -> Result<(), Halt> {
    let field = assoc.str("field").map(str::to_string);
    match fields
        .iter()
        .chain(field.as_ref())
        .find(|f| UNMODELLED.contains(&f.as_str()))
    {
        Some(field) => Err(unsupported(format_args!(
            "the WP_Post_Type property {field} in wp post-type"
        ))),
        None => Ok(()),
    }
}

/// get_post_type_object( $name ): the modelled properties, plus the
/// get_all_post_type_supports() array under `supports`.
fn post_type(cli: &mut Cli, ty: &registry::PostType) -> Result<(PhpArray, Value), Halt> {
    let Some(object) =
        wprs_rest::post_type_object(&mut cli.ctx, ty.name).map_err(super::term::rest_error)?
    else {
        return Err(unsupported(format_args!(
            "the {} post type registration",
            ty.name
        )));
    };
    let mut item = PhpArray::new();
    item.insert(key("name"), string(ty.name));
    item.insert(key("label"), object.label);
    item.insert(key("labels"), object.labels);
    item.insert(key("description"), string(object.description));
    item.insert(key("public"), Value::Bool(object.public));
    item.insert(key("hierarchical"), Value::Bool(object.hierarchical));
    item.insert(
        key("exclude_from_search"),
        Value::Bool(object.exclude_from_search),
    );
    item.insert(
        key("publicly_queryable"),
        Value::Bool(object.publicly_queryable),
    );
    item.insert(key("capability_type"), string(object.capability_type));
    item.insert(key("map_meta_cap"), Value::Bool(object.map_meta_cap));
    item.insert(key("_builtin"), Value::Bool(ty.builtin));
    item.insert(key("cap"), object.cap);
    Ok((item, object.supports))
}

/// Post_Type_Command::get_counts: string counts from the database, int 0
/// for a type without posts.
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
            "SELECT `post_type`, COUNT(*) AS `count`\n\t\t\tFROM {prefix}posts\n\t\t\tWHERE `post_type` IN ({list})\n\t\t\tGROUP BY `post_type`"
        ))
        .map_err(|e| super::error(&format!("wprs: the post type count query failed: {e}")))?;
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

fn list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let fields = formatter_fields(assoc, FIELDS);
    refuse_unmodelled(assoc, &fields)?;
    // The Formatter takes format/fields/field; what is left goes to
    // get_post_types( $assoc_args, 'objects' ), every filter loosely ==.
    let mut filters: Vec<(String, Value)> = Vec::new();
    for (name, arg) in assoc.iter() {
        if matches!(name.as_str(), "format" | "fields" | "field") {
            continue;
        }
        if UNMODELLED.contains(&name.as_str()) || name == "supports" {
            return Err(unsupported(format_args!(
                "filtering wp post-type list by {name}"
            )));
        }
        let value = match arg {
            Arg::Str(s) => string(s),
            Arg::Bool(b) => Value::Bool(*b),
        };
        filters.push((name.clone(), value));
    }
    let mut types = Vec::new();
    for ty in registry::POST_TYPES {
        let (item, _) = post_type(cli, ty)?;
        let all = filters.iter().all(|(name, value)| {
            item.get(&key(name))
                .is_some_and(|property| filter_matches(property, value))
        });
        if all {
            types.push((ty.name, item));
        }
    }
    let names: Vec<&str> = types.iter().map(|(n, _)| *n).collect();
    let counts = if !names.is_empty() && fields.iter().any(|f| f == "count") {
        counts(cli, &names)?
    } else {
        Vec::new()
    };
    let items = types
        .into_iter()
        .map(|(name, mut item)| {
            let count = counts
                .iter()
                .find(|(n, _)| n == name)
                .map_or(Value::Int(0), |(_, c)| c.clone());
            item.insert(key("count"), count);
            item
        })
        .collect();
    Formatter::new(assoc, FIELDS)
        .prefix("post-type")
        .display_items(cli, items)
}

fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(ty) = registry::post_type(args[0].as_bytes()) else {
        return Err(cli.error(&format!("Post type {} doesn't exist.", args[0])));
    };
    let mut defaults = FIELDS.to_vec();
    defaults.extend(["labels", "cap", "supports"]);
    let mut assoc = assoc.clone();
    if assoc.str("fields").is_none_or(|f| f.is_empty() || f == "0") {
        assoc.remove("fields");
    }
    let fields = formatter_fields(&assoc, &defaults);
    let count = if fields.iter().any(|f| f == "count") {
        counts(cli, &[ty.name])?
            .into_iter()
            .next()
            .map_or(Value::Int(0), |(_, c)| c)
    } else {
        Value::Int(0)
    };
    let (object, supports) = post_type(cli, ty)?;
    let mut data = PhpArray::new();
    for name in [
        "name",
        "label",
        "description",
        "hierarchical",
        "public",
        "capability_type",
        "labels",
        "cap",
    ] {
        data.insert(
            key(name),
            object.get(&key(name)).cloned().unwrap_or(Value::Null),
        );
    }
    data.insert(key("supports"), supports);
    data.insert(key("count"), count);
    Formatter::new(&assoc, &defaults)
        .prefix("post-type")
        .display_item(cli, data)
}
