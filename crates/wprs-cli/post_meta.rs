//! `wp post meta` (wp-cli/entity-command Post_Meta_Command, WP-CLI 2.11.0).

use super::meta::{self, Meta};
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_model::meta::MetaType;
use wprs_php::Value;
use wprs_query::QueryContext;

const VALUE_FORMAT: Param = Param {
    name: "format",
    desc: "The serialization format for the value.",
    options: &["plaintext", "json"],
    default: Some("plaintext"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "post meta add",
        alias: None,
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(add),
    },
    Command {
        path: "post meta clean-duplicates",
        alias: None,
        synopsis: "<id> <key>",
        params: &[],
        run: Some(clean_duplicates),
    },
    Command {
        path: "post meta delete",
        alias: None,
        synopsis: "<id> [<key>] [<value>] [--all]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "post meta get",
        alias: None,
        synopsis: "<id> <key> [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Get value in a particular format.",
            options: &["var_export", "json", "yaml"],
            default: Some("var_export"),
        }],
        run: Some(get),
    },
    Command {
        path: "post meta list",
        alias: None,
        synopsis: "<id> [--keys=<keys>] [--fields=<fields>] [--format=<format>] [--orderby=<fields>] [--order=<order>] [--unserialize]",
        params: &[
            Param {
                name: "format",
                desc: "Render output in a particular format.",
                options: &["table", "csv", "json", "yaml", "count"],
                default: Some("table"),
            },
            Param {
                name: "orderby",
                desc: "Set orderby which field.",
                options: &["id", "meta_key", "meta_value"],
                default: Some("id"),
            },
            Param {
                name: "order",
                desc: "Set ascending or descending order.",
                options: &["asc", "desc"],
                default: Some("asc"),
            },
        ],
        run: Some(list),
    },
    Command {
        path: "post meta patch",
        alias: None,
        synopsis: "<action> <id> <key> <key-path>... [<value>] [--format=<format>]",
        params: &[
            Param {
                name: "action",
                desc: "Patch action to perform.",
                options: &["insert", "update", "delete"],
                default: None,
            },
            VALUE_FORMAT,
        ],
        run: Some(patch),
    },
    Command {
        path: "post meta pluck",
        alias: None,
        synopsis: "<id> <key> <key-path>... [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "The output format of the value.",
            options: &["plaintext", "json", "yaml"],
            default: Some("plaintext"),
        }],
        run: Some(pluck),
    },
    Command {
        path: "post meta update",
        alias: Some("set"),
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(update),
    },
];

/// Post_Meta_Command::check_object_id: Fetchers\Post::get_check.
fn check_object_id(cli: &mut Cli, arg: &str) -> Result<i64, Halt> {
    let row = super::post::fetch_check(cli, arg)?;
    Ok(super::post::row_int(&row, "ID"))
}

/// wp_is_post_revision( $id ) in add_post_meta, update_post_meta and
/// delete_post_meta: a revision's meta goes to its parent.
fn write_id(cli: &mut Cli, id: i64) -> Result<i64, Halt> {
    let row = super::post::fetch(cli, &id.to_string())?;
    Ok(match row {
        Some(row) if super::post::row_text(&row, "post_type") == b"revision" => {
            match super::post::row_int(&row, "post_parent") {
                0 => id,
                parent => parent,
            }
        }
        _ => id,
    })
}

static POST: Meta = Meta {
    ty: MetaType::Post,
    name: "post",
    check_object_id,
    write_id,
};

fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::list(&POST, cli, args, assoc)
}
fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::get(&POST, cli, args, assoc)
}
fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::delete(&POST, cli, args, assoc)
}
fn add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::add(&POST, cli, args, assoc)
}
fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::update(&POST, cli, args, assoc)
}
fn pluck(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::pluck(&POST, cli, args, assoc)
}
fn patch(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::patch(&POST, cli, args, assoc)
}

/// Post_Meta_Command::clean_duplicates.
fn clean_duplicates(cli: &mut Cli, args: &[String], _: &Assoc) -> Result<(), Halt> {
    let key = &args[1];
    let post_id = Value::String(args[0].as_bytes().to_vec()).to_int();
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT meta_id, meta_value FROM {prefix}postmeta WHERE meta_key='{}' AND post_id={post_id}",
            String::from_utf8_lossy(&wprs_db::esc_sql(key.as_bytes()))
        ))
        .map_err(|e| super::error(&format!("wprs: could not read the metadata: {e}")))?;
    if rows.is_empty() {
        return Err(cli.error(&format!("No meta values found for '{key}'.")));
    }
    // `$uniq_metas[ $meta->meta_value ]`: a NULL value is the '' key.
    let mut unique: Vec<Vec<u8>> = Vec::new();
    let mut dupes: Vec<i64> = Vec::new();
    for row in &rows {
        let field = |name: &str| {
            row.iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        let value = field("meta_value");
        if unique.contains(&value) {
            dupes.push(Value::String(field("meta_id")).to_int());
        } else {
            unique.push(value);
        }
    }
    if dupes.is_empty() {
        cli.success(&format!(
            "Nothing to clean up: found {} valid meta value and 0 duplicates.",
            unique.len()
        ));
        return Ok(());
    }
    super::confirm(&format!(
        "Are you sure you want to delete {} duplicate meta values and keep {} valid meta value?",
        dupes.len(),
        unique.len()
    ))?;
    for meta_id in dupes {
        wprs_model::meta::delete_by_mid(&mut cli.ctx, MetaType::Post, meta_id).map_err(
            |e| match e {
                wprs_model::ModelError::Unsupported(part) => unsupported(part),
                other => super::error(&format!("wprs: the metadata write failed: {other}")),
            },
        )?;
        cli.log(format!("Deleted meta id {meta_id}.").as_bytes());
    }
    cli.success(&format!("Cleaned up duplicate '{key}' meta values."));
    Ok(())
}
