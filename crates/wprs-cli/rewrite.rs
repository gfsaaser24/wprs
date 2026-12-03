//! `wp rewrite` (wp-cli/rewrite-command Rewrite_Command, WP-CLI 2.11.0).
//!
//! wprs reads no `apache_modules` WP-CLI config, so `--hard` always warns
//! that regenerating .htaccess needs special configuration, and the hard
//! flush writes nothing: got_mod_rewrite() is false outside Apache. Single
//! site only, so the multisite warning and `/blog` prefix never apply.

use super::format::{Formatter, arg_string, truthy};
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::rewrite::{Matcher, Rewrite, rules_from_value, rules_to_value};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "rewrite flush",
        alias: None,
        synopsis: "[--hard]",
        params: &[],
        run: Some(flush),
    },
    Command {
        path: "rewrite list",
        alias: None,
        synopsis: "[--match=<url>] [--source=<source>] [--fields=<fields>] [--format=<format>]",
        params: &[Param {
            name: "format",
            desc: "Render output in a particular format.",
            options: &["table", "csv", "json", "count", "yaml"],
            default: Some("table"),
        }],
        run: Some(list),
    },
    Command {
        path: "rewrite structure",
        alias: None,
        synopsis: "<permastruct> [--category-base=<base>] [--tag-base=<base>] [--hard]",
        params: &[],
        run: Some(structure),
    },
];

const HTACCESS_WARNING: &str =
    "Regenerating a .htaccess file requires special configuration. See usage docs.";

fn option_error(error: wprs_options::OptionError) -> Halt {
    match error {
        wprs_options::OptionError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: {other}")),
    }
}

fn query_error(error: wprs_query::QueryError) -> Halt {
    match error {
        wprs_query::QueryError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: {other}")),
    }
}

/// Utils\get_flag_value( $assoc_args, 'hard' ).
fn hard(assoc: &Assoc) -> bool {
    assoc.get("hard").is_some_and(|a| truthy(&arg_string(a)))
}

/// Rewrite_Command::flush without the leading `--hard` warning.
pub(super) fn flush_rules(cli: &mut Cli) -> Result<(), Halt> {
    // flush_rewrite_rules() after wp_loaded: refresh_rewrite_rules() stores
    // the regenerated rules ('' under plain permalinks).
    for hook in ["rewrite_rules_array", "generate_rewrite_rules"] {
        if cli.ctx.hooks().has(hook, None, None).to_bool() {
            return Err(unsupported(format_args!("the {hook} hook")));
        }
    }
    let rewrite = Rewrite::load(&mut cli.ctx).map_err(query_error)?;
    let rules = if rewrite.using_permalinks() {
        rules_to_value(&rewrite.rewrite_rules())
    } else {
        Value::String(Vec::new())
    };
    wprs_options::update(&mut cli.ctx, "rewrite_rules", rules, &Value::Null)
        .map_err(option_error)?;
    if wprs_options::get(&mut cli.ctx, "rewrite_rules", None)
        .map_err(option_error)?
        .to_bool()
    {
        cli.success("Rewrite rules flushed.");
    } else {
        cli.warning("Rewrite rules are empty, possibly because of a missing permalink_structure option. Use 'wp rewrite list' to verify, or 'wp rewrite structure' to update permalink_structure.");
    }
    Ok(())
}

fn flush(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    if hard(assoc) {
        cli.warning(HTACCESS_WARNING);
    }
    flush_rules(cli)
}

/// `preg_replace( '#/+#', '/', '/' . str_replace( '#', '', $s ) )`.
fn normalise(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 1);
    for c in std::iter::once('/').chain(s.chars().filter(|&c| c != '#')) {
        if !(c == '/' && out.ends_with('/')) {
            out.push(c);
        }
    }
    out
}

/// `update_option( $name, $value )` when `get_option( $name ) !== $value`.
fn set_option(cli: &mut Cli, name: &str, value: &str) -> Result<(), Halt> {
    let current = wprs_options::get(&mut cli.ctx, name, None).map_err(option_error)?;
    if current != Value::String(value.as_bytes().to_vec()) {
        if cli
            .ctx
            .hooks()
            .has("permalink_structure_changed", None, None)
            .to_bool()
        {
            return Err(unsupported("the permalink_structure_changed action"));
        }
        wprs_options::update(
            &mut cli.ctx,
            name,
            Value::String(value.as_bytes().to_vec()),
            &Value::Null,
        )
        .map_err(option_error)?;
    }
    Ok(())
}

/// `! empty( $s )` for a string.
fn non_empty(s: &str) -> bool {
    !s.is_empty() && s != "0"
}

fn structure(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut permalink = if args[0] == "default" {
        String::new()
    } else {
        args[0].clone()
    };
    if non_empty(&permalink) {
        permalink = normalise(&permalink);
    }
    // WP_Rewrite::set_permalink_structure, set_category_base, set_tag_base.
    set_option(cli, "permalink_structure", &permalink)?;
    for (arg, option) in [("category-base", "category_base"), ("tag-base", "tag_base")] {
        if let Some(base) = assoc.get(arg) {
            let mut base = arg_string(base);
            if non_empty(&base) {
                base = normalise(&base);
            }
            set_option(cli, option, &base)?;
        }
    }
    cli.success("Rewrite structure set.");
    // WP_CLI::runcommand( 'rewrite flush[ --hard]' ) passes the child's
    // output through.
    if hard(assoc) {
        cli.warning(HTACCESS_WARNING);
        cli.warning(HTACCESS_WARNING);
    }
    flush_rules(cli)
}

/// `Utils\parse_url( $url )` path plus `?query`.
fn url_path_query(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.split('#').next().unwrap_or("");
    let (before, query) = match rest.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (rest, None),
    };
    let path = before.find('/').map_or("", |i| &before[i..]);
    match query {
        Some(q) => format!("{path}?{q}"),
        None => path.to_string(),
    }
}

fn list(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let stored = wprs_options::get(&mut cli.ctx, "rewrite_rules", None).map_err(option_error)?;
    let rules = if stored.to_bool() {
        match rules_from_value(&stored) {
            Some(rules) => rules.0,
            None => return Err(unsupported("a rewrite_rules option that is not an array")),
        }
    } else {
        cli.warning("No rewrite rules.");
        Vec::new()
    };
    let mut assoc = assoc.clone();
    for (key, default) in [
        ("source", ""),
        ("match", ""),
        ("format", "table"),
        ("fields", "match,query,source"),
    ] {
        if assoc.get(key).is_none() {
            assoc.set(key, Arg::Str(default.into()));
        }
    }
    let mut url = assoc.get("match").map(arg_string).unwrap_or_default();
    if non_empty(&url) {
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            url = url_path_query(&url);
        }
    }
    let source_filter = assoc.get("source").map(arg_string).unwrap_or_default();
    let rewrite = Rewrite::load(&mut cli.ctx).map_err(query_error)?;
    let by_source = rewrite.rules_by_source();
    for (source, _) in &by_source {
        for hook in [
            format!("{source}_rewrite_rules"),
            "post_tag_rewrite_rules".into(),
        ] {
            if cli.ctx.hooks().has(&hook, None, None).to_bool() {
                return Err(unsupported(format_args!("the {hook} filter")));
            }
        }
    }
    let subject = url.trim_matches('/').as_bytes().to_vec();
    let mut matcher = Matcher::new();
    let mut items = Vec::new();
    for (pattern, query) in rules {
        if non_empty(&url) && matcher.matches(&pattern, &subject).is_none() {
            continue;
        }
        let source = by_source
            .iter()
            .rev()
            .find(|(_, set)| set.0.iter().any(|(k, _)| *k == pattern))
            .map_or("other", |(name, _)| name);
        if non_empty(&source_filter) && source != source_filter {
            continue;
        }
        let mut item = PhpArray::new();
        let text = |s: &str| Value::String(s.as_bytes().to_vec());
        item.insert(Key::from_bytes(b"match".to_vec()), text(&pattern));
        item.insert(Key::from_bytes(b"query".to_vec()), text(&query));
        item.insert(Key::from_bytes(b"source".to_vec()), text(source));
        items.push(item);
    }
    Formatter::new(&assoc, &[]).display_items(cli, items)
}
