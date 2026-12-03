//! `wp export` (wp-cli/export-command, WP-CLI 2.11.0): Export_Command's
//! argument checks, WP_Export_Query, WP_Export_WXR_Formatter, the stdout and
//! split-file writers, and the XML that Oxymel's DOMDocument prints.
//!
//! Queries are the command's own SQL, so rows come back in the order MySQL
//! gives WP-CLI. Structured meta values, stored as JSON here (SPEC §5.3), are
//! written PHP-serialized. Refused explicitly: filters on the export hooks,
//! non-builtin taxonomies, an RSS2 site icon and date strings other than
//! `Y-m-d`, `Y-m` and `Y-m-d H:i:s` (strtotime() is not ported).

use super::comment::is_numeric;
use super::format::arg_string;
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use std::collections::HashMap;
use std::io::Write as _;
use wprs_hooks::HookContext as _;
use wprs_php::Value;
use wprs_query::{QueryContext as _, Row};

pub(super) static COMMANDS: &[Command] = &[Command {
    path: "export",
    alias: None,
    synopsis: "[--dir=<dirname>] [--stdout] [--skip_comments] [--max_file_size=<MB>] [--filename_format=<format>] [--include_once=<before_posts>] [--allow_orphan_terms] [--start_date=<date>] [--end_date=<date>] [--post_type=<post-type>] [--post_type__not_in=<post-type>] [--post__in=<pid>] [--with_attachments] [--start_id=<pid>] [--max_num_posts=<num>] [--author=<author>] [--category=<name|id>] [--post_status=<status>]",
    params: &[
        Param {
            name: "max_file_size",
            desc: "A single export file should have this many megabytes. -1 for unlimited.",
            options: &[],
            default: Some("15"),
        },
        Param {
            name: "post_type",
            desc: "Export only posts with this post_type. Separate multiple post types with a",
            options: &[],
            default: Some("any"),
        },
    ],
    run: Some(export),
}];

/// get_post_types( array( 'can_export' => true ) ), in registration order.
const EXPORT_TYPES: [&str; 12] = [
    "post",
    "page",
    "attachment",
    "nav_menu_item",
    "custom_css",
    "wp_block",
    "wp_template",
    "wp_template_part",
    "wp_global_styles",
    "wp_navigation",
    "wp_font_family",
    "wp_font_face",
];

/// The before_posts sections, in WP_Export_WXR_Formatter's order.
const SECTIONS: [&str; 8] = [
    "header",
    "site_metadata",
    "authors",
    "categories",
    "tags",
    "nav_menu_terms",
    "custom_taxonomies_terms",
    "rss2_head_action",
];

/// Filters the export runs that wprs does not apply.
const UNHOOKED: [&str; 9] = [
    "the_content_export",
    "the_excerpt_export",
    "the_title_export",
    "wxr_export_skip_postmeta",
    "get_the_generator_export",
    "the_generator",
    "get_the_guid",
    "get_the_author_login",
    "wp_export_new_file",
];

const QUERY_CHUNK: usize = 100;

fn db(e: impl std::fmt::Display) -> Halt {
    super::error(&format!("wprs: the export query failed: {e}"))
}

fn feed(e: wprs_feeds::FeedError) -> Halt {
    match e {
        wprs_feeds::FeedError::Unsupported(part) => unsupported(part),
        e => db(e),
    }
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    super::post::row_text(row, name).to_vec()
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `$wpdb->prepare( '%s', $value )`.
fn quote(value: &[u8]) -> String {
    format!("'{}'", lossy(&wprs_db::esc_sql(value)))
}

/// _wp_export_build_IN_condition( $column, $values ) with '%s'.
fn in_condition<T: AsRef<[u8]>>(column: &str, values: &[T]) -> String {
    if values.is_empty() {
        return String::new();
    }
    let list: Vec<String> = values.iter().map(|v| quote(v.as_ref())).collect();
    format!("{column} IN ({})", list.join(", "))
}

/// PHP's empty() of an associative argument.
fn empty(arg: Option<&Arg>) -> bool {
    match arg {
        None | Some(Arg::Bool(false)) => true,
        Some(Arg::Bool(true)) => false,
        Some(Arg::Str(s)) => s.is_empty() || s == "0",
    }
}

/// PHP's (int) of an argument.
fn arg_int(arg: &Arg) -> i64 {
    match arg {
        Arg::Bool(b) => i64::from(*b),
        Arg::Str(s) => int(s.as_bytes()),
    }
}

/// is_numeric() of an argument: booleans are not numeric.
fn arg_numeric(arg: &Arg) -> Option<f64> {
    match arg {
        Arg::Bool(_) => None,
        Arg::Str(s) if is_numeric(s) => {
            Value::String(s.as_bytes().to_vec())
                .numeric_value()
                .map(|v| match v {
                    Value::Int(n) => n as f64,
                    Value::Float(f) => f,
                    _ => 0.0,
                })
        }
        Arg::Str(_) => None,
    }
}

/// strtotime() for the date forms wprs parses: Some(None) is false.
fn strtotime(text: &str) -> Result<Option<i64>, Halt> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let parse_ymd = |y: &str, m: &str, d: &str| -> Option<Option<i64>> {
        if y.len() != 4 || !(1..=2).contains(&m.len()) || !(1..=2).contains(&d.len()) {
            return None;
        }
        let (y, m, d): (i32, u32, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
        if !(1..=12).contains(&m) {
            return Some(None);
        }
        if !(1..=31).contains(&d) {
            return None;
        }
        // Day overflow rolls into the next month, as mktime() does.
        let first = chrono::NaiveDate::from_ymd_opt(y, m, 1)?;
        let date = first + chrono::Duration::days(d - 1);
        Some(Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp()))
    };
    let parts: Vec<&str> = t.split('-').collect();
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let parsed = match parts.as_slice() {
        [y, m] if all_digits(y) && all_digits(m) => parse_ymd(y, m, "1"),
        [y, m, d] if all_digits(y) && all_digits(m) && all_digits(d) => parse_ymd(y, m, d),
        _ => chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S")
            .ok()
            .map(|dt| Some(dt.and_utc().timestamp())),
    };
    parsed.ok_or_else(|| unsupported(format_args!("strtotime( '{text}' )")))
}

/// date( $format, $timestamp ) in UTC (WordPress sets the PHP time zone).
fn date(format: &str, timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|d| d.format(format).to_string())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The XML DOMDocument::saveXML() prints with formatOutput on.

enum Node {
    Element {
        name: &'static str,
        attributes: Vec<(&'static str, Vec<u8>)>,
        /// Text content, already escaped for output.
        text: Vec<u8>,
        children: Vec<Node>,
    },
    Cdata(Vec<u8>),
}

/// createElement( $name, $value ): entity and character references in the
/// value are parsed; an unterminated reference leaves the element empty.
fn element_text(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let push = |out: &mut Vec<u8>, c: u8| match c {
        b'&' => out.extend_from_slice(b"&amp;"),
        b'<' => out.extend_from_slice(b"&lt;"),
        b'>' => out.extend_from_slice(b"&gt;"),
        b'\r' => out.extend_from_slice(b"&#13;"),
        c => out.push(c),
    };
    let mut i = 0;
    while i < value.len() {
        let c = value[i];
        if c != b'&' {
            push(&mut out, c);
            i += 1;
            continue;
        }
        let Some(end) = value[i..].iter().position(|b| *b == b';').map(|p| i + p) else {
            return Vec::new();
        };
        let reference = &value[i + 1..end];
        if let Some(number) = reference.strip_prefix(b"#") {
            let code = match number
                .strip_prefix(b"x")
                .or_else(|| number.strip_prefix(b"X"))
            {
                Some(hex) if !hex.is_empty() && hex.iter().all(u8::is_ascii_hexdigit) => {
                    u32::from_str_radix(&lossy(hex), 16).ok()
                }
                None if !number.is_empty() && number.iter().all(u8::is_ascii_digit) => {
                    lossy(number).parse().ok()
                }
                _ => return Vec::new(),
            };
            if let Some(ch) = code.filter(|c| *c != 0).and_then(char::from_u32) {
                let mut buf = [0u8; 4];
                for b in ch.encode_utf8(&mut buf).bytes() {
                    push(&mut out, b);
                }
            }
        } else {
            let valid = reference
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_' || *b == b':' || *b >= 0x80)
                && reference.iter().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'_' | b':' | b'.' | b'-')
                        || *b >= 0x80
                });
            if !valid {
                return Vec::new();
            }
            match reference {
                b"amp" => push(&mut out, b'&'),
                b"lt" => push(&mut out, b'<'),
                b"gt" => push(&mut out, b'>'),
                b"quot" => out.push(b'"'),
                b"apos" => out.push(b'\''),
                _ => out.extend_from_slice(&value[i..=end]),
            }
        }
        i = end + 1;
    }
    out
}

fn attribute_text(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for ch in String::from_utf8_lossy(value).chars() {
        match ch {
            '&' => out.extend_from_slice(b"&amp;"),
            '<' => out.extend_from_slice(b"&lt;"),
            '>' => out.extend_from_slice(b"&gt;"),
            '"' => out.extend_from_slice(b"&quot;"),
            '\n' => out.extend_from_slice(b"&#10;"),
            '\r' => out.extend_from_slice(b"&#13;"),
            '\t' => out.extend_from_slice(b"&#9;"),
            c if !c.is_ascii() => out.extend(format!("&#x{:X};", c as u32).into_bytes()),
            c => out.push(c as u8),
        }
    }
    out
}

/// WP_Export_Oxymel::cdata(): invalid UTF-8 goes through
/// mb_convert_encoding( $text, 'UTF-8' ).
fn cdata_text(value: &[u8]) -> Vec<u8> {
    if std::str::from_utf8(value).is_ok() {
        return value.to_vec();
    }
    let mut out = Vec::with_capacity(value.len());
    for chunk in value.utf8_chunks() {
        out.extend_from_slice(chunk.valid().as_bytes());
        if !chunk.invalid().is_empty() {
            out.push(b'?');
        }
    }
    out
}

/// `->tag( $name, $value )`.
fn tag(name: &'static str, value: &[u8]) -> Node {
    Node::Element {
        name,
        attributes: Vec::new(),
        text: element_text(value),
        children: Vec::new(),
    }
}

/// `->tag( $name )->contains->cdata( $value )->end`.
fn cdata_tag(name: &'static str, value: &[u8]) -> Node {
    parent(name, vec![Node::Cdata(cdata_text(value))])
}

fn parent(name: &'static str, children: Vec<Node>) -> Node {
    Node::Element {
        name,
        attributes: Vec::new(),
        text: Vec::new(),
        children,
    }
}

fn dump(node: &Node, level: usize, out: &mut Vec<u8>) {
    match node {
        Node::Cdata(text) => {
            out.extend_from_slice(b"<![CDATA[");
            out.extend(wprs_formatting::query_arg::replace_all(
                text,
                b"]]>",
                b"]]]]><![CDATA[>",
            ));
            out.extend_from_slice(b"]]>");
        }
        Node::Element {
            name,
            attributes,
            text,
            children,
        } => {
            out.push(b'<');
            out.extend_from_slice(name.as_bytes());
            for (attribute, value) in attributes {
                out.push(b' ');
                out.extend_from_slice(attribute.as_bytes());
                out.extend_from_slice(b"=\"");
                out.extend(attribute_text(value));
                out.push(b'"');
            }
            if !text.is_empty() {
                out.push(b'>');
                out.extend_from_slice(text);
            } else if children.is_empty() {
                out.extend_from_slice(b"/>");
                return;
            } else {
                out.push(b'>');
                let format = !children.iter().any(|c| matches!(c, Node::Cdata(_)));
                for child in children {
                    if format {
                        out.push(b'\n');
                        out.extend(std::iter::repeat_n(b' ', 2 * (level + 1)));
                    }
                    dump(child, level + 1, out);
                }
                if format {
                    out.push(b'\n');
                    out.extend(std::iter::repeat_n(b' ', 2 * level));
                }
            }
            out.extend_from_slice(b"</");
            out.extend_from_slice(name.as_bytes());
            out.push(b'>');
        }
    }
}

/// Oxymel::to_string() of top-level nodes.
fn nodes_string(nodes: &[Node]) -> Vec<u8> {
    let mut out = Vec::new();
    for node in nodes {
        dump(node, 0, &mut out);
        out.push(b'\n');
    }
    out
}

// ---------------------------------------------------------------------------
// Export_Command's arguments.

#[derive(Default)]
struct Filters {
    post_ids: Option<Vec<i64>>,
    post_type: Option<Vec<String>>,
    status: Option<String>,
    author: Option<i64>,
    start_date: Option<String>,
    end_date: Option<String>,
    start_id: i64,
    max_num_posts: i64,
    category: Option<String>,
    allow_orphan_terms: bool,
    with_attachments: bool,
    skip_comments: bool,
}

struct Writer {
    stdout: bool,
    path: String,
    /// Bytes per file; None for -1 (no split).
    max_file_size: Option<f64>,
    include_once: Vec<String>,
}

/// get_post_types(): every registered type, in registration order.
fn all_post_types() -> Vec<String> {
    wprs_model::registry::POST_TYPES
        .iter()
        .map(|t| t.name.to_string())
        .collect()
}

/// array_filter( array_unique( explode( ',', $value ) ) ).
fn type_list(value: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for part in value.split(',') {
        if !part.is_empty() && part != "0" && !list.iter().any(|p| p == part) {
            list.push(part.to_string());
        }
    }
    list
}

/// The separator Export_Command picks for an ID or section list.
fn split_list(value: &str) -> Vec<&str> {
    let separator = if value.contains(' ') { ' ' } else { ',' };
    value.split(separator).collect()
}

fn export(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    if !empty(assoc.get("stdout"))
        && (!empty(assoc.get("dir")) || !empty(assoc.get("filename_format")))
    {
        return Err(cli.error("--stdout and --dir cannot be used together."));
    }
    let with_attachments_default = empty(assoc.get("post__in"));
    for hook in UNHOOKED {
        if cli.ctx.hooks().has(hook, None, None).to_bool() {
            return Err(unsupported(format_args!(
                "wp export with '{hook}' callbacks"
            )));
        }
    }
    if wprs_model::registry::TAXONOMIES.iter().any(|t| {
        !matches!(
            t.name,
            "category"
                | "post_tag"
                | "nav_menu"
                | "link_category"
                | "post_format"
                | "wp_theme"
                | "wp_template_part_area"
                | "wp_pattern_category"
        )
    }) {
        return Err(unsupported("wp export with non-builtin taxonomies"));
    }

    let mut filters = Filters::default();
    let mut writer = Writer {
        stdout: false,
        path: String::new(),
        max_file_size: None,
        include_once: Vec::new(),
    };
    let mut has_errors = false;
    let value = |key: &str| assoc.get(key).filter(|v| **v != Arg::Bool(false));

    // check_dir.
    match assoc.get("dir") {
        Some(dir) if !empty(Some(dir)) => {
            let dir = arg_string(dir);
            let path = std::path::Path::new(&dir);
            if !path.is_dir() {
                return Err(cli.error(&format!("The directory '{dir}' does not exist.")));
            }
            if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
                return Err(cli.error(&format!("The directory '{dir}' is not writable.")));
            }
            writer.path = format!("{}/", dir.trim_end_matches(['/', '\\']));
        }
        _ => {
            let cwd = std::env::current_dir().map_err(db)?;
            writer.path = format!("{}/", cwd.display());
        }
    }
    // check_start_date and check_end_date.
    for (key, slot) in [("start_date", 0), ("end_date", 1)] {
        let Some(arg) = assoc.get(key) else { continue };
        let text = arg_string(arg);
        let time = strtotime(&text)?;
        if !text.is_empty() && text != "0" && time.is_none() {
            cli.warning(&format!("The {key} {text} is invalid."));
            has_errors = true;
            continue;
        }
        let day = date("%Y-%m-%d", time.unwrap_or(0));
        if slot == 0 {
            filters.start_date = Some(day);
        } else {
            filters.end_date = Some(day);
        }
    }
    // check_post_type.
    if let Some(arg) = value("post_type") {
        let text = arg_string(arg);
        if text != "any" {
            let types = all_post_types();
            let wanted = type_list(&text);
            match wanted.iter().find(|t| !types.contains(t)) {
                Some(bad) => {
                    cli.warning(&format!(
                        "The post type {bad} does not exist. Choose \"any\" or any of these existing post types instead: {}",
                        types.join(", ")
                    ));
                    has_errors = true;
                }
                None => filters.post_type = Some(wanted),
            }
        }
    }
    // check_post_type__not_in.
    if let Some(arg) = value("post_type__not_in") {
        let types = all_post_types();
        let unwanted = type_list(&arg_string(arg));
        match unwanted.iter().find(|t| !types.contains(t)) {
            Some(bad) => {
                cli.warning(&format!(
                    "The post type {bad} does not exist. Use any of these existing post types instead: {}",
                    types.join(", ")
                ));
                has_errors = true;
            }
            None => {
                filters.post_type = Some(
                    types
                        .into_iter()
                        .filter(|t| !unwanted.contains(t))
                        .collect(),
                );
            }
        }
    }
    // check_max_num_posts.
    match value("max_num_posts") {
        Some(arg) if arg_numeric(arg).is_none_or(|n| n <= 0.0) => {
            cli.warning("max_num_posts should be a positive integer.");
            has_errors = true;
        }
        Some(arg) => filters.max_num_posts = arg_int(arg),
        None => {}
    }
    // check_author.
    if let Some(arg) = value("author") {
        let author = arg_string(arg);
        let users = users(cli)?;
        if users.is_empty() {
            cli.warning("Could not find any authors in this blog.");
            has_errors = true;
        } else {
            let wanted = arg_int(arg);
            let hit = users.iter().find(|(id, login, _)| {
                *id == wanted || matches!(arg, Arg::Str(s) if s.as_bytes() == login.as_slice())
            });
            match hit {
                Some((id, _, _)) => filters.author = Some(*id),
                None => {
                    let nice: Vec<String> = users
                        .iter()
                        .map(|(_, login, name)| format!("{} ({})", lossy(login), lossy(name)))
                        .collect();
                    cli.warning(&format!(
                        "Could not find a matching author for {author}. The following authors exist: {}",
                        nice.join(", ")
                    ));
                    has_errors = true;
                }
            }
        }
    }
    // check_category.
    if let Some(arg) = value("category") {
        let category = match arg {
            Arg::Str(s) if is_numeric(s) => arg_int(arg).to_string(),
            other => arg_string(other),
        };
        if category_exists(cli, &category)?.is_none() {
            cli.warning(&format!("Could not find a category matching {category}."));
            has_errors = true;
        } else {
            filters.category = Some(category);
        }
    }
    // check_post_status.
    if let Some(arg) = value("post_status") {
        let status = arg_string(arg);
        const STATI: [&str; 4] = ["draft", "pending", "private", "publish"];
        if matches!(arg, Arg::Str(_)) && STATI.contains(&status.as_str()) {
            filters.status = Some(status);
        } else {
            cli.warning(&format!(
                "Could not find a post_status matching {status}. Here is a list of available stati: {}",
                STATI.join(", ")
            ));
            has_errors = true;
        }
    }
    // check_post__in.
    if let Some(arg) = value("post__in") {
        let text = arg_string(arg);
        let mut ids: Vec<i64> = Vec::new();
        for part in split_list(&text) {
            let id = int(part.as_bytes());
            if id != 0 && !ids.contains(&id) {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            cli.warning("post__in should be comma-separated or space-separated post IDs.");
            has_errors = true;
        } else {
            filters.post_ids = Some(ids);
        }
    }
    // check_start_id.
    if let Some(arg) = value("start_id") {
        let start = arg_int(arg);
        if start <= 0 {
            cli.warning(&format!("Invalid start ID: {start}"));
            has_errors = true;
        } else {
            filters.start_id = start;
        }
    }
    // check_skip_comments: isset() later, so any accepted value skips.
    if let Some(arg) = value("skip_comments") {
        if !matches!(arg_int(arg), 0 | 1) {
            cli.warning("skip_comments needs to be 0 (no) or 1 (yes).");
            has_errors = true;
        } else {
            filters.skip_comments = true;
        }
    }
    // check_max_file_size.
    if let Some(arg) = assoc.get("max_file_size") {
        match arg_numeric(arg) {
            None => {
                cli.warning("max_file_size should be numeric.");
                has_errors = true;
            }
            Some(_) if arg_string(arg) == "-1" => writer.max_file_size = None,
            Some(mb) => writer.max_file_size = Some(mb * 1_048_576.0),
        }
    }
    // check_include_once.
    if let Some(arg) = value("include_once") {
        let text = arg_string(arg).to_ascii_lowercase();
        let mut once: Vec<String> = Vec::new();
        for part in split_list(&text) {
            if matches!(
                part,
                "categories" | "tags" | "nav_menu_terms" | "custom_taxonomies_terms"
            ) && !once.iter().any(|o| o == part)
            {
                once.push(part.to_string());
            }
        }
        if once.is_empty() {
            cli.warning(
                "include_once should be comma-separated values for optional before_posts sections.",
            );
            has_errors = true;
        } else {
            writer.include_once = once;
        }
    }
    // check_allow_orphan_terms.
    if let Some(arg) = value("allow_orphan_terms") {
        if !matches!(arg_int(arg), 0 | 1) {
            cli.warning("allow_orphan_terms needs to be 0 (no) or 1 (yes).");
            has_errors = true;
        } else {
            filters.allow_orphan_terms = !empty(Some(arg));
        }
    }
    if !empty(assoc.get("stdout")) {
        writer.stdout = true;
    }
    if has_errors {
        return Err(Halt(1));
    }
    filters.with_attachments = match assoc.get("with_attachments") {
        Some(arg) => !empty(Some(arg)),
        None => with_attachments_default,
    };

    if !writer.stdout {
        cli.log(b"Starting export process...");
    }
    let mut export = Export {
        filters,
        terms: HashMap::new(),
        author: None,
        category: None,
        post_ids: Vec::new(),
    };
    let result = if writer.stdout {
        export.write_stdout(cli)
    } else {
        let name = cli_site_name(cli)?;
        let format = assoc
            .str("filename_format")
            .unwrap_or("{site}.wordpress.{date}.{n}.xml");
        let now = now(cli)?;
        let template = format
            .replace("{site}", &name)
            .replace("{date}", &date("%Y-%m-%d", now))
            .replace("{n}", "%03d");
        export.write_files(cli, &writer, &template)
    };
    match result {
        Ok(()) => {}
        Err(Failure::Halt(halt)) => return Err(halt),
        Err(Failure::Message(message)) => return Err(cli.error(&message)),
    }
    if !writer.stdout {
        cli.success("All done with export.");
    }
    Ok(())
}

fn now(cli: &mut Cli) -> Result<i64, Halt> {
    wprs_options::transients::TransientContext::unix_time(&cli.ctx).map_err(db)
}

/// sanitize_key( get_bloginfo( 'name' ) ), or 'site'.
fn cli_site_name(cli: &mut Cli) -> Result<String, Halt> {
    let name = wprs_options::get(&mut cli.ctx, "blogname", None).map_err(db)?;
    let name = match name {
        Value::String(s) => s,
        other => super::format::scalar_string(&other)?,
    };
    let key: String = name
        .iter()
        .map(u8::to_ascii_lowercase)
        .filter(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
        .map(char::from)
        .collect();
    let key = wprs_hooks::apply_filters(
        &mut cli.ctx,
        "sanitize_key",
        Value::String(key.clone().into_bytes()),
        &[Value::String(name)],
    );
    let key = lossy(&super::format::scalar_string(&key)?);
    Ok(if key.is_empty() { "site".into() } else { key })
}

/// get_users(): (ID, user_login, display_name), ordered by login.
/// (ID, user_login, display_name).
type User = (i64, Vec<u8>, Vec<u8>);

fn users(cli: &mut Cli) -> Result<Vec<User>, Halt> {
    let p = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT ID, user_login, display_name FROM {p}users ORDER BY user_login ASC"
        ))
        .map_err(db)?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                int(&field(r, "ID")),
                field(r, "user_login"),
                field(r, "display_name"),
            )
        })
        .collect())
}

/// term_exists( $category, 'category' ): the term ID.
fn category_exists(cli: &mut Cli, category: &str) -> Result<Option<i64>, Halt> {
    let p = cli.ctx.table_prefix();
    let join = format!(
        "SELECT tt.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy as tt ON tt.term_id = t.term_id WHERE tt.taxonomy = 'category' AND"
    );
    let found = |cli: &mut Cli, sql: String| -> Result<Option<i64>, Halt> {
        Ok(cli
            .ctx
            .query_column(&sql)
            .map_err(db)?
            .first()
            .map(|id| int(id)))
    };
    if is_numeric(category) {
        let id = int(category.as_bytes());
        if id == 0 {
            return Ok(None);
        }
        return found(cli, format!("{join} t.term_id = {id}"));
    }
    let category = category.trim();
    if category.is_empty() {
        return Ok(None);
    }
    let slug =
        wprs_formatting::slug::sanitize_title::<_, ()>(&mut cli.ctx, category.as_bytes(), b"")
            .map_err(|_| unsupported("sanitize_title here"))?;
    if let Some(id) = found(
        cli,
        format!(
            "{join} t.slug = {} ORDER BY t.term_id ASC LIMIT 1",
            quote(&slug)
        ),
    )? {
        return Ok(Some(id));
    }
    found(
        cli,
        format!(
            "{join} t.name = {} ORDER BY t.term_id ASC LIMIT 1",
            quote(category.as_bytes())
        ),
    )
}

// ---------------------------------------------------------------------------
// WP_Export_Query and WP_Export_WXR_Formatter.

enum Failure {
    Halt(Halt),
    /// An exception's message, printed by WP_CLI::error().
    Message(String),
}

impl From<Halt> for Failure {
    fn from(halt: Halt) -> Self {
        Self::Halt(halt)
    }
}

/// A WP_Term: the term and its term_taxonomy row.
#[derive(Clone)]
struct Term {
    term_id: i64,
    term_taxonomy_id: i64,
    taxonomy: Vec<u8>,
    slug: Vec<u8>,
    name: Vec<u8>,
    description: Vec<u8>,
    parent: i64,
}

struct Export {
    filters: Filters,
    /// The 'terms' object cache group.
    terms: HashMap<i64, Term>,
    author: Option<i64>,
    category: Option<Term>,
    post_ids: Vec<i64>,
}

impl Export {
    fn rows(cli: &mut Cli, sql: &str) -> Result<Vec<Row>, Halt> {
        cli.ctx.query_rows(sql).map_err(db)
    }

    fn column(cli: &mut Cli, sql: &str) -> Result<Vec<i64>, Halt> {
        Ok(cli
            .ctx
            .query_column(sql)
            .map_err(db)?
            .iter()
            .map(|v| int(v))
            .collect())
    }

    /// WP_Export_Query::__construct.
    fn query(&mut self, cli: &mut Cli) -> Result<(), Halt> {
        if let Some(author) = self.filters.author {
            let p = cli.ctx.table_prefix();
            self.author =
                Self::column(cli, &format!("SELECT ID FROM {p}users WHERE ID = {author}"))?
                    .first()
                    .copied();
        }
        self.post_ids = self.calculate_post_ids(cli)?;
        Ok(())
    }

    fn calculate_post_ids(&mut self, cli: &mut Cli) -> Result<Vec<i64>, Halt> {
        let p = cli.ctx.table_prefix();
        if let Some(ids) = self.filters.post_ids.clone() {
            let mut ids = ids;
            if self.filters.with_attachments {
                let attachments = self.include_attachment_ids(cli, &ids)?;
                ids.extend(attachments);
            }
            return Ok(ids);
        }
        let mut wheres: Vec<String> = Vec::new();
        let mut joins: Vec<String> = Vec::new();
        // post_type_where.
        let types: Vec<String> = match &self.filters.post_type {
            Some(types) if types.len() > 1 => types
                .iter()
                .filter(|t| wprs_model::registry::post_type(t.as_bytes()).is_some())
                .cloned()
                .collect(),
            Some(types) => EXPORT_TYPES
                .iter()
                .filter(|t| types.iter().any(|w| w == *t))
                .map(|t| t.to_string())
                .collect(),
            None => EXPORT_TYPES.iter().map(|t| t.to_string()).collect(),
        };
        if types.is_empty() {
            wheres.push("p.post_type IS NULL".into());
        } else {
            wheres.push(in_condition("p.post_type", &types));
        }
        // status_where.
        match &self.filters.status {
            None => wheres.push("p.post_status != 'auto-draft'".into()),
            Some(status) => wheres.push(format!("p.post_status = {}", quote(status.as_bytes()))),
        }
        // author_where.
        if let Some(author) = self.author {
            wheres.push(format!("p.post_author = {author}"));
        }
        // start_date_where.
        if let Some(start) = &self.filters.start_date
            && let Some(time) = strtotime(start)?.filter(|t| *t != 0)
        {
            wheres.push(format!(
                "p.post_date >= '{}'",
                date("%Y-%m-%d 00:00:00", time)
            ));
        }
        // end_date_where.
        if let Some(end) = &self.filters.end_date {
            let time = if end.len() == 7 && end.as_bytes()[4] == b'-' {
                // strtotime( "$yyyy_mm +1month -1day" ).
                strtotime(end)?.and_then(|t| {
                    let d = chrono::DateTime::from_timestamp(t, 0)?.date_naive();
                    let next = d.checked_add_months(chrono::Months::new(1))?;
                    Some(
                        (next - chrono::Duration::days(1))
                            .and_hms_opt(0, 0, 0)?
                            .and_utc()
                            .timestamp(),
                    )
                })
            } else {
                strtotime(end)?
            };
            if let Some(time) = time.filter(|t| *t != 0) {
                wheres.push(format!(
                    "p.post_date <= '{}'",
                    date("%Y-%m-%d 23:59:59", time)
                ));
            }
        }
        // start_id_where.
        if self.filters.start_id > 0 {
            wheres.push(format!("p.ID >= {}", self.filters.start_id));
        }
        // category_where.
        if self
            .filters
            .post_type
            .as_ref()
            .is_some_and(|t| t.iter().any(|t| t == "post"))
            && let Some(category) = self.filters.category.clone()
            && let Some(term) = self.find_category(cli, &category)?
        {
            joins.push(format!(
                "INNER JOIN {p}term_relationships AS tr ON (p.ID = tr.object_id)"
            ));
            wheres.push(format!("tr.term_taxonomy_id = {}", term.term_taxonomy_id));
            self.category = Some(term);
        }
        let where_ = wheres.join(" AND ");
        let limit = if self.filters.max_num_posts > 0 {
            format!("LIMIT {}", self.filters.max_num_posts)
        } else {
            String::new()
        };
        let mut ids = Self::column(
            cli,
            &format!(
                "SELECT ID FROM {p}posts AS p {} WHERE {where_} {limit}",
                joins.join(" ")
            ),
        )?;
        if self.filters.post_type.is_some() {
            let attachments = self.include_attachment_ids(cli, &ids)?;
            ids.extend(attachments);
        }
        Ok(ids)
    }

    fn include_attachment_ids(&self, cli: &mut Cli, ids: &[i64]) -> Result<Vec<i64>, Halt> {
        let p = cli.ctx.table_prefix();
        let mut out = Vec::new();
        for chunk in ids.chunks(QUERY_CHUNK) {
            let list: Vec<String> = chunk.iter().map(i64::to_string).collect();
            out.extend(Self::column(
                cli,
                &format!(
                    "SELECT ID FROM {p}posts WHERE post_type = 'attachment' AND {}",
                    in_condition("post_parent", &list)
                ),
            )?);
        }
        Ok(out)
    }

    /// find_category_from_any_object().
    fn find_category(&mut self, cli: &mut Cli, category: &str) -> Result<Option<Term>, Halt> {
        let Some(id) = category_exists(cli, category)? else {
            return Ok(None);
        };
        self.get_term(cli, id, Some(b"category"))
    }

    // -- terms ------------------------------------------------------------

    fn term_from(row: &Row) -> Term {
        let taxonomy = field(row, "taxonomy");
        let slug = field(row, "slug");
        let mut name = field(row, "name");
        // get_term()'s `get_post_format` filter: _post_format_get_term.
        if taxonomy == b"post_format"
            && let Some(format) = post_format_name(&slug)
        {
            name = format.as_bytes().to_vec();
        }
        Term {
            term_id: int(&field(row, "term_id")),
            term_taxonomy_id: int(&field(row, "term_taxonomy_id")),
            taxonomy,
            slug,
            name,
            description: field(row, "description"),
            parent: int(&field(row, "parent")),
        }
    }

    /// _prime_term_caches(): the last row of each term wins.
    fn prime(&mut self, cli: &mut Cli, ids: &[i64]) -> Result<(), Halt> {
        let missing: Vec<String> = ids
            .iter()
            .filter(|id| !self.terms.contains_key(id))
            .map(i64::to_string)
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let p = cli.ctx.table_prefix();
        let rows = Self::rows(
            cli,
            &format!(
                "SELECT t.*, tt.* FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id IN ({})",
                missing.join(",")
            ),
        )?;
        let mut fresh: HashMap<i64, Term> = HashMap::new();
        for row in &rows {
            let term = Self::term_from(row);
            fresh.insert(term.term_id, term);
        }
        for (id, term) in fresh {
            self.terms.entry(id).or_insert(term);
        }
        Ok(())
    }

    /// get_term( $id, $taxonomy ): cached terms first (WP_Term::get_instance).
    fn get_term(
        &mut self,
        cli: &mut Cli,
        id: i64,
        taxonomy: Option<&[u8]>,
    ) -> Result<Option<Term>, Halt> {
        if let Some(term) = self.terms.get(&id)
            && taxonomy.is_none_or(|t| t == term.taxonomy)
        {
            return Ok(Some(term.clone()));
        }
        let p = cli.ctx.table_prefix();
        let rows = Self::rows(
            cli,
            &format!(
                "SELECT t.*, tt.* FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id WHERE t.term_id = {id}"
            ),
        )?;
        let terms: Vec<Term> = rows.iter().map(Self::term_from).collect();
        let found = match taxonomy {
            Some(taxonomy) => terms.iter().find(|t| t.taxonomy == taxonomy).cloned(),
            None if terms.len() == 1 => terms.first().cloned(),
            None => return Err(unsupported("wp export over shared terms")),
        };
        if let Some(term) = &found
            && terms.len() == 1
        {
            self.terms.entry(id).or_insert_with(|| term.clone());
        }
        Ok(found)
    }

    /// get_terms( array( 'taxonomy' => $taxonomies, 'get' => 'all' ) ).
    fn get_terms(&mut self, cli: &mut Cli, taxonomies: &[&str]) -> Result<Vec<Term>, Halt> {
        let p = cli.ctx.table_prefix();
        let where_ = if taxonomies.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", in_condition("tt.taxonomy", taxonomies))
        };
        let ids = Self::column(
            cli,
            &format!(
                "SELECT t.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id{where_} ORDER BY t.name ASC"
            ),
        )?;
        self.populate(cli, &ids)
    }

    /// WP_Term_Query::populate_terms().
    fn populate(&mut self, cli: &mut Cli, ids: &[i64]) -> Result<Vec<Term>, Halt> {
        self.prime(cli, ids)?;
        let mut terms = Vec::new();
        for id in ids {
            if let Some(term) = self.get_term(cli, *id, None)? {
                terms.push(term);
            }
        }
        Ok(terms)
    }

    /// process_orphaned_terms().
    fn orphans(&self, mut terms: Vec<Term>) -> Result<Vec<Term>, Failure> {
        let ids: Vec<i64> = terms.iter().map(|t| t.term_id).collect();
        let mut orphans: Vec<i64> = Vec::new();
        for term in terms.iter().filter(|t| t.parent != 0) {
            if !ids.contains(&term.parent) {
                if self.filters.allow_orphan_terms {
                    orphans.push(term.term_id);
                } else {
                    return Err(Failure::Message(format!(
                        "Term is missing a parent: {} ({})",
                        lossy(&term.slug),
                        term.term_taxonomy_id
                    )));
                }
            }
        }
        for term in &mut terms {
            if orphans.contains(&term.term_id) {
                term.parent = 0;
            }
        }
        Ok(terms)
    }

    /// topologically_sort_terms(): keyed by term ID, parents first.
    fn sort(terms: Vec<Term>) -> Vec<Term> {
        let mut queue: std::collections::VecDeque<Term> = terms.into();
        let mut sorted: Vec<Term> = Vec::new();
        while let Some(term) = queue.pop_front() {
            if term.parent == 0 || sorted.iter().any(|t| t.term_id == term.parent) {
                match sorted.iter_mut().find(|t| t.term_id == term.term_id) {
                    Some(slot) => *slot = term,
                    None => sorted.push(term),
                }
            } else {
                queue.push_back(term);
            }
        }
        sorted
    }

    fn parent_slug(terms: &[Term], parent: i64) -> Vec<u8> {
        if parent == 0 {
            return Vec::new();
        }
        terms
            .iter()
            .find(|t| t.term_id == parent)
            .map(|t| t.slug.clone())
            .unwrap_or_default()
    }

    // -- sections ---------------------------------------------------------

    fn before_posts(&mut self, cli: &mut Cli, sections: &[&str]) -> Result<Vec<u8>, Failure> {
        let mut out = Vec::new();
        for section in SECTIONS {
            if !sections.is_empty() && !sections.contains(&section) {
                continue;
            }
            let xml = match section {
                "header" => self.header(cli)?,
                "site_metadata" => self.site_metadata(cli)?,
                "authors" => self.authors(cli)?,
                "categories" => self.categories(cli)?,
                "tags" => self.tags(cli)?,
                "nav_menu_terms" => {
                    let mut menus = self.get_terms(cli, &["nav_menu"])?;
                    for menu in &mut menus {
                        menu.description = Vec::new();
                    }
                    Self::terms_xml(&menus, &menus)
                }
                "custom_taxonomies_terms" => {
                    if self.filters.post_type.is_some() {
                        Vec::new()
                    } else {
                        // get_taxonomies( array( '_builtin' => false ) ) is
                        // empty, so get_terms() gets every taxonomy.
                        let terms = self.get_terms(cli, &[])?;
                        let terms = Self::sort(self.orphans(terms)?);
                        Self::terms_xml(&terms, &terms)
                    }
                }
                _ => {
                    // do_action( 'rss2_head' ): the_generator( 'rss2' ), then
                    // rss2_site_icon().
                    let xml = wprs_feeds::rss2::the_generator(&mut cli.ctx).map_err(feed)?;
                    if wprs_options::get(&mut cli.ctx, "site_icon", None)
                        .map_err(db)?
                        .to_int()
                        != 0
                    {
                        return Err(unsupported("wp export with an RSS2 site icon").into());
                    }
                    xml
                }
            };
            out.extend(xml);
        }
        Ok(out)
    }

    fn header(&mut self, cli: &mut Cli) -> Result<Vec<u8>, Halt> {
        let version = wprs_feeds::rss2::get_bloginfo_rss(&mut cli.ctx, "version").map_err(feed)?;
        let version = wprs_feeds::content::esc_attr(&mut cli.ctx, &version).map_err(feed)?;
        let now = now(cli)?;
        let mut out = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!--\n This is a WordPress eXtended RSS file generated by WordPress as an export of your site.\n It contains information about your site's posts, pages, comments, categories, and other content.\n You may use this file to transfer that content from one site to another.\n This file is not intended to serve as a complete backup of your site.\n\n To import this information into a WordPress site follow these steps:\n 1. Log in to that site as an administrator.\n 2. Go to Tools: Import in the WordPress admin panel.\n 3. Install the \"WordPress\" importer from the list.\n 4. Activate & Run Importer.\n 5. Upload this file using the form provided on that page.\n 6. You will first be asked to map the authors in this export file to users\n    on the site. For each author, you may choose to map to an\n    existing user on the site or to create a new user.\n 7. WordPress will then import each of the posts, pages, comments, categories, etc.\n    contained in this file into your site.\n-->\n".to_vec();
        out.extend_from_slice(b"<!-- generator=\"WordPress/");
        out.extend(version);
        out.extend(format!("\" created=\"{}\" -->\n", date("%Y-%m-%d %H:%M", now)).into_bytes());
        out.extend_from_slice(b"<rss version=\"2.0\" xmlns:excerpt=\"http://wordpress.org/export/1.2/excerpt/\" xmlns:content=\"http://purl.org/rss/1.0/modules/content/\" xmlns:wfw=\"http://wellformedweb.org/CommentAPI/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:wp=\"http://wordpress.org/export/1.2/\">\n  <channel>\n");
        Ok(out)
    }

    fn site_metadata(&mut self, cli: &mut Cli) -> Result<Vec<u8>, Halt> {
        let mut info =
            |show: &str| wprs_feeds::rss2::bloginfo_rss(&mut cli.ctx, show).map_err(feed);
        let name = info("name")?;
        let url = info("url")?;
        let language = info("language")?;
        let description = info("description")?;
        let pub_date = date("%a, %d %b %Y %H:%M:%S +0000", now(cli)?);
        Ok(nodes_string(&[
            tag("title", &name),
            tag("link", &url),
            tag("description", &description),
            tag("pubDate", pub_date.as_bytes()),
            tag("language", &language),
            tag("wp:wxr_version", b"1.2"),
            tag("wp:base_site_url", &url),
            tag("wp:base_blog_url", &url),
        ]))
    }

    fn authors(&mut self, cli: &mut Cli) -> Result<Vec<u8>, Halt> {
        let p = cli.ctx.table_prefix();
        let ids = match self.author {
            Some(author) => vec![author],
            None => Self::column(
                cli,
                &format!(
                    "SELECT DISTINCT post_author FROM {p}posts WHERE post_status != 'auto-draft' AND post_type != 'oembed_cache'"
                ),
            )?,
        };
        let mut nodes = Vec::new();
        for id in ids {
            let Some(user) = Self::rows(cli, &format!("SELECT * FROM {p}users WHERE ID = {id}"))?
                .into_iter()
                .next()
            else {
                continue;
            };
            let first = self.user_meta(cli, id, "first_name")?;
            let last = self.user_meta(cli, id, "last_name")?;
            nodes.push(parent(
                "wp:author",
                vec![
                    tag("wp:author_id", id.to_string().as_bytes()),
                    tag("wp:author_login", &field(&user, "user_login")),
                    tag("wp:author_email", &field(&user, "user_email")),
                    cdata_tag("wp:author_display_name", &field(&user, "display_name")),
                    cdata_tag("wp:author_first_name", &first),
                    cdata_tag("wp:author_last_name", &last),
                ],
            ));
        }
        Ok(nodes_string(&nodes))
    }

    fn user_meta(&self, cli: &mut Cli, id: i64, key: &str) -> Result<Vec<u8>, Halt> {
        let p = cli.ctx.table_prefix();
        let rows = Self::rows(
            cli,
            &format!(
                "SELECT meta_value FROM {p}usermeta WHERE user_id = {id} AND meta_key = '{key}' ORDER BY umeta_id ASC LIMIT 1"
            ),
        )?;
        let raw = rows
            .first()
            .and_then(|r| r.iter().find(|(c, _)| c == "meta_value"))
            .and_then(|(_, v)| v.clone());
        php_meta_text(raw.as_ref())
    }

    fn categories(&mut self, cli: &mut Cli) -> Result<Vec<u8>, Failure> {
        let categories = if let Some(category) = self.category.clone() {
            vec![category]
        } else if self.filters.post_type.is_some() {
            Vec::new()
        } else {
            let terms = self.get_terms(cli, &["category"])?;
            Self::sort(self.orphans(terms)?)
        };
        let nodes: Vec<Node> = categories
            .iter()
            .map(|c| {
                let mut children = vec![
                    tag("wp:term_id", c.term_id.to_string().as_bytes()),
                    tag("wp:category_nicename", &c.slug),
                    tag(
                        "wp:category_parent",
                        &Self::parent_slug(&categories, c.parent),
                    ),
                ];
                optional_cdata(&mut children, "wp:cat_name", &c.name);
                optional_cdata(&mut children, "wp:category_description", &c.description);
                parent("wp:category", children)
            })
            .collect();
        Ok(nodes_string(&nodes))
    }

    fn tags(&mut self, cli: &mut Cli) -> Result<Vec<u8>, Failure> {
        if self.filters.post_type.is_some() {
            return Ok(Vec::new());
        }
        let tags = self.get_terms(cli, &["post_tag"])?;
        let tags = self.orphans(tags)?;
        let nodes: Vec<Node> = tags
            .iter()
            .map(|t| {
                let mut children = vec![
                    tag("wp:term_id", t.term_id.to_string().as_bytes()),
                    tag("wp:tag_slug", &t.slug),
                ];
                optional_cdata(&mut children, "wp:tag_name", &t.name);
                optional_cdata(&mut children, "wp:tag_description", &t.description);
                parent("wp:tag", children)
            })
            .collect();
        Ok(nodes_string(&nodes))
    }

    /// WP_Export_WXR_Formatter::terms().
    fn terms_xml(terms: &[Term], keyed: &[Term]) -> Vec<u8> {
        let nodes: Vec<Node> = terms
            .iter()
            .map(|t| {
                let mut children = vec![
                    tag("wp:term_id", t.term_id.to_string().as_bytes()),
                    tag("wp:term_taxonomy", &t.taxonomy),
                    tag("wp:term_slug", &t.slug),
                ];
                if t.taxonomy != b"nav_menu" {
                    children.push(tag("wp:term_parent", &Self::parent_slug(keyed, t.parent)));
                }
                optional_cdata(&mut children, "wp:term_name", &t.name);
                optional_cdata(&mut children, "wp:term_description", &t.description);
                parent("wp:term", children)
            })
            .collect();
        nodes_string(&nodes)
    }

    fn footer() -> Vec<u8> {
        b"  </channel>\n</rss>\n".to_vec()
    }

    // -- posts ------------------------------------------------------------

    /// WP_Post_IDs_Iterator: posts in chunks of 100, in MySQL's order; an
    /// empty chunk ends the iteration.
    fn post_chunks(&self) -> Vec<Vec<i64>> {
        self.post_ids
            .chunks(QUERY_CHUNK)
            .map(<[i64]>::to_vec)
            .collect()
    }

    fn load_posts(cli: &mut Cli, ids: &[i64]) -> Result<Vec<Row>, Halt> {
        let p = cli.ctx.table_prefix();
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        Self::rows(
            cli,
            &format!("SELECT * FROM {p}posts WHERE {}", in_condition("ID", &list)),
        )
    }

    /// exportify_post() and WP_Export_WXR_Formatter::post().
    fn post(&mut self, cli: &mut Cli, post: &Row, stickies: &[i64]) -> Result<Vec<u8>, Halt> {
        let p = cli.ctx.table_prefix();
        let id = int(&field(post, "ID"));
        let post_type = field(post, "post_type");

        // Terms: wp_get_object_terms( $id, get_object_taxonomies( $type ) ).
        let taxonomies: Vec<&str> = wprs_model::registry::TAXONOMIES
            .iter()
            .filter(|t| t.object_type.iter().any(|o| o.as_bytes() == post_type))
            .map(|t| t.name)
            .collect();
        let terms = if taxonomies.is_empty() {
            Vec::new()
        } else {
            let ids = Self::column(
                cli,
                &format!(
                    "SELECT DISTINCT t.term_id FROM {p}terms AS t INNER JOIN {p}term_taxonomy AS tt ON t.term_id = tt.term_id INNER JOIN {p}term_relationships AS tr ON tr.term_taxonomy_id = tt.term_taxonomy_id WHERE {} AND tr.object_id IN ({id}) ORDER BY t.name ASC",
                    in_condition("tt.taxonomy", &taxonomies)
                ),
            )?;
            self.populate(cli, &ids)?
        };

        let link = wprs_feeds::rss2::the_permalink_rss(&mut cli.ctx, post).map_err(feed)?;
        let gmt = field(post, "post_date_gmt");
        let pub_date = if gmt.is_empty() || gmt == b"0000-00-00 00:00:00" {
            String::new()
        } else {
            chrono::NaiveDateTime::parse_from_str(&lossy(&gmt), "%Y-%m-%d %H:%M:%S")
                .map_err(|_| unsupported("wp export of unparseable post dates"))?
                .format("%a, %d %b %Y %H:%M:%S +0000")
                .to_string()
        };
        let author = int(&field(post, "post_author"));
        let login = Self::rows(
            cli,
            &format!("SELECT user_login FROM {p}users WHERE ID = {author}"),
        )?
        .first()
        .map(|r| field(r, "user_login"))
        .unwrap_or_default();
        let guid =
            wprs_feeds::content::esc_url(&mut cli.ctx, &field(post, "guid")).map_err(feed)?;

        let mut children = vec![
            cdata_tag("title", &field(post, "post_title")),
            tag("link", &link),
            tag("pubDate", pub_date.as_bytes()),
            tag("dc:creator", &login),
            Node::Element {
                name: "guid",
                attributes: vec![("isPermaLink", b"false".to_vec())],
                text: element_text(&guid),
                children: Vec::new(),
            },
            tag("description", b""),
            cdata_tag("content:encoded", &field(post, "post_content")),
            cdata_tag("excerpt:encoded", &field(post, "post_excerpt")),
            tag("wp:post_id", &field(post, "ID")),
            tag("wp:post_date", &field(post, "post_date")),
            tag("wp:post_date_gmt", &gmt),
            tag("wp:post_modified", &field(post, "post_modified")),
            tag("wp:post_modified_gmt", &field(post, "post_modified_gmt")),
            tag("wp:comment_status", &field(post, "comment_status")),
            tag("wp:ping_status", &field(post, "ping_status")),
            tag("wp:post_name", &field(post, "post_name")),
            tag("wp:status", &field(post, "post_status")),
            tag("wp:post_parent", &field(post, "post_parent")),
            tag("wp:menu_order", &field(post, "menu_order")),
            tag("wp:post_type", &post_type),
            tag("wp:post_password", &field(post, "post_password")),
            tag(
                "wp:is_sticky",
                if stickies.contains(&id) { b"1" } else { b"0" },
            ),
        ];
        if post_type == b"attachment" {
            let url = wprs_theme::attachment::wp_get_attachment_url(&mut cli.ctx, id)
                .map_err(|e| unsupported(format_args!("wp_get_attachment_url here ({e})")))?
                .unwrap_or_default();
            if !url.is_empty() && url != b"0" {
                children.push(tag("wp:attachment_url", &url));
            }
        }
        for term in &terms {
            children.push(Node::Element {
                name: "category",
                attributes: vec![
                    ("domain", term.taxonomy.clone()),
                    ("nicename", term.slug.clone()),
                ],
                text: Vec::new(),
                children: vec![Node::Cdata(cdata_text(&term.name))],
            });
        }
        for meta in Self::rows(
            cli,
            &format!("SELECT * FROM {p}postmeta WHERE post_id = {id}"),
        )? {
            let key = field(&meta, "meta_key");
            if key == b"_edit_lock" {
                continue;
            }
            let value = php_meta_text(raw(&meta, "meta_value").as_ref())?;
            children.push(parent(
                "wp:postmeta",
                vec![tag("wp:meta_key", &key), cdata_tag("wp:meta_value", &value)],
            ));
        }
        if !self.filters.skip_comments {
            let comments = Self::rows(
                cli,
                &format!(
                    "SELECT * FROM {p}comments WHERE comment_post_ID = {id} AND comment_approved <> 'spam'"
                ),
            )?;
            for comment in comments {
                let comment_id = field(&comment, "comment_ID");
                let url = wprs_feeds::content::esc_url(
                    &mut cli.ctx,
                    &field(&comment, "comment_author_url"),
                )
                .map_err(feed)?;
                let mut fields = vec![
                    tag("wp:comment_id", &comment_id),
                    cdata_tag("wp:comment_author", &field(&comment, "comment_author")),
                    tag(
                        "wp:comment_author_email",
                        &field(&comment, "comment_author_email"),
                    ),
                    tag("wp:comment_author_url", &url),
                    tag(
                        "wp:comment_author_IP",
                        &field(&comment, "comment_author_IP"),
                    ),
                    tag("wp:comment_date", &field(&comment, "comment_date")),
                    tag("wp:comment_date_gmt", &field(&comment, "comment_date_gmt")),
                    cdata_tag("wp:comment_content", &field(&comment, "comment_content")),
                    tag("wp:comment_approved", &field(&comment, "comment_approved")),
                    tag("wp:comment_type", &field(&comment, "comment_type")),
                    tag("wp:comment_parent", &field(&comment, "comment_parent")),
                    tag("wp:comment_user_id", &field(&comment, "user_id")),
                ];
                for meta in Self::rows(
                    cli,
                    &format!(
                        "SELECT * FROM {p}commentmeta WHERE comment_id = {}",
                        int(&comment_id)
                    ),
                )? {
                    let value = php_meta_text(raw(&meta, "meta_value").as_ref())?;
                    fields.push(parent(
                        "wp:commentmeta",
                        vec![
                            tag("wp:meta_key", &field(&meta, "meta_key")),
                            cdata_tag("wp:meta_value", &value),
                        ],
                    ));
                }
                children.push(parent("wp:comment", fields));
            }
        }
        Ok(nodes_string(&[parent("item", children)]))
    }

    fn stickies(cli: &mut Cli) -> Result<Vec<i64>, Halt> {
        let sticky = wprs_options::get(&mut cli.ctx, "sticky_posts", None).map_err(db)?;
        Ok(match sticky {
            Value::Array(list) => list.iter().map(|(_, v)| v.to_int()).collect(),
            _ => Vec::new(),
        })
    }

    /// Every post's XML, in the iterator's order.
    fn for_each_post(
        &mut self,
        cli: &mut Cli,
        mut each: impl FnMut(&mut Self, &mut Cli, Vec<u8>) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let stickies = Self::stickies(cli)?;
        for chunk in self.post_chunks() {
            let posts = Self::load_posts(cli, &chunk)?;
            if posts.is_empty() {
                break;
            }
            for post in posts {
                let xml = self.post(cli, &post, &stickies)?;
                each(self, cli, xml)?;
            }
        }
        Ok(())
    }

    /// wp_export() with WP_Export_File_Writer( 'php://output' ).
    fn write_stdout(&mut self, cli: &mut Cli) -> Result<(), Failure> {
        self.query(cli)?;
        let mut out = self.before_posts(cli, &[])?;
        self.for_each_post(cli, |_, _, xml| {
            out.extend(xml);
            Ok(())
        })?;
        out.extend(Self::footer());
        let mut stdout = std::io::stdout().lock();
        let _ = stdout.write_all(&out);
        let _ = stdout.flush();
        Ok(())
    }

    /// wp_export() with WP_Export_Split_Files_Writer.
    fn write_files(
        &mut self,
        cli: &mut Cli,
        writer: &Writer,
        template: &str,
    ) -> Result<(), Failure> {
        self.query(cli)?;
        let mut before = self.before_posts(cli, &[])?;
        let after = Self::footer();
        let subsequent: Vec<&str> = if writer.include_once.is_empty() {
            Vec::new()
        } else {
            SECTIONS
                .iter()
                .copied()
                .filter(|s| !writer.include_once.iter().any(|o| o == s))
                .collect()
        };
        let mut files = Files {
            directory: writer.path.trim_end_matches(['/', '\\']).to_string(),
            template: template.to_string(),
            next: 0,
            file: None,
            size: 0,
            failed: false,
        };
        // export(): start_new_file(), then each post, then close.
        files.start(cli, self, &mut before, &after, &subsequent)?;
        let max = writer.max_file_size;
        let mut before_for_posts = before;
        self.for_each_post(cli, |export, cli, xml| {
            if files.failed {
                return Ok(());
            }
            if let Some(max) = max
                && (files.size + xml.len()) as f64 > max
            {
                files.start(cli, export, &mut before_for_posts, &after, &subsequent)?;
                if files.failed {
                    return Ok(());
                }
            }
            files.write(&xml);
            Ok(())
        })?;
        files.close(&after);
        Ok(())
    }
}

struct Files {
    directory: String,
    template: String,
    next: usize,
    file: Option<std::fs::File>,
    size: usize,
    /// A WP_Export_Exception stopped the export (wp_export() returns it as
    /// a WP_Error that Export_Command ignores).
    failed: bool,
}

impl Files {
    fn write(&mut self, xml: &[u8]) {
        if let Some(file) = &mut self.file {
            if file.write_all(xml).is_err() {
                self.failed = true;
            }
            self.size += xml.len();
        }
    }

    fn close(&mut self, after: &[u8]) {
        if self.file.is_some() && !self.failed {
            self.write(after);
        }
        self.file = None;
    }

    fn start(
        &mut self,
        cli: &mut Cli,
        export: &mut Export,
        before: &mut Vec<u8>,
        after: &[u8],
        subsequent: &[&str],
    ) -> Result<(), Failure> {
        self.close(after);
        let name = php_sprintf_n(&self.template, self.next);
        self.next += 1;
        let path = format!("{}/{name}", self.directory);
        match std::fs::File::create(&path) {
            Ok(file) => self.file = Some(file),
            Err(_) => {
                self.failed = true;
                return Ok(());
            }
        }
        // The wp_export_new_file action: the log line and
        // wp_clear_object_cache().
        cli.log(format!("Writing to file {path}").as_bytes());
        export.terms.clear();
        self.size = 0;
        self.write(before);
        if self.next == 1 && !subsequent.is_empty() {
            *before = export.before_posts(cli, subsequent)?;
        }
        Ok(())
    }
}

/// sprintf( $template, $n ) for the template's `%03d` (and `%%`).
fn php_sprintf_n(template: &str, n: usize) -> String {
    let mut out = String::new();
    let mut used = false;
    let mut rest = template;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(after) = tail.strip_prefix("%%") {
            out.push('%');
            rest = after;
        } else if let Some(after) = tail.strip_prefix("%03d") {
            if used {
                out.push_str("%03d");
            } else {
                out.push_str(&format!("{n:03}"));
                used = true;
            }
            rest = after;
        } else {
            out.push('%');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

fn optional_cdata(children: &mut Vec<Node>, name: &'static str, value: &[u8]) {
    if !value.is_empty() && value != b"0" {
        children.push(cdata_tag(name, value));
    }
}

fn raw(row: &Row, name: &str) -> Option<Vec<u8>> {
    row.iter()
        .find(|(column, _)| column == name)
        .and_then(|(_, value)| value.clone())
}

/// The database text of a meta value as PHP stores it: structured values
/// (JSON here) PHP-serialized, JSON-quoted strings as the original string,
/// SQL NULL as ''.
fn php_meta_text(raw: Option<&Vec<u8>>) -> Result<Vec<u8>, Halt> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    match wprs_php::decode_stored(raw) {
        Value::String(s) => Ok(s),
        value @ (Value::Array(_) | Value::Object { .. }) => wprs_php::php_serialize(&value)
            .map_err(|e| unsupported(format_args!("serializing a meta value ({e})"))),
        _ => Ok(raw.clone()),
    }
}

/// get_post_format_strings().
fn post_format_name(slug: &[u8]) -> Option<&'static str> {
    Some(match slug.strip_prefix(b"post-format-")? {
        b"aside" => "Aside",
        b"chat" => "Chat",
        b"gallery" => "Gallery",
        b"link" => "Link",
        b"image" => "Image",
        b"quote" => "Quote",
        b"status" => "Status",
        b"video" => "Video",
        b"audio" => "Audio",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_text_matches_create_element() {
        assert_eq!(element_text("ñ x".as_bytes()), "ñ x".as_bytes());
        assert_eq!(element_text(b"a & b"), b"");
        assert_eq!(element_text(b"a &amp; b"), b"a &amp; b");
        assert_eq!(element_text(b"a &nbsp; b"), b"a &nbsp; b");
        assert_eq!(element_text(b"a &#241; &#x41; b"), "a ñ A b".as_bytes());
        assert_eq!(element_text(b"a\rb"), b"a&#13;b");
        assert_eq!(element_text(b"q\"'<>"), b"q\"'&lt;&gt;");
        assert_eq!(element_text(b"x &#0; y"), b"x  y");
        assert_eq!(element_text(b"1 < 2 &lt; 3"), b"1 &lt; 2 &lt; 3");
    }

    #[test]
    fn attributes_and_cdata() {
        assert_eq!(
            attribute_text("ñ\"&<>\n\t'".as_bytes()),
            b"&#xF1;&quot;&amp;&lt;&gt;&#10;&#9;'"
        );
        let mut out = Vec::new();
        dump(&cdata_tag("c", "x]]>yñ".as_bytes()), 0, &mut out);
        assert_eq!(out, "<c><![CDATA[x]]]]><![CDATA[>yñ]]></c>".as_bytes());
        let mut out = Vec::new();
        dump(
            &parent("c", vec![tag("k", b"1"), cdata_tag("v", b"z")]),
            0,
            &mut out,
        );
        assert_eq!(out, b"<c>\n  <k>1</k>\n  <v><![CDATA[z]]></v>\n</c>");
    }

    #[test]
    fn filename_template() {
        assert_eq!(
            php_sprintf_n("site.wordpress.2026-01-01.%03d.xml", 3),
            "site.wordpress.2026-01-01.003.xml"
        );
    }
}
