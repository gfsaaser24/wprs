//! `wp comment create` and `wp comment update` (Comment_Command, WP-CLI
//! 2.11.0): CommandWithDBObject::_create over wp_insert_comment( $assoc_args )
//! and ::_update over wp_update_comment( $params ).
//!
//! WP-CLI slashes the arguments and both functions unslash them, so values
//! reach the row as typed. wp_insert_comment runs no comment filters;
//! wp_update_comment runs wp_filter_comment and comment_save_pre.

use super::comment::{get_comment, is_numeric};
use super::format::{arg_string, truthy};
use super::post::row_text;
use super::{Arg, Assoc, Cli, Halt, unsupported};
use wprs_formatting::comment::{addslashes, convert_invalid_entities, stripslashes};
use wprs_model::{Field, RowContext};
use wprs_php::Value;
use wprs_query::Row;

fn port_error(e: impl std::fmt::Display) -> Halt {
    unsupported(format_args!("this comment write: {e}"))
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

/// get_post( $value ): only numeric values look the post up.
fn post_exists(cli: &mut Cli, value: &Arg) -> Result<bool, Halt> {
    let Arg::Str(raw) = value else {
        return Ok(false);
    };
    if !is_numeric(raw) {
        return Ok(false);
    }
    let id = int(raw.as_bytes());
    if id <= 0 {
        return Ok(false);
    }
    Ok(wprs_query::cache::get_post(&mut cli.ctx, id)
        .map_err(super::comment::query_error)?
        .is_some())
}

/// wpdb::process_fields for the comments table: a value longer than its
/// column (wpdb::get_col_length), or text that strip_invalid_text would
/// change, makes the insert or update return false.
fn fits_columns(fields: &[(&str, Field)]) -> bool {
    fields.iter().all(|(name, value)| {
        let Field::Text(text) = value else {
            return true;
        };
        let Ok(text) = std::str::from_utf8(text) else {
            return false;
        };
        match *name {
            "comment_author" => text.len() <= 255,
            "comment_content" => text.len() <= 65535,
            "comment_author_email" | "comment_author_IP" => text.chars().count() <= 100,
            "comment_author_url" => text.chars().count() <= 200,
            "comment_agent" => text.chars().count() <= 255,
            "comment_approved" | "comment_type" => text.chars().count() <= 20,
            _ => true,
        }
    })
}

/// A comments column with its wpdb field type: %d columns take intval().
fn column(name: &'static str, value: Vec<u8>) -> (&'static str, Field) {
    match name {
        "comment_post_ID" | "comment_karma" | "comment_parent" | "user_id" => {
            (name, Field::Int(int(&value)))
        }
        _ => (name, Field::Text(value)),
    }
}

/// Comment_Command::create.
pub(super) fn create(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    // _create unsets comment_ID; wp_insert_comment never reads it.
    let given = |name: &str| assoc.get(name).map(|v| arg_string(v).into_bytes());
    if let Some(value) = assoc.get("comment_post_ID")
        && !post_exists(cli, value)?
    {
        return Err(cli.error(&format!("Can't find post {}.", arg_string(value))));
    }
    crate::comment_post::require_object_hooks_unhooked(&mut cli.ctx, &[]).map_err(port_error)?;
    let date = match given("comment_date") {
        Some(date) => date,
        None => wprs_theme::date::current_time_mysql(&mut cli.ctx, false)
            .map_err(port_error)?
            .into_bytes(),
    };
    let date_gmt = match given("comment_date_gmt") {
        Some(date) => date,
        None => wprs_rest::gmt_from_date(&mut cli.ctx, &date).map_err(rest_error)?,
    };
    let approved = given("comment_approved").unwrap_or_else(|| b"1".to_vec());
    let kind = given("comment_type")
        .filter(|kind| truthy(&String::from_utf8_lossy(kind)))
        .unwrap_or_else(|| b"comment".to_vec());
    let post_id = given("comment_post_ID").unwrap_or_else(|| b"0".to_vec());
    let text = |name: &str| given(name).unwrap_or_default();
    let fields = vec![
        column("comment_post_ID", post_id.clone()),
        column("comment_author_IP", text("comment_author_IP")),
        column("comment_author", text("comment_author")),
        column("comment_author_email", text("comment_author_email")),
        column("comment_author_url", text("comment_author_url")),
        column("comment_date", date),
        column("comment_date_gmt", date_gmt),
        column("comment_content", text("comment_content")),
        column(
            "comment_karma",
            given("comment_karma").unwrap_or_else(|| b"0".to_vec()),
        ),
        column("comment_approved", approved.clone()),
        column("comment_agent", text("comment_agent")),
        column("comment_type", kind),
        column(
            "comment_parent",
            given("comment_parent").unwrap_or_else(|| b"0".to_vec()),
        ),
        column("user_id", given("user_id").unwrap_or_else(|| b"0".to_vec())),
    ];
    if !fits_columns(&fields) {
        return Err(cli.error("Could not create comment."));
    }
    let id = cli
        .ctx
        .insert_row("comments", &fields)
        .map_err(|e| port_error(format_args!("{e:?}")))? as i64;
    if int(&approved) == 1 {
        wprs_rest::update_comment_count(&mut cli.ctx, int(&post_id)).map_err(rest_error)?;
    }
    // clean_comment_cache( $id ); comment_meta from the command line is a
    // string, never the array wp_insert_comment stores.
    wprs_query::cache::clean_comment_cache(&mut cli.ctx, &[id]);
    if assoc
        .get("porcelain")
        .is_some_and(|v| truthy(&arg_string(v)))
    {
        cli.line(id.to_string().as_bytes());
    } else {
        cli.success(&format!("Created comment {id}."));
    }
    Ok(())
}

fn rest_error(e: wprs_rest::RestError) -> Halt {
    match e {
        wprs_rest::RestError::Unsupported(part) => unsupported(part),
        e => super::error(&format!("wprs: the comment write failed: {e:?}")),
    }
}

/// Comment_Command::update: each failure is a warning with the WP_Error's
/// (empty) message, and the exit status is the last comment's.
pub(super) fn update(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    if assoc.iter().next().is_none() {
        return Err(cli.error("Need some fields to update."));
    }
    let mut status = 0;
    for arg in args {
        status = if update_comment(cli, arg, assoc)? {
            cli.success(&format!("Updated comment {arg}."));
            0
        } else {
            // new WP_Error( 'Could not update comment.' ) has no message.
            cli.warning("");
            1
        };
    }
    if status == 0 {
        Ok(())
    } else {
        Err(Halt(status))
    }
}

/// The wp_transition_comment_status() name of a status.
fn transition_name(status: &[u8]) -> String {
    match status {
        b"0" | b"hold" => "unapproved".into(),
        b"1" | b"approve" => "approved".into(),
        other => String::from_utf8_lossy(other).into_owned(),
    }
}

/// wp_update_comment( array_merge( $assoc_args, [ 'comment_ID' => $id ] ) ):
/// truthy only when the update changed the row.
fn update_comment(cli: &mut Cli, raw_id: &str, assoc: &Assoc) -> Result<bool, Halt> {
    let old: Option<Row> = if is_numeric(raw_id) {
        get_comment(cli, int(raw_id.as_bytes()))?
    } else {
        None
    };
    let Some(old) = old else {
        return Ok(false);
    };
    if let Some(value) = assoc.get("comment_post_ID")
        && truthy(&arg_string(value))
        && !post_exists(cli, value)?
    {
        return Ok(false);
    }
    let id = int(row_text(&old, "comment_ID"));
    let stored = |name: &str| row_text(&old, name).to_vec();
    let given = |name: &str| assoc.get(name).map(|v| arg_string(v).into_bytes());
    // array_merge( wp_slash( $comment ), $commentarr ): the new value wins.
    let merged = |name: &str| given(name).unwrap_or_else(|| stored(name));
    let old_status = stored("comment_approved");
    let kind = merged("comment_type");
    crate::comment_post::require_object_hooks_unhooked(
        &mut cli.ctx,
        &[
            "comment_save_pre",
            "wp_update_comment_data",
            "edit_comment",
            "transition_comment_status",
        ],
    )
    .map_err(port_error)?;
    // kses_init adds wp_filter_kses for a user without unfiltered_html;
    // otherwise wp_update_comment adds it when the comment's user lacks it.
    let stored_user = int(row_text(&old, "user_id"));
    let kses = !wprs_auth::capabilities::current_user_can(&mut cli.ctx, b"unfiltered_html", &[])
        .map_err(|e| port_error(format_args!("{e:?}")))?
        || !wprs_auth::capabilities::user_can(&mut cli.ctx, stored_user, b"unfiltered_html", &[])
            .map_err(|e| port_error(format_args!("{e:?}")))?;
    // wp_filter_comment on the slashed array; then wp_unslash.
    let [author, email, url, content] = crate::comment_post::filter_comment_strings(
        &mut cli.ctx,
        addslashes(&merged("comment_author")),
        addslashes(&merged("comment_author_email")),
        addslashes(&merged("comment_author_url")),
        addslashes(&merged("comment_content")),
        kses,
    )
    .map_err(port_error)?;
    // pre_user_id prefers user_ID over user_id.
    let user_id = given("user_ID").unwrap_or_else(|| merged("user_id"));
    // comment_save_pre: convert_invalid_entities, balanceTags.
    let mut content = convert_invalid_entities(&stripslashes(&content));
    if wprs_options::get(&mut cli.ctx, "use_balanceTags", None)
        .map_err(|e| port_error(format_args!("{e:?}")))?
        .to_int()
        == 1
    {
        content = wprs_formatting::balance::force_balance_tags(&content)
            .map_err(|e| port_error(format_args!("{e:?}")))?;
    }
    let date = merged("comment_date");
    let date_gmt = wprs_rest::gmt_from_date(&mut cli.ctx, &date).map_err(rest_error)?;
    let approved = match merged("comment_approved").as_slice() {
        b"hold" => b"0".to_vec(),
        b"approve" => b"1".to_vec(),
        other => other.to_vec(),
    };
    let post_id = merged("comment_post_ID");
    let fields = vec![
        column("comment_post_ID", post_id.clone()),
        column("comment_author", stripslashes(&author)),
        column("comment_author_email", stripslashes(&email)),
        column("comment_author_url", stripslashes(&url)),
        column("comment_author_IP", merged("comment_author_IP")),
        column("comment_date", date),
        column("comment_date_gmt", date_gmt),
        column("comment_content", content),
        column("comment_karma", merged("comment_karma")),
        column("comment_approved", approved.clone()),
        column("comment_agent", merged("comment_agent")),
        column("comment_type", kind.clone()),
        column("comment_parent", merged("comment_parent")),
        column("user_id", user_id),
    ];
    if !fits_columns(&fields) {
        return Ok(false);
    }
    // wp_transition_comment_status( new, old, $comment ) after the write.
    let new_name = transition_name(&approved);
    let old_name = transition_name(&old_status);
    let kind_name = String::from_utf8_lossy(&kind).into_owned();
    crate::comment_post::require_object_hooks_unhooked(
        &mut cli.ctx,
        &[
            &format!("comment_{old_name}_to_{new_name}"),
            &format!("comment_{new_name}_{kind_name}"),
        ],
    )
    .map_err(port_error)?;
    let changed = cli
        .ctx
        .update_rows("comments", &fields, &[("comment_ID", Field::Int(id))])
        .map_err(|e| port_error(format_args!("{e:?}")))?;
    wprs_query::cache::clean_comment_cache(&mut cli.ctx, &[id]);
    wprs_rest::update_comment_count(&mut cli.ctx, int(&post_id)).map_err(rest_error)?;
    Ok(changed > 0)
}

/// A whole-number `--count` or `--post_id`; anything PHP would juggle
/// otherwise stays unported.
fn whole_number(assoc: &Assoc, name: &str, default: i64) -> Result<i64, Halt> {
    match assoc.get(name) {
        None => Ok(default),
        Some(value) => {
            let text = arg_string(value);
            match text.parse::<i64>() {
                Ok(n) if text.trim() == text => Ok(n),
                _ => Err(unsupported(format!("wp comment generate --{name}={text}"))),
            }
        }
    }
}

/// Comment_Command::generate: `count` comments "Comment {index}" over
/// wp_insert_comment, numbered from wp_count_comments()->total_comments.
pub(super) fn generate(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let count = whole_number(assoc, "count", 100)?;
    let post_id = whole_number(assoc, "post_id", 0)?;
    let format = assoc
        .get("format")
        .map_or_else(|| "progress".to_owned(), arg_string);
    if format == "progress" && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        return Err(unsupported(
            "wp comment generate's progress bar on a terminal",
        ));
    }
    crate::comment_post::require_object_hooks_unhooked(&mut cli.ctx, &[]).map_err(port_error)?;
    let [approved, moderated, spam, _, _] = super::comment::comment_counts(cli, 0)?;
    let total = approved + moderated + spam;
    let limit = total + count;
    let mut out = Vec::new();
    for index in total..limit {
        let date = wprs_theme::date::current_time_mysql(&mut cli.ctx, false)
            .map_err(port_error)?
            .into_bytes();
        let date_gmt = wprs_rest::gmt_from_date(&mut cli.ctx, &date).map_err(rest_error)?;
        let fields = vec![
            column("comment_post_ID", post_id.to_string().into_bytes()),
            column("comment_author_IP", Vec::new()),
            column("comment_author", Vec::new()),
            column("comment_author_email", Vec::new()),
            column("comment_author_url", Vec::new()),
            column("comment_date", date),
            column("comment_date_gmt", date_gmt),
            column("comment_content", format!("Comment {index}").into_bytes()),
            column("comment_karma", b"0".to_vec()),
            column("comment_approved", b"1".to_vec()),
            column("comment_agent", Vec::new()),
            column("comment_type", b"comment".to_vec()),
            column("comment_parent", b"0".to_vec()),
            column("user_id", b"0".to_vec()),
        ];
        let id = cli
            .ctx
            .insert_row("comments", &fields)
            .map_err(|e| port_error(format_args!("{e:?}")))? as i64;
        wprs_rest::update_comment_count(&mut cli.ctx, post_id).map_err(rest_error)?;
        wprs_query::cache::clean_comment_cache(&mut cli.ctx, &[id]);
        if format == "ids" {
            out.extend_from_slice(id.to_string().as_bytes());
            if index < limit - 1 {
                out.push(b' ');
            }
        }
    }
    if !out.is_empty() {
        use std::io::Write as _;
        let _ = std::io::stdout().lock().write_all(&out);
    }
    Ok(())
}
