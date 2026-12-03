//! `wp help` (`Help_Command`) and `wp cli cmd-dump` (`CLI_Command::cmd_dump`,
//! WP-CLI 2.11.0).
//!
//! Both run `@when before_wp_load` from the pinned WP-CLI 2.11.0 command tree
//! embedded in `cmd_dump.json.gz`.

use super::cli_catalog::CATALOG;
use super::{Assoc, Cli, Command, Globals, Halt, error, suggestion};
use serde_json::Value as Json;
use std::io::Write;
use std::sync::OnceLock;
use wprs_http_client::simplepie::gzdecode::Gzdecode;

static CMD_DUMP_GZ: &[u8] = include_bytes!("cmd_dump.json.gz");

pub(super) static COMMANDS: &[Command] = &[Command {
    path: "help",
    alias: None,
    synopsis: "[<command>...]",
    params: &[],
    run: Some(unreachable_after_load),
}];

fn unreachable_after_load(_: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    unreachable!("wp help runs before_wp_load")
}

/// Raw JSON bytes of WP-CLI 2.11.0's `wp cli cmd-dump`.
pub(super) fn cmd_dump_json() -> &'static [u8] {
    static CACHE: OnceLock<Vec<u8>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut dec = Gzdecode::new(CMD_DUMP_GZ);
        let _ = dec.parse();
        dec.data.unwrap_or_default()
    })
}

fn cmd_dump_tree() -> &'static Json {
    static TREE: OnceLock<Json> = OnceLock::new();
    TREE.get_or_init(|| serde_json::from_slice(cmd_dump_json()).unwrap_or(Json::Null))
}

/// `CLI_Command::cmd_dump`.
pub(super) fn cmd_dump() -> Result<(), Halt> {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(cmd_dump_json());
    Ok(())
}

/// Dispatch `@when before_wp_load` for `wp help` (and bare `wp`).
pub(super) fn try_run_before_wp_load(
    path: &str,
    _globals: &Globals,
    args: &[String],
    _assoc: &Assoc,
) -> Option<Result<(), Halt>> {
    if path == "help" {
        Some(run_help(args))
    } else {
        None
    }
}

/// Resolve alias of a child command using `CATALOG`.
fn alias_of(parent_path: &str, child_name: &str) -> Option<&'static str> {
    let full = if parent_path.is_empty() {
        child_name.to_string()
    } else {
        format!("{parent_path} {child_name}")
    };
    CATALOG
        .iter()
        .find(|e| e.path == full)
        .and_then(|e| e.alias)
}

/// `Help_Command::__invoke`.
pub(super) fn run_help(args: &[String]) -> Result<(), Halt> {
    let root = cmd_dump_tree();
    let mut current = root;
    let mut path_parts: Vec<String> = vec!["wp".to_string()];
    let mut catalog_prefix = String::new();

    for arg in args {
        let subs = current
            .get("subcommands")
            .and_then(Json::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if subs.is_empty() {
            break;
        }
        let found = subs.iter().find(|sub| {
            let name = sub.get("name").and_then(Json::as_str).unwrap_or("");
            name == arg || alias_of(&catalog_prefix, name) == Some(arg.as_str())
        });
        let Some(next) = found else {
            let names: Vec<&str> = subs
                .iter()
                .filter_map(|s| s.get("name").and_then(Json::as_str))
                .collect();
            let sug = suggestion(arg, &names);
            let sug_line = if sug.is_empty() {
                String::new()
            } else {
                format!("\nDid you mean '{sug}'?")
            };
            if catalog_prefix.is_empty() {
                return Err(error(&format!(
                    "'{arg}' is not a registered wp command. See 'wp help' for available commands.{sug_line}"
                )));
            }
            return Err(error(&format!(
                "'{arg}' is not a registered subcommand of '{catalog_prefix}'. See 'wp help {catalog_prefix}' for available subcommands.{sug_line}"
            )));
        };
        let canonical = next.get("name").and_then(Json::as_str).unwrap_or(arg);
        path_parts.push(canonical.to_string());
        if catalog_prefix.is_empty() {
            catalog_prefix = canonical.to_string();
        } else {
            catalog_prefix.push(' ');
            catalog_prefix.push_str(canonical);
        }
        current = next;
    }

    let rendered = render_help(current, &path_parts, &catalog_prefix);
    pass_through_pager(&rendered)
}

fn hook_description(hook: &str) -> Option<&'static str> {
    match hook {
        "find_command_to_run_pre" => Some("just before WP-CLI finds the command to run."),
        "before_registering_contexts" => Some("before the contexts are registered."),
        "before_wp_load" => Some("just before the WP load process begins."),
        "before_wp_config_load" => Some("after wp-config.php has been located."),
        "after_wp_config_load" => Some("after wp-config.php has been loaded into scope."),
        "after_wp_load" => Some("just after the WP load process has completed."),
        _ => None,
    }
}

fn render_help(cmd: &Json, path_parts: &[String], catalog_path: &str) -> String {
    let name = path_parts.join(" ");
    let mut shortdesc = cmd
        .get("description")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    let subs = cmd
        .get("subcommands")
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let has_subs = !subs.is_empty();

    let synopsis_tail = if has_subs {
        "<command>"
    } else {
        cmd.get("synopsis").and_then(Json::as_str).unwrap_or("")
    };
    let synopsis = format!("{name} {synopsis_tail}");

    let alias = if catalog_path.is_empty() {
        None
    } else {
        CATALOG
            .iter()
            .find(|e| e.path == catalog_path)
            .and_then(|e| e.alias)
    };

    if let Some(hook) = cmd.get("hook").and_then(Json::as_str)
        && hook != "after_wp_load"
        && let Some(desc) = hook_description(hook)
    {
        if has_subs {
            shortdesc.push_str(&format!(
                "\n\nUnless overridden, these commands run on the '{hook}' hook, {desc}"
            ));
        } else {
            shortdesc.push_str(&format!(
                "\n\nThis command runs on the '{hook}' hook, {desc}"
            ));
        }
    }

    // Build initial markdown from man.mustache layout.
    let mut out = String::new();
    out.push_str("## NAME\n\n\t");
    out.push_str(&name);
    out.push_str("\n\n");
    if !shortdesc.is_empty() {
        out.push_str("## DESCRIPTION\n\n\t");
        out.push_str(&shortdesc);
        out.push_str("\n\n");
    }
    out.push_str("## SYNOPSIS\n\n\t");
    out.push_str(&synopsis);
    out.push_str("\n\n");
    if let Some(al) = alias {
        out.push_str("## ALIAS\n\n\t");
        out.push_str(al);
        out.push_str("\n\n");
    }

    let mut subcommands_block = String::new();
    if has_subs {
        let max_len = subs
            .iter()
            .map(|s| s.get("name").and_then(Json::as_str).unwrap_or("").len())
            .max()
            .unwrap_or(0);
        subcommands_block.push_str("## SUBCOMMANDS\n\n");
        for s in subs {
            let sname = s.get("name").and_then(Json::as_str).unwrap_or("");
            let sdesc = s.get("description").and_then(Json::as_str).unwrap_or("");
            let pad = " ".repeat(max_len.saturating_sub(sname.len()));
            subcommands_block.push_str(&format!("\t{sname}{pad}\t\t\t{sdesc}\n"));
        }
        subcommands_block.push('\n');
        out.push_str("## SUBCOMMANDS\n");
    }

    let longdesc = cmd.get("longdesc").and_then(Json::as_str).unwrap_or("");
    out.push_str(&parse_reference_links(longdesc));

    // Definition lists: `param\n: desc(\n\n|$)`
    out = rewrap_def_lists(&out);

    // Indent lines with no leading whitespace that aren't section headers.
    let mut indented = String::with_capacity(out.len() + 64);
    for (idx, line) in out.split('\n').enumerate() {
        if idx > 0 {
            indented.push('\n');
        }
        if !line.is_empty()
            && !line.starts_with(' ')
            && !line.starts_with('\t')
            && !line.starts_with("##")
        {
            indented.push('\t');
        }
        indented.push_str(line);
    }

    // De-tab with 2 spaces.
    let tab = "  ";
    let detabbed = indented.replace('\t', tab);

    // Wordwrap with indent (Shell::columns() defaults to 80 when non-TTY).
    let width: usize = 80;
    let mut wrapped = String::with_capacity(detabbed.len() + 64);
    let mut pos = 0;
    while pos < detabbed.len() {
        let next_nl = detabbed[pos..].find('\n').map(|i| pos + i);
        if let Some(nl) = next_nl {
            let line = &detabbed[pos..nl];
            let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
            let rest = &line[leading_spaces..];
            if !rest.is_empty() {
                let prefix = &line[..leading_spaces];
                let avail = width.saturating_sub(leading_spaces).max(1);
                let w = php_wordwrap(rest, avail);
                wrapped.push_str(prefix);
                wrapped.push_str(&w.replace('\n', &format!("\n{prefix}")));
            } else {
                wrapped.push_str(line);
            }
            wrapped.push('\n');
            pos = nl + 1;
        } else {
            wrapped.push_str(&detabbed[pos..]);
            break;
        }
    }

    if !subcommands_block.is_empty() {
        let mut sub_wrapped = String::with_capacity(subcommands_block.len() + 64);
        for line in subcommands_block.split_inclusive('\n') {
            if let Some(stripped) = line.strip_suffix('\n')
                && stripped.starts_with('\t')
                && let Some(triple_idx) = stripped.find("\t\t\t")
            {
                let col1 = stripped[..triple_idx + 3].replace('\t', tab);
                let col2 = stripped[triple_idx + 3..].replace('\t', tab);
                let pad_len = col1.len();
                let pad = " ".repeat(pad_len);
                let avail = width.saturating_sub(pad_len).max(1);
                let w = php_wordwrap(&col2, avail);
                sub_wrapped.push_str(&col1);
                sub_wrapped.push_str(&w.replace('\n', &format!("\n{pad}")));
                sub_wrapped.push('\n');
            } else {
                sub_wrapped.push_str(line);
            }
        }
        wrapped = wrapped.replacen("## SUBCOMMANDS\n", &sub_wrapped, 1);
    }

    // Section headers: `^## ([A-Z ]+)` -> `\1` (no ANSI color when non-TTY).
    let mut final_out = String::with_capacity(wrapped.len());
    for (idx, line) in wrapped.split('\n').enumerate() {
        if idx > 0 {
            final_out.push('\n');
        }
        if let Some(rest) = line.strip_prefix("## ")
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_uppercase() || b == b' ')
        {
            final_out.push_str(rest);
        } else {
            final_out.push_str(line);
        }
    }
    final_out
}

/// Port of `Help_Command::parse_reference_links()`.
fn parse_reference_links(longdesc: &str) -> String {
    let mut description = String::new();
    for line in longdesc.split('\n') {
        if line.starts_with('#') {
            break;
        }
        description.push_str(line);
        description.push('\n');
    }
    if description.is_empty() {
        return longdesc.to_string();
    }

    let mut links: Vec<String> = Vec::new();
    let mut newdesc = String::with_capacity(description.len());
    let mut i = 0;
    let bytes = description.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(close_br) = description[i + 1..].find("](")
        {
            let text_end = i + 1 + close_br;
            let url_start = text_end + 2;
            let rest = &description[url_start..];
            if (rest.starts_with("http://") || rest.starts_with("https://"))
                && let Some(close_par) = rest.find(')')
                && !description[i + 1..text_end].contains('\n')
                && !rest[..close_par].contains('\n')
            {
                let url = &rest[..close_par];
                links.push(url.to_string());
                let n = links.len();
                newdesc.push_str(&description[i..text_end + 1]);
                newdesc.push_str(&format!("[{n}]"));
                i = url_start + close_par + 1;
                continue;
            }
        }
        let ch = description[i..].chars().next().unwrap();
        newdesc.push(ch);
        i += ch.len_utf8();
    }

    if links.is_empty() {
        return longdesc.to_string();
    }
    let mut footnote = String::new();
    for (idx, url) in links.iter().enumerate() {
        footnote.push_str(&format!("[{}] {url}\n", idx + 1));
    }
    let trimmed_new = format!("{}\n\n---\n{footnote}", newdesc.trim());
    longdesc.replace(description.trim(), trimmed_new.trim())
}

/// Port of `preg_replace_callback( '/([^\n]+)\n: (.+?)(\n\n|$)/s', ... )`.
fn rewrap_def_lists(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut pos = 0;
    while pos < text.len() {
        let Some(rel) = text[pos..].find("\n: ") else {
            out.push_str(&text[pos..]);
            break;
        };
        let nl = pos + rel;
        let line_start = text[pos..nl].rfind('\n').map_or(pos, |j| pos + j + 1);
        let param = &text[line_start..nl];
        if param.is_empty() {
            out.push_str(&text[pos..nl + 3]);
            pos = nl + 3;
            continue;
        }
        out.push_str(&text[pos..line_start]);
        let desc_start = nl + 3;
        let (desc_end, next_pos) = match text[desc_start..].find("\n\n") {
            Some(e) => (desc_start + e, desc_start + e + 2),
            None => (text.len(), text.len()),
        };
        let desc = &text[desc_start..desc_end];
        out.push('\t');
        out.push_str(param);
        out.push('\n');
        for (idx, dline) in desc.split('\n').enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            out.push_str("\t\t");
            out.push_str(dline);
        }
        out.push_str("\n\n");
        pos = next_pos;
    }
    out
}

/// PHP `wordwrap( $str, $width, "\n", false )`.
fn php_wordwrap(text: &str, width: usize) -> String {
    let mut out = text.as_bytes().to_vec();
    let (mut last_start, mut last_space) = (0usize, 0usize);
    for current in 0..out.len() {
        if out[current] == b'\n' {
            last_start = current + 1;
            last_space = current + 1;
        } else if out[current] == b' ' {
            if current - last_start >= width {
                out[current] = b'\n';
                last_start = current + 1;
            }
            last_space = current;
        } else if current - last_start >= width && last_start != last_space {
            out[last_space] = b'\n';
            last_start = last_space + 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn pass_through_pager(out: &str) -> Result<(), Halt> {
    if !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        let mut stdout = std::io::stdout().lock();
        let _ = stdout.write_all(out.as_bytes());
        return Ok(());
    }
    let pager = std::env::var("PAGER").unwrap_or_else(|_| "less -R".to_string());
    let mut child = match std::process::Command::new("sh")
        .arg("-c")
        .arg(&pager)
        .stdin(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(out.as_bytes());
            return Ok(());
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(out.as_bytes());
    }
    let _ = child.wait();
    Ok(())
}
