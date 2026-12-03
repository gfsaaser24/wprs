//! `wp post term` and `wp user term` (wp-cli/entity-command
//! CommandWithTerms, Post_Term_Command and User_Term_Command, WP-CLI
//! 2.11.0): list, add, set and remove.

use super::format::{Formatter, arg_string, out};
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::Value;
use wprs_rest::ObjectTerm;

const FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "yaml", "count", "ids"],
    default: Some("table"),
};

const BY: Param = Param {
    name: "by",
    desc: "Explicitly handle the term value as a slug or id.",
    options: &["slug", "id"],
    default: Some("slug"),
};

const LIST: &str = "<id> <taxonomy>... [--field=<field>] [--fields=<fields>] [--format=<format>]";
const ADD: &str = "<id> <taxonomy> <term>... [--by=<field>]";
const REMOVE: &str = "<id> <taxonomy> [<term>...] [--by=<field>] [--all]";

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "post term add",
        alias: None,
        synopsis: ADD,
        params: &[BY],
        run: Some(post_add),
    },
    Command {
        path: "post term list",
        alias: None,
        synopsis: LIST,
        params: &[FORMAT],
        run: Some(post_list),
    },
    Command {
        path: "post term remove",
        alias: None,
        synopsis: REMOVE,
        params: &[BY],
        run: Some(post_remove),
    },
    Command {
        path: "post term set",
        alias: None,
        synopsis: ADD,
        params: &[BY],
        run: Some(post_set),
    },
    Command {
        path: "user term add",
        alias: None,
        synopsis: ADD,
        params: &[BY],
        run: Some(user_add),
    },
    Command {
        path: "user term list",
        alias: None,
        synopsis: LIST,
        params: &[FORMAT],
        run: Some(user_list),
    },
    Command {
        path: "user term remove",
        alias: None,
        synopsis: REMOVE,
        params: &[BY],
        run: Some(user_remove),
    },
    Command {
        path: "user term set",
        alias: None,
        synopsis: ADD,
        params: &[BY],
        run: Some(user_set),
    },
];

/// CommandWithTerms::$obj_fields.
const FIELDS: &[&str] = &["term_id", "name", "slug", "taxonomy"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Object {
    Post,
    User,
}

impl Object {
    fn name(self) -> &'static str {
        match self {
            Object::Post => "post",
            Object::User => "user",
        }
    }
}

fn post_list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    list(cli, Object::Post, args, assoc)
}
fn user_list(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    list(cli, Object::User, args, assoc)
}
fn post_add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    set(cli, Object::Post, args, assoc, true)
}
fn user_add(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    set(cli, Object::User, args, assoc, true)
}
fn post_set(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    set(cli, Object::Post, args, assoc, false)
}
fn user_set(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    set(cli, Object::User, args, assoc, false)
}
fn post_remove(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    remove(cli, Object::Post, args, assoc)
}
fn user_remove(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    remove(cli, Object::User, args, assoc)
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

/// CommandWithTerms::taxonomy_exists(): get_object_taxonomies() of the
/// object type (Post_Term_Command fetches the post for its type).
fn taxonomy_exists(cli: &mut Cli, object: Object, id: &str, taxonomy: &str) -> Result<(), Halt> {
    let object_type = match object {
        Object::Post => {
            let row = super::post::fetch_check(cli, id)?;
            String::from_utf8_lossy(super::post::row_text(&row, "post_type")).into_owned()
        }
        Object::User => "user".to_string(),
    };
    if !wprs_model::registry::object_taxonomies(&object_type).contains(&taxonomy) {
        return Err(cli.error(&format!("Invalid taxonomy {taxonomy}.")));
    }
    Ok(())
}

/// CommandWithTerms::prepare_terms(): `--by=id` maps term IDs to slugs.
fn prepare_terms(
    cli: &mut Cli,
    assoc: &Assoc,
    terms: &[String],
    taxonomy: &str,
) -> Result<Vec<ObjectTerm>, Halt> {
    let by = assoc.get("by").map(arg_string).unwrap_or_default();
    if by != "id" {
        return Ok(terms
            .iter()
            .map(|t| ObjectTerm::Name(t.as_bytes().to_vec()))
            .collect());
    }
    let mut out = Vec::new();
    for term in terms {
        if let Some(row) = super::term::get_term_by(cli, "id", term, taxonomy)? {
            out.push(ObjectTerm::Name(
                super::post::row_text(&row, "slug").to_vec(),
            ));
        }
    }
    Ok(out)
}

fn label(terms: &[ObjectTerm]) -> &'static str {
    if terms.len() > 1 { "terms" } else { "term" }
}

fn list(cli: &mut Cli, object: Object, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let id = &args[0];
    let taxonomies = &args[1..];
    for taxonomy in taxonomies {
        taxonomy_exists(cli, object, id, taxonomy)?;
    }
    // wp_get_object_terms( $id, $taxonomies ): orderby name ASC.
    let object_id = int(id.as_bytes());
    let mut formatter = Formatter::new(assoc, FIELDS).prefix(object.name());
    if object_id == 0 {
        return show(cli, &mut formatter, Vec::new(), Vec::new());
    }
    let prefix = wprs_query::QueryContext::table_prefix(&cli.ctx);
    let list = taxonomies
        .iter()
        .map(|t| {
            format!(
                "'{}'",
                String::from_utf8_lossy(&wprs_db::esc_sql(t.as_bytes()))
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let ids = wprs_query::QueryContext::query_column(
        &mut cli.ctx,
        &format!(
            "SELECT t.term_id FROM {prefix}terms AS t INNER JOIN {prefix}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {prefix}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE tt.taxonomy IN ({list}) AND tr.object_id IN ({object_id}) ORDER BY t.name ASC"
        ),
    )
    .map_err(super::term::query_error)?;
    let ids: Vec<i64> = ids.iter().map(|id| int(id)).collect();
    let mut items = Vec::new();
    for term_id in &ids {
        let row = wprs_query::cache::get_term(&mut cli.ctx, *term_id, None)
            .map_err(super::term::query_error)?
            .ok_or_else(|| unsupported("a term row that vanished mid-query"))?;
        items.push(super::term::wp_term_vars(&row));
    }
    show(cli, &mut formatter, ids, items)
}

fn show(
    cli: &mut Cli,
    formatter: &mut Formatter,
    ids: Vec<i64>,
    items: Vec<wprs_php::PhpArray>,
) -> Result<(), Halt> {
    if formatter.format() == "ids" {
        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
        out(ids.join(" ").as_bytes());
        return Ok(());
    }
    formatter.display_items(cli, items)
}

fn set(
    cli: &mut Cli,
    object: Object,
    args: &[String],
    assoc: &Assoc,
    append: bool,
) -> Result<(), Halt> {
    let (id, taxonomy) = (&args[0], &args[1]);
    taxonomy_exists(cli, object, id, taxonomy)?;
    let terms = prepare_terms(cli, assoc, &args[2..], taxonomy)?;
    let result = wprs_rest::wp_set_object_terms_mixed(
        &mut cli.ctx,
        int(id.as_bytes()),
        &terms,
        taxonomy,
        append,
    )
    .map_err(super::term::rest_error)?;
    let label = label(&terms);
    let (done, verb) = if append {
        ("Added", "add")
    } else {
        ("Set", "set")
    };
    match result {
        Ok(_) => {
            cli.success(&format!("{done} {label}."));
            Ok(())
        }
        Err(_) => Err(cli.error(&format!("Failed to {verb} {label}."))),
    }
}

fn remove(cli: &mut Cli, object: Object, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (id, taxonomy) = (&args[0], &args[1]);
    taxonomy_exists(cli, object, id, taxonomy)?;
    let terms = prepare_terms(cli, assoc, &args[2..], taxonomy)?;
    let object_id = int(id.as_bytes());
    if assoc
        .get("all")
        .is_some_and(|a| super::format::truthy(&arg_string(a)))
    {
        if !terms.is_empty() {
            return Err(cli.error("No need to specify terms while removing all terms."));
        }
        wprs_rest::wp_delete_object_term_relationships(&mut cli.ctx, object_id, taxonomy)
            .map_err(super::term::rest_error)?;
        let mut message = "Removed all terms.";
        if taxonomy == "category" {
            let default = wprs_options::get(&mut cli.ctx, "default_category", None)
                .map_err(|e| super::error(&format!("wprs: {e}")))?
                .to_int();
            let default = if default != 0 { default } else { 1 };
            let result = wprs_rest::wp_set_object_terms_mixed(
                &mut cli.ctx,
                object_id,
                &[ObjectTerm::Id(default)],
                taxonomy,
                true,
            )
            .map_err(super::term::rest_error)?;
            if result.is_err() {
                return Err(cli.error("Failed to set default term."));
            }
            message = "Removed all terms and set default term.";
        }
        cli.success(message);
        return Ok(());
    }
    if terms.is_empty() {
        return Err(cli.error("Please specify one or more terms, or use --all."));
    }
    wprs_rest::wp_remove_object_terms(&mut cli.ctx, object_id, &terms, taxonomy)
        .map_err(super::term::rest_error)?;
    cli.success(&format!("Removed {}.", label(&terms)));
    Ok(())
}
