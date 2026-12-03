//! `wp user meta` (wp-cli/entity-command User_Meta_Command, WP-CLI 2.11.0).
//!
//! list, get, delete, add and update first replace the `<user>` argument
//! with the ID Fetchers\User finds (replace_login_with_user_id); pluck and
//! patch are not overridden, so they keep CommandWithMeta's identity
//! check_object_id and get_metadata's numeric-ID rule.

use super::meta::{self, Meta};
use super::{Assoc, Cli, Command, Halt, Param};
use wprs_model::meta::MetaType;
use wprs_php::Value;

const VALUE_FORMAT: Param = Param {
    name: "format",
    desc: "The serialization format for the value.",
    options: &["plaintext", "json"],
    default: Some("plaintext"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "user meta add",
        alias: None,
        synopsis: "<user> <key> <value> [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(add),
    },
    Command {
        path: "user meta delete",
        alias: None,
        synopsis: "<user> <key> [<value>]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "user meta get",
        alias: None,
        synopsis: "<user> <key> [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(get),
    },
    Command {
        path: "user meta list",
        alias: None,
        synopsis: "<user> [--keys=<keys>] [--fields=<fields>] [--format=<format>] [--orderby=<fields>] [--order=<order>] [--unserialize]",
        params: &[
            Param {
                name: "format",
                desc: "Render output in a particular format.",
                options: &["table", "csv", "json", "count", "yaml"],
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
        path: "user meta patch",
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
        path: "user meta pluck",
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
        path: "user meta update",
        alias: Some("set"),
        synopsis: "<user> <key> <value> [--format=<format>]",
        params: &[VALUE_FORMAT],
        run: Some(update),
    },
];

/// CommandWithMeta::check_object_id (identity) followed by get_metadata's
/// `is_numeric( $object_id )` and absint(): a non-numeric ID reads nothing.
fn check_object_id(_: &mut Cli, arg: &str) -> Result<i64, Halt> {
    let value = Value::String(arg.as_bytes().to_vec());
    Ok(match value.numeric_value() {
        Some(_) => value.to_int().saturating_abs(),
        None => 0,
    })
}

/// add_user_meta, update_user_meta and delete_user_meta write to the ID.
fn write_id(_: &mut Cli, id: i64) -> Result<i64, Halt> {
    Ok(id)
}

static USER: Meta = Meta {
    ty: MetaType::User,
    name: "user",
    check_object_id,
    write_id,
};

/// replace_login_with_user_id: `$args[0]` becomes the fetched user's ID.
fn replace_login_with_user_id(cli: &mut Cli, args: &[String]) -> Result<Vec<String>, Halt> {
    let id = super::user::fetch_check(cli, &args[0])?;
    let mut args = args.to_vec();
    args[0] = id.to_string();
    Ok(args)
}

fn list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let args = replace_login_with_user_id(cli, args)?;
    meta::list(&USER, cli, &args, assoc)
}
fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let args = replace_login_with_user_id(cli, args)?;
    meta::get(&USER, cli, &args, assoc)
}
fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let args = replace_login_with_user_id(cli, args)?;
    meta::delete(&USER, cli, &args, assoc)
}
fn add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let args = replace_login_with_user_id(cli, args)?;
    meta::add(&USER, cli, &args, assoc)
}
fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let args = replace_login_with_user_id(cli, args)?;
    meta::update(&USER, cli, &args, assoc)
}
fn pluck(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::pluck(&USER, cli, args, assoc)
}
fn patch(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    meta::patch(&USER, cli, args, assoc)
}
