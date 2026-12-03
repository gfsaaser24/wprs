//! `wp term meta` (wp-cli/entity-command Term_Meta_Command, WP-CLI 2.11.0).
//!
//! check_object_id is get_term( $object_id ) without a taxonomy; add and
//! update go through add_term_meta and update_term_meta, which refuse
//! terms shared between taxonomies.

use super::meta::{self, Meta};
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_model::meta::MetaType;
use wprs_options::OptionsContext;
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
        path: "term meta add",
        alias: None,
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(add),
    },
    Command {
        path: "term meta delete",
        alias: None,
        synopsis: "<id> [<key>] [<value>] [--all]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "term meta get",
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
        path: "term meta list",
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
        path: "term meta patch",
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
        path: "term meta pluck",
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
        path: "term meta update",
        alias: Some("set"),
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(update),
    },
];

/// Term_Meta_Command::check_object_id: get_term( $object_id ), then
/// `$term->term_id`.
fn check_object_id(cli: &mut Cli, arg: &str) -> Result<i64, Halt> {
    // get_term() returns a WP_Error for an empty term, which passes the
    // `! $term` check and reads term_id off the error object.
    if arg.is_empty() || arg == "0" {
        return Err(unsupported("wp term meta with an empty term ID"));
    }
    // WP_Term::get_instance: `(int) $term_id`, so "1.5" and "1abc" are 1.
    let id = Value::String(arg.as_bytes().to_vec()).to_int();
    let found = if id > 0 {
        wprs_query::cache::get_term(&mut cli.ctx, id, None)
            .map_err(|e| unsupported(format_args!("get_term here ({e:?})")))?
    } else {
        None
    };
    match found {
        Some(_) => Ok(id),
        None => Err(cli.error(&format!("Could not find the term with ID {arg}."))),
    }
}

/// wp_term_is_shared(): only before the shared-term split has finished.
/// (delete_term_meta has no such check; it shares this refusal for now.)
fn write_id(cli: &mut Cli, id: i64) -> Result<i64, Halt> {
    let finished = cli
        .ctx
        .option_value(b"finished_splitting_shared_terms")
        .map_err(|e| unsupported(format_args!("reading an option here ({e:?})")))?
        .is_some_and(|v| !v.is_empty() && v != b"0");
    if !finished {
        let prefix = cli.ctx.table_prefix();
        let rows = cli
            .ctx
            .query_rows(&format!(
                "SELECT COUNT(*) FROM {prefix}term_taxonomy WHERE term_id = {id}"
            ))
            .map_err(|e| super::error(&format!("wprs: could not read the term: {e}")))?;
        let count = rows
            .first()
            .and_then(|row| row.first())
            .and_then(|(_, v)| v.as_ref())
            .and_then(|v| std::str::from_utf8(v).ok()?.parse::<i64>().ok())
            .unwrap_or(0);
        if count > 1 {
            return Err(unsupported(
                "term meta writes to a shared term (a WP_Error result)",
            ));
        }
    }
    Ok(id)
}

static TERM: Meta = Meta {
    ty: MetaType::Term,
    name: "term",
    check_object_id,
    write_id,
};

fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::list(&TERM, cli, args, assoc)
}
fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::get(&TERM, cli, args, assoc)
}
fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::delete(&TERM, cli, args, assoc)
}
fn add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::add(&TERM, cli, args, assoc)
}
fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::update(&TERM, cli, args, assoc)
}
fn pluck(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::pluck(&TERM, cli, args, assoc)
}
fn patch(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::patch(&TERM, cli, args, assoc)
}
