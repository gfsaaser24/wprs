//! `wp comment` (wp-cli/entity-command Comment_Command, WP-CLI 2.11.0).
//!
//! get, exists, status, count, list, recount, delete, create, update and
//! the status changes. generate is listed so usage stays exact and fails
//! explicitly.

use super::format::{Formatter, arg_string, truthy};
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext, Row};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "comment approve",
        alias: None,
        synopsis: "<id>...",
        params: &[],
        run: Some(approve),
    },
    Command {
        path: "comment count",
        alias: None,
        synopsis: "[<post-id>]",
        params: &[],
        run: Some(count),
    },
    Command {
        path: "comment create",
        alias: None,
        synopsis: "[--<field>=<value>] [--porcelain]",
        params: &[],
        run: Some(super::comment_write::create),
    },
    Command {
        path: "comment delete",
        alias: None,
        synopsis: "<id>... [--force]",
        params: &[],
        run: Some(delete),
    },
    Command {
        path: "comment exists",
        alias: None,
        synopsis: "<id>",
        params: &[],
        run: Some(exists),
    },
    Command {
        path: "comment generate",
        alias: None,
        synopsis: "[--count=<number>] [--post_id=<post-id>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["progress", "ids"],
            default: Some("progress"),
        }],
        run: Some(super::comment_write::generate),
    },
    Command {
        path: "comment get",
        alias: None,
        synopsis: "<id> [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "yaml"],
            default: Some("table"),
        }],
        run: Some(get),
    },
    Command {
        path: "comment list",
        alias: None,
        synopsis: "[--<field>=<value>] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "ids", "csv", "json", "count", "yaml"],
            default: Some("table"),
        }],
        run: Some(super::comment_list::list),
    },
    Command {
        path: "comment meta",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "comment recount",
        alias: None,
        synopsis: "<id>...",
        params: &[],
        run: Some(recount),
    },
    Command {
        path: "comment spam",
        alias: None,
        synopsis: "<id>...",
        params: &[],
        run: Some(spam),
    },
    Command {
        path: "comment status",
        alias: None,
        synopsis: "<id>",
        params: &[],
        run: Some(status),
    },
    Command {
        path: "comment trash",
        alias: None,
        synopsis: "<id>...",
        params: &[],
        run: Some(trash),
    },
    Command {
        path: "comment unapprove",
        alias: None,
        synopsis: "<id>...",
        params: &[],
        run: Some(unapprove),
    },
    Command {
        path: "comment unspam",
        alias: None,
        synopsis: "<id>...",
        params: &[],
        run: Some(unspam),
    },
    Command {
        path: "comment untrash",
        alias: None,
        synopsis: "<id>...",
        params: &[],
        run: Some(untrash),
    },
    Command {
        path: "comment update",
        alias: None,
        synopsis: "<id>... --<field>=<value>",
        params: &[],
        run: Some(super::comment_write::update),
    },
];

/// WP_Comment's public properties in declaration order.
pub(super) const COMMENT_VARS: &[&str] = &[
    "comment_ID",
    "comment_post_ID",
    "comment_author",
    "comment_author_email",
    "comment_author_url",
    "comment_author_IP",
    "comment_date",
    "comment_date_gmt",
    "comment_content",
    "comment_karma",
    "comment_approved",
    "comment_agent",
    "comment_type",
    "comment_parent",
    "user_id",
];

/// WP_Comment::$post_fields.
const POST_FIELDS: &[&str] = &[
    "post_author",
    "post_date",
    "post_date_gmt",
    "post_content",
    "post_title",
    "post_excerpt",
    "post_status",
    "comment_status",
    "ping_status",
    "post_name",
    "to_ping",
    "pinged",
    "post_modified",
    "post_modified_gmt",
    "post_content_filtered",
    "post_parent",
    "guid",
    "menu_order",
    "post_type",
    "post_mime_type",
    "comment_count",
];

pub(super) fn query_error(e: wprs_query::QueryError) -> Halt {
    match e {
        wprs_query::QueryError::Unsupported(what) => unsupported(format_args!("{what}")),
        e => super::error(&format!("wprs: the comment query failed: {e}")),
    }
}

fn text(row: &Row, name: &str) -> Vec<u8> {
    super::post::row_text(row, name).to_vec()
}

/// PHP `(int) $arg`.
pub(super) fn int_arg(arg: &str) -> i64 {
    Value::String(arg.as_bytes().to_vec()).to_int()
}

/// get_comment( $id ) after WP_Comment::get_instance's `(int)` cast.
pub(super) fn get_comment(cli: &mut Cli, id: i64) -> Result<Option<Row>, Halt> {
    wprs_query::cache::get_comment(&mut cli.ctx, id).map_err(query_error)
}

/// A WP_Comment with the `url` property WP-CLI adds, as the formatter sees it.
pub(super) fn comment_item(cli: &mut Cli, row: &Row) -> Result<PhpArray, Halt> {
    let mut item = PhpArray::new();
    for name in COMMENT_VARS {
        item.insert(
            Key::from_bytes(name.as_bytes().to_vec()),
            Value::String(text(row, name)),
        );
    }
    // The protected properties of a fresh WP_Comment, seen by YAML output.
    item.insert(Key::from_bytes(b"\0*\0children".to_vec()), Value::Null);
    item.insert(
        Key::from_bytes(b"\0*\0populated_children".to_vec()),
        Value::Bool(false),
    );
    let mut post_fields = PhpArray::new();
    for (index, name) in POST_FIELDS.iter().enumerate() {
        post_fields.insert(
            Key::Int(index as i64),
            Value::String(name.as_bytes().to_vec()),
        );
    }
    item.insert(
        Key::from_bytes(b"\0*\0post_fields".to_vec()),
        Value::Array(post_fields),
    );
    let url = wprs_theme::comments::comment_link(&mut cli.ctx, row)
        .map_err(|e| unsupported(format_args!("get_comment_link here ({e:?})")))?;
    item.insert(Key::from_bytes(b"url".to_vec()), Value::String(url));
    Ok(item)
}

fn get(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let Some(row) = get_comment(cli, int_arg(&args[0]))? else {
        return Err(cli.error("Invalid comment ID."));
    };
    let item = comment_item(cli, &row)?;
    let mut assoc = assoc.clone();
    // `empty( $assoc_args['fields'] )`: every property of the comment.
    if assoc
        .get("fields")
        .is_some_and(|fields| !truthy(&arg_string(fields)))
    {
        assoc.remove("fields");
    }
    let mut keys: Vec<&str> = COMMENT_VARS.to_vec();
    keys.push("url");
    Formatter::new(&assoc, &keys)
        .prefix("comment")
        .display_item(cli, item)
}

fn exists(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    if get_comment(cli, int_arg(&args[0]))?.is_some() {
        cli.success(&format!("Comment with ID {} exists.", args[0]));
    }
    Ok(())
}

/// wp_get_comment_status.
fn status(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let status = get_comment(cli, int_arg(&args[0]))?.and_then(|row| {
        match super::post::row_text(&row, "comment_approved") {
            b"1" => Some("approved"),
            b"0" => Some("unapproved"),
            b"spam" => Some("spam"),
            b"trash" => Some("trash"),
            _ => None,
        }
    });
    match status {
        Some(status) => {
            cli.line(status.as_bytes());
            Ok(())
        }
        None => Err(cli.error(&format!("Could not check status of comment {}.", args[0]))),
    }
}

/// wp_count_comments( $post_id ) over get_comment_count: one
/// WP_Comment_Query count per status, which leaves out the 'note' type.
fn count(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let post_id = args.first().map_or(0, |arg| int_arg(arg));
    let [approved, moderated, spam, trash, post_trashed] = comment_counts(cli, post_id)?;
    let all = approved + moderated;
    // get_comment_count's key order, `moderated` appended by
    // wp_count_comments, then total_comments moved to the end by WP-CLI.
    for (status, count) in [
        ("approved", approved),
        ("spam", spam),
        ("trash", trash),
        ("post-trashed", post_trashed),
        ("all", all),
        ("moderated", moderated),
        ("total_comments", all + spam),
    ] {
        cli.line(format!("{:<17}{count}", format!("{status}:")).as_bytes());
    }
    Ok(())
}

/// get_comment_count( $post_id ) under wp_count_comments: the approved,
/// moderated, spam, trash and post-trashed totals.
pub(super) fn comment_counts(cli: &mut Cli, post_id: i64) -> Result<[i64; 5], Halt> {
    for hook in [
        "wp_count_comments",
        "comments_pre_query",
        "comments_clauses",
    ] {
        if wprs_hooks::HookContext::hooks(&mut cli.ctx)
            .has(hook, None, None)
            .to_bool()
        {
            return Err(unsupported(format_args!("a hooked {hook} filter")));
        }
    }
    let prefix = cli.ctx.table_prefix();
    let post = if post_id > 0 {
        format!(" AND comment_post_ID = {post_id}")
    } else {
        String::new()
    };
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT comment_approved, COUNT(*) FROM {prefix}comments WHERE comment_type NOT IN ('note'){post} GROUP BY comment_approved"
        ))
        .map_err(|e| super::error(&format!("wprs: the comment query failed: {e}")))?;
    let (mut approved, mut moderated, mut spam, mut trash, mut post_trashed) = (0, 0, 0, 0, 0);
    for row in rows {
        let mut cols = row.into_iter().map(|(_, v)| v.unwrap_or_default());
        let status = cols.next().unwrap_or_default();
        let total = Value::String(cols.next().unwrap_or_default()).to_int();
        match status.as_slice() {
            b"1" => approved += total,
            b"0" => moderated += total,
            b"spam" => spam += total,
            b"trash" => trash += total,
            b"post-trashed" => post_trashed += total,
            _ => {}
        }
    }
    Ok([approved, moderated, spam, trash, post_trashed])
}

fn rest_error(e: wprs_rest::RestError) -> Halt {
    match e {
        wprs_rest::RestError::Unsupported(part) => unsupported(part),
        e => super::error(&format!("wprs: the comment write failed: {e:?}")),
    }
}

/// Comment_Command::check_server_name: WP-CLI runs without a URL here.
fn check_server_name(cli: &mut Cli) {
    if !cli.server_name_set {
        cli.warning(
            "Site url not set - defaulting to 'example.com'. Any notification emails sent to post author may appear to come from 'example.com'.",
        );
        cli.server_name_set = true;
    }
}

/// Comment_Command::call: wp_{trash,untrash,spam,unspam}_comment( absint( $id ) ).
fn call(
    cli: &mut Cli,
    args: &[String],
    func: fn(&mut crate::Ctx, i64) -> Result<bool, wprs_rest::RestError>,
    success: &str,
    failure: &str,
) -> Result<(), Halt> {
    for arg in args {
        let id = int_arg(arg).unsigned_abs() as i64;
        if !func(&mut cli.ctx, id).map_err(rest_error)? {
            return Err(cli.error(&failure.replace("%s", &format!("comment {id}"))));
        }
        cli.success(&success.replace("%s", &format!("comment {id}")));
    }
    Ok(())
}

fn trash(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    call(
        cli,
        args,
        wprs_rest::trash_comment,
        "Trashed %s.",
        "Failed trashing %s.",
    )
}

fn untrash(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    check_server_name(cli);
    call(
        cli,
        args,
        wprs_rest::untrash_comment,
        "Untrashed %s.",
        "Failed untrashing %s.",
    )
}

fn spam(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    call(
        cli,
        args,
        wprs_rest::spam_comment,
        "Marked %s as spam.",
        "Failed marking %s as spam.",
    )
}

fn unspam(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    check_server_name(cli);
    call(
        cli,
        args,
        wprs_rest::unspam_comment,
        "Unspammed %s.",
        "Failed unspamming %s.",
    )
}

/// Comment_Command::set_status: the fetcher's get_check, then
/// wp_set_comment_status( $id, $status, true ), whose WP_Error is fatal.
fn set_status(cli: &mut Cli, args: &[String], status: &[u8], verb: &str) -> Result<(), Halt> {
    check_server_name(cli);
    for arg in args {
        let Some(row) = get_comment(cli, int_arg(arg))? else {
            return Err(cli.error(&format!(
                "Could not find the comment with ID {}.",
                int_arg(arg)
            )));
        };
        let id = int_arg(&String::from_utf8_lossy(&text(&row, "comment_ID")));
        if !wprs_rest::set_comment_status(&mut cli.ctx, id, status).map_err(rest_error)? {
            return Err(cli.error("Could not update comment status."));
        }
        cli.success(&format!("{verb} comment {id}."));
    }
    Ok(())
}

fn approve(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    set_status(cli, args, b"approve", "Approved")
}

fn unapprove(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    set_status(cli, args, b"hold", "Unapproved")
}

/// Comment_Command::delete through CommandWithDBObject::_delete: each
/// failure is a warning and the exit status is the last comment's.
fn delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let force = assoc.get("force").is_some_and(|v| truthy(&arg_string(v)));
    let mut exit = 0;
    for arg in args {
        let id = int_arg(arg);
        // wp_get_comment_status( $comment_id ) before the delete. Both it and
        // wp_delete_comment() call get_comment() on the raw argument, which
        // finds nothing for a non-numeric string.
        let comment = if is_numeric(arg) {
            get_comment(cli, id)?
        } else {
            None
        };
        let trashed = comment
            .as_ref()
            .is_some_and(|row| super::post::row_text(row, "comment_approved") == b"trash");
        let deleted = if comment.is_none() {
            Ok(false)
        } else if force {
            wprs_rest::force_delete_comment(&mut cli.ctx, id)
        } else {
            wprs_rest::delete_or_trash_comment(&mut cli.ctx, id)
        }
        .map_err(rest_error)?;
        exit = if deleted {
            let verb = if force || trashed {
                "Deleted"
            } else {
                "Trashed"
            };
            cli.success(&format!("{verb} comment {arg}."));
            0
        } else {
            cli.warning(&format!("Failed deleting comment {arg}."));
            1
        };
    }
    if exit == 0 { Ok(()) } else { Err(Halt(exit)) }
}

/// Comment_Command::recount: wp_update_comment_count( $id ), then the
/// post's stored count.
fn recount(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    for arg in args {
        let id = int_arg(arg);
        if Value::String(arg.as_bytes().to_vec()).to_bool() && id > 0 && !is_numeric(arg) {
            // get_post( $id ) is null after the count update, and PHP warns
            // about reading its properties.
            return Err(unsupported("wp comment recount of a non-numeric post ID"));
        }
        let updated = Value::String(arg.as_bytes().to_vec()).to_bool()
            && wprs_rest::update_comment_count(&mut cli.ctx, id).map_err(rest_error)?;
        if !updated {
            cli.warning(&format!("Post {arg} doesn't exist."));
            continue;
        }
        let post = wprs_query::cache::get_post(&mut cli.ctx, id)
            .map_err(query_error)?
            .unwrap_or_default();
        let count =
            String::from_utf8_lossy(super::post::row_text(&post, "comment_count")).into_owned();
        cli.log(format!("Updated post {id} comment count to {count}.").as_bytes());
    }
    Ok(())
}

/// PHP is_numeric() on a command-line argument.
pub(super) fn is_numeric(arg: &str) -> bool {
    Value::String(arg.as_bytes().to_vec())
        .numeric_value()
        .is_some()
}
