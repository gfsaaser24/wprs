//! `wp comment meta` (wp-cli/entity-command Comment_Meta_Command, WP-CLI
//! 2.11.0).
//!
//! check_object_id is the Comment fetcher's get_check: get_comment( (int)
//! $arg ), and "Could not find the comment with ID %d." when it is null.

use super::meta::{self, Meta};
use super::{Assoc, Cli, Command, Halt, Param};
use wprs_model::meta::MetaType;

const VALUE_FORMAT: Param = Param {
    name: "format",
    desc: "The serialization format for the value.",
    options: &["plaintext", "json"],
    default: Some("plaintext"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "comment meta add",
        alias: None,
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(add),
    },
    Command {
        path: "comment meta delete",
        alias: None,
        synopsis: "<id> [<key>] [<value>] [--all]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "comment meta get",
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
        path: "comment meta list",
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
        path: "comment meta patch",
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
        path: "comment meta pluck",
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
        path: "comment meta update",
        alias: Some("set"),
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(update),
    },
];

/// Comment_Meta_Command::check_object_id: the fetcher's get_check, then
/// `$comment->comment_ID`.
fn check_object_id(cli: &mut Cli, arg: &str) -> Result<i64, Halt> {
    let id = super::comment::int_arg(arg);
    match super::comment::get_comment(cli, id)? {
        Some(_) => Ok(id),
        // sprintf( '%d', $arg ).
        None => Err(cli.error(&format!("Could not find the comment with ID {id}."))),
    }
}

/// add_comment_meta and friends write to the ID they are given.
fn write_id(_cli: &mut Cli, id: i64) -> Result<i64, Halt> {
    Ok(id)
}

static COMMENT: Meta = Meta {
    ty: MetaType::Comment,
    name: "comment",
    check_object_id,
    write_id,
};

fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::list(&COMMENT, cli, args, assoc)
}
fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::get(&COMMENT, cli, args, assoc)
}
fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::delete(&COMMENT, cli, args, assoc)
}
fn add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::add(&COMMENT, cli, args, assoc)
}
fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::update(&COMMENT, cli, args, assoc)
}
fn pluck(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::pluck(&COMMENT, cli, args, assoc)
}
fn patch(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::patch(&COMMENT, cli, args, assoc)
}
