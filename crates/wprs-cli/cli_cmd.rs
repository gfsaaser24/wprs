//! `wp cli` (wp-cli/wp-cli `CLI_Command`, `CLI_Alias_Command`, `CLI_Cache_Command`,
//! WP-CLI 2.11.0).
//!
//! Ported: `version`, `param-dump`, `has-command`, `completions`,
//! `alias list`, `alias get`, `alias is-group`, `alias add`, `alias update`,
//! `alias delete`, `cache clear`, `cache prune`, and parent usage for
//! `cli`, `cli alias`, and `cli cache`.

use super::cli_catalog::{CATALOG, CatalogEntry};
use super::format::{arg_string, json_encode, out, scalar_string, truthy, yaml_dump};
use super::{
    Arg, Assoc, Cli, Command, Globals, Halt, Kind, Param, error, parse_synopsis, print_value,
    var_export, warning,
};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use wprs_php::{Key, PhpArray, Value};

const WP_CLI_VERSION: &str = "2.11.0";

const PARAM_DUMP_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["var_export", "json"],
    default: Some("json"),
};

const ALIAS_LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["yaml", "json", "var_export"],
    default: Some("yaml"),
};

const CLI_INFO_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "json"],
    default: Some("table"),
};

const CLI_CHECK_UPDATE_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json", "count", "yaml"],
    default: Some("table"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "cli alias",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "cli alias add",
        alias: None,
        synopsis: "<key> [--set-user=<user>] [--set-url=<url>] [--set-path=<path>] [--set-ssh=<ssh>] [--set-http=<http>] [--grouping=<grouping>] [--config=<config>]",
        params: &[],
        run: Some(alias_add_cli),
    },
    Command {
        path: "cli alias delete",
        alias: None,
        synopsis: "<key> [--config=<config>]",
        params: &[],
        run: Some(alias_delete_cli),
    },
    Command {
        path: "cli alias get",
        alias: None,
        synopsis: "<key>",
        params: &[],
        run: Some(alias_get),
    },
    Command {
        path: "cli alias is-group",
        alias: None,
        synopsis: "<key>",
        params: &[],
        run: Some(alias_is_group),
    },
    Command {
        path: "cli alias list",
        alias: None,
        synopsis: "[--format=<format>]",
        params: &[ALIAS_LIST_FORMAT],
        run: Some(alias_list),
    },
    Command {
        path: "cli alias update",
        alias: None,
        synopsis: "<key> [--set-user=<user>] [--set-url=<url>] [--set-path=<path>] [--set-ssh=<ssh>] [--set-http=<http>] [--grouping=<grouping>] [--config=<config>]",
        params: &[],
        run: Some(alias_update_cli),
    },
    Command {
        path: "cli cache",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "cli cache clear",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(cache_clear_cli),
    },
    Command {
        path: "cli cache prune",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(cache_prune_cli),
    },
    Command {
        path: "cli check-update",
        alias: None,
        synopsis: "[--patch] [--minor] [--major] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[CLI_CHECK_UPDATE_FORMAT],
        run: Some(check_update_cli),
    },
    Command {
        path: "cli cmd-dump",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(cmd_dump_cli),
    },
    Command {
        path: "cli completions",
        alias: None,
        synopsis: "--line=<line> --point=<point>",
        params: &[
            Param {
                name: "line",
                desc: "The current command line to be executed.",
                options: &[],
                default: None,
            },
            Param {
                name: "point",
                desc: "The index to the current cursor position relative to the beginning of the command.",
                options: &[],
                default: None,
            },
        ],
        run: Some(completions),
    },
    Command {
        path: "cli has-command",
        alias: None,
        synopsis: "<command_name>...",
        params: &[],
        run: Some(has_command),
    },
    Command {
        path: "cli info",
        alias: None,
        synopsis: "[--format=<format>]",
        params: &[CLI_INFO_FORMAT],
        run: Some(info_cli),
    },
    Command {
        path: "cli param-dump",
        alias: None,
        synopsis: "[--with-values] [--format=<format>]",
        params: &[PARAM_DUMP_FORMAT],
        run: Some(param_dump),
    },
    Command {
        path: "cli update",
        alias: None,
        synopsis: "[--patch] [--minor] [--major] [--stable] [--nightly] [--yes] [--insecure]",
        params: &[],
        run: Some(update_cli),
    },
    Command {
        path: "cli version",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(version),
    },
];

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn flag(assoc: &Assoc, name: &str) -> bool {
    assoc.get(name).is_some_and(|a| truthy(&arg_string(a)))
}

/// CLI_Command::version.
fn version(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    cli.line(format!("WP-CLI {WP_CLI_VERSION}").as_bytes());
    Ok(())
}

/// WP-CLI 2.11.0 `php/config-spec.php` merged with `Configurator::__construct` defaults.
fn config_spec() -> PhpArray {
    #[allow(clippy::type_complexity)]
    struct SpecDef {
        name: &'static str,
        runtime: Value,
        file: Value,
        default: Value,
        multiple: bool,
        desc: Option<&'static str>,
        deprecated: Option<&'static str>,
        hidden: bool,
    }
    let defs = [
        SpecDef {
            name: "path",
            runtime: text("=<path>"),
            file: text("<path>"),
            default: Value::Null,
            multiple: false,
            desc: Some("Path to the WordPress files."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "url",
            runtime: text("=<url>"),
            file: text("<url>"),
            default: Value::Null,
            multiple: false,
            desc: Some(
                "Pretend request came from given URL. In multisite, this argument is how the target site is specified.",
            ),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "ssh",
            runtime: text("=[<scheme>:][<user>@]<host|container>[:<port>][<path>]"),
            file: text("[<scheme>:][<user>@]<host|container>[:<port>][<path>]"),
            default: Value::Null,
            multiple: false,
            desc: Some(
                "Perform operation against a remote server over SSH (or a container using scheme of \"docker\", \"docker-compose\", \"docker-compose-run\", \"vagrant\").",
            ),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "http",
            runtime: text("=<http>"),
            file: text("<http>"),
            default: Value::Null,
            multiple: false,
            desc: Some("Perform operation against a remote WordPress installation over HTTP."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "blog",
            runtime: text("=<url>"),
            file: Value::Bool(false),
            default: Value::Null,
            multiple: false,
            desc: None,
            deprecated: Some("Use --url instead."),
            hidden: false,
        },
        SpecDef {
            name: "user",
            runtime: text("=<id|login|email>"),
            file: text("<id|login|email>"),
            default: Value::Null,
            multiple: false,
            desc: Some("Set the WordPress user."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "skip-plugins",
            runtime: text("[=<plugins>]"),
            file: text("<list>"),
            default: text(""),
            multiple: false,
            desc: Some(
                "Skip loading all plugins, or a comma-separated list of plugins. Note: mu-plugins are still loaded.",
            ),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "skip-themes",
            runtime: text("[=<themes>]"),
            file: text("<list>"),
            default: text(""),
            multiple: false,
            desc: Some("Skip loading all themes, or a comma-separated list of themes."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "skip-packages",
            runtime: text(""),
            file: text("<bool>"),
            default: Value::Bool(false),
            multiple: false,
            desc: Some("Skip loading all installed packages."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "require",
            runtime: text("=<path>"),
            file: text("<path>"),
            default: Value::Array(PhpArray::new()),
            multiple: true,
            desc: Some("Load PHP file before running the command (may be used more than once)."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "exec",
            runtime: text("=<php-code>"),
            file: text("<php-code>"),
            default: Value::Array(PhpArray::new()),
            multiple: true,
            desc: Some("Execute PHP code before running the command (may be used more than once)."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "context",
            runtime: text("=<context>"),
            file: text("<context>"),
            default: text("cli"),
            multiple: false,
            desc: Some("Load WordPress in a given context."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "disabled_commands",
            runtime: Value::Bool(false),
            file: text("<list>"),
            default: Value::Array(PhpArray::new()),
            multiple: false,
            desc: Some("(Sub)commands to disable."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "color",
            runtime: Value::Bool(true),
            file: text("<bool>"),
            default: text("auto"),
            multiple: false,
            desc: Some("Whether to colorize the output."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "debug",
            runtime: text("[=<group>]"),
            file: text("<group>"),
            default: Value::Bool(false),
            multiple: false,
            desc: Some(
                "Show all PHP errors and add verbosity to WP-CLI output. Built-in groups include: bootstrap, commandfactory, and help.",
            ),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "prompt",
            runtime: text("[=<assoc>]"),
            file: Value::Bool(false),
            default: Value::Bool(false),
            multiple: false,
            desc: Some(
                "Prompt the user to enter values for all command arguments, or a subset specified as comma-separated values.",
            ),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "quiet",
            runtime: text(""),
            file: text("<bool>"),
            default: Value::Bool(false),
            multiple: false,
            desc: Some("Suppress informational messages."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "apache_modules",
            runtime: Value::Bool(false),
            file: text("<list>"),
            default: Value::Array(PhpArray::new()),
            multiple: true,
            desc: Some("List of Apache Modules that are to be reported as loaded."),
            deprecated: None,
            hidden: false,
        },
        SpecDef {
            name: "allow-root",
            runtime: text(""),
            file: Value::Bool(false),
            default: Value::Null,
            multiple: false,
            desc: None,
            deprecated: None,
            hidden: true,
        },
    ];
    let mut spec = PhpArray::new();
    for def in defs {
        let mut entry = PhpArray::new();
        entry.insert(key("runtime"), def.runtime);
        entry.insert(key("file"), def.file);
        entry.insert(key("synopsis"), text(""));
        entry.insert(key("default"), def.default);
        entry.insert(key("multiple"), Value::Bool(def.multiple));
        if let Some(desc) = def.desc {
            entry.insert(key("desc"), text(desc));
        }
        if let Some(deprecated) = def.deprecated {
            entry.insert(key("deprecated"), text(deprecated));
        }
        if def.hidden {
            entry.insert(key("hidden"), Value::Bool(true));
        }
        spec.insert(key(def.name), Value::Array(entry));
    }
    spec
}

/// CLI_Command::param_dump.
fn param_dump(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let mut spec = config_spec();
    if flag(assoc, "with-values") {
        let mut updated = PhpArray::new();
        for (k, v) in spec.iter() {
            let mut entry = match v {
                Value::Array(a) => a.clone(),
                _ => continue,
            };
            let name = match k {
                Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            let current = match name.as_str() {
                "path" => text(&cli.root.to_string_lossy()),
                "quiet" => Value::Bool(cli.quiet),
                _ => entry.get(&key("default")).cloned().unwrap_or(Value::Null),
            };
            entry.insert(key("current"), current);
            updated.insert(k.clone(), Value::Array(entry));
        }
        spec = updated;
    }
    let value = Value::Array(spec);
    let format = assoc.get("format").map(arg_string).unwrap_or_default();
    if format == "var_export" {
        let mut bytes = Vec::new();
        var_export(&value, 1, &mut bytes)?;
        out(&bytes);
    } else {
        let bytes = json_encode(&value)?;
        out(&bytes);
    }
    Ok(())
}

/// Runner::find_command_to_run over the static WP-CLI 2.11.0 catalog.
/// Returns `Some((Option<entry>, remaining_args))` where `None` entry is the
/// root `wp` command itself.
fn find_command_in_catalog<'a>(
    args: &[&'a str],
) -> Option<(Option<&'static CatalogEntry>, Vec<&'a str>)> {
    let mut current: Option<&'static CatalogEntry> = None;
    let mut idx = 0usize;
    while idx < args.len() {
        let can_have_subcommands = current.is_none_or(|c| c.composite);
        if !can_have_subcommands {
            break;
        }
        let token = args[idx];
        let parent_prefix = current.map(|c| c.path);
        let found = CATALOG.iter().find(|entry| {
            let child_name = match parent_prefix {
                None => (!entry.path.contains(' ')).then_some(entry.path),
                Some(prefix) => entry
                    .path
                    .strip_prefix(prefix)
                    .and_then(|rest| rest.strip_prefix(' '))
                    .filter(|rest| !rest.contains(' ')),
            };
            child_name.is_some_and(|n| n == token || entry.alias == Some(token))
        })?;
        current = Some(found);
        idx += 1;
    }
    Some((current, args[idx..].to_vec()))
}

/// CLI_Command::has_command.
fn has_command(_cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let joined = args.join(" ");
    let parts: Vec<&str> = joined.split(' ').collect();
    if find_command_in_catalog(&parts).is_some() {
        Ok(())
    } else {
        Err(Halt(1))
    }
}

/// PHP `substr( $str, 0, (int) $point )`.
fn php_substr_from_zero(s: &str, point_str: &str) -> String {
    let point = Value::String(point_str.as_bytes().to_vec()).to_int();
    let bytes = s.as_bytes();
    let len = bytes.len() as i64;
    let end = if point < 0 {
        (len + point).max(0) as usize
    } else {
        point.min(len) as usize
    };
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// `WP_CLI\Completions::get_global_parameters()`.
fn global_completion_params() -> Vec<(String, bool)> {
    // Returns (flag_name, takes_equals) matching Completions::get_global_parameters()
    // in config-spec.php order.
    let spec = config_spec();
    let mut out = Vec::new();
    for (k, v) in spec.iter() {
        let Key::String(name_bytes) = k else {
            continue;
        };
        let Value::Array(details) = v else {
            continue;
        };
        if details.get(&key("deprecated")).is_some() || details.get(&key("hidden")).is_some() {
            continue;
        }
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        match details.get(&key("runtime")) {
            Some(Value::Bool(false)) | None => continue,
            Some(Value::Bool(true)) => {
                // `color` -> `--color ` and `--no-color `
                out.push((name.clone(), false));
                out.push((format!("no-{name}"), false));
            }
            Some(Value::String(s)) if s.is_empty() => {
                out.push((name, false));
            }
            Some(Value::String(_)) => {
                out.push((name, true));
            }
            _ => {
                out.push((name, false));
            }
        }
    }
    out
}

/// CLI_Command::completions (`WP_CLI\Completions`).
fn completions(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let raw_line = assoc.get("line").map(arg_string).unwrap_or_default();
    let raw_point = assoc.get("point").map(arg_string).unwrap_or_default();
    let line = php_substr_from_zero(&raw_line, &raw_point);

    let mut words: Vec<String> = line.split(' ').map(str::to_string).collect();
    if !words.is_empty() {
        words.remove(0); // First word is always `wp`.
    }
    let cur_word = words.last().cloned().unwrap_or_default();
    if !cur_word.is_empty() && !cur_word.starts_with('-') {
        words.pop();
    }

    let mut is_alias = false;
    let mut is_help = false;
    if let Some(first) = words.first() {
        if first.starts_with('@') {
            words.remove(0);
            if !words.is_empty() {
                is_alias = true;
            }
        } else if first == "help" {
            words.remove(0);
            is_help = true;
        }
    }

    // Completions::get_command($words).
    let mut positional: Vec<String> = Vec::new();
    let mut assoc_seen: Vec<String> = Vec::new();
    let last_idx = words.len().saturating_sub(1);
    for (i, arg) in words.iter().enumerate() {
        if let Some(rest) = arg.strip_prefix("--")
            && !rest.is_empty()
        {
            if let Some((name, _)) = rest.split_once('=') {
                if !name.is_empty() {
                    assoc_seen.push(name.to_string());
                }
            } else if i != last_idx {
                assoc_seen.push(rest.to_string());
            }
            continue;
        }
        positional.push(arg.clone());
    }

    let pos_refs: Vec<&str> = positional.iter().map(String::as_str).collect();
    let found = match find_command_in_catalog(&pos_refs) {
        Some(res) => Some(res),
        None => {
            if positional.last().is_some_and(|w| w == &cur_word) {
                positional.pop();
                let pos_refs2: Vec<&str> = positional.iter().map(String::as_str).collect();
                find_command_in_catalog(&pos_refs2)
            } else {
                None
            }
        }
    };
    let Some((cmd_opt, _rem)) = found else {
        return Ok(());
    };

    let mut opts: Vec<String> = Vec::new();
    let mut add = |opt: String| {
        if cur_word.is_empty() || opt.starts_with(&cur_word) {
            opts.push(opt);
        }
    };

    let synopsis = cmd_opt.map_or("", |c| c.synopsis);
    let specs = parse_synopsis(synopsis);
    for spec in &specs {
        if matches!(spec.kind, Kind::Positional) && spec.name == "file" {
            add("<file> ".to_string());
            for opt in opts {
                cli.line(opt.as_bytes());
            }
            return Ok(());
        }
    }

    let can_have_subcommands = cmd_opt.is_none_or(|c| c.composite);
    if can_have_subcommands {
        if cmd_opt.is_none() && !is_alias && !is_help {
            for (k, _) in runtime_aliases().iter() {
                if let Key::String(s) = k {
                    add(format!("{} ", String::from_utf8_lossy(s)));
                }
            }
        }
        let parent_prefix = cmd_opt.map(|c| c.path);
        let mut sub_names: Vec<&str> = CATALOG
            .iter()
            .filter_map(|entry| match parent_prefix {
                None => (!entry.path.contains(' ')).then_some(entry.path),
                Some(prefix) => entry
                    .path
                    .strip_prefix(prefix)
                    .and_then(|rest| rest.strip_prefix(' '))
                    .filter(|rest| !rest.contains(' ')),
            })
            .collect();
        sub_names.sort_unstable();
        for name in sub_names {
            add(format!("{name} "));
        }
    } else {
        for spec in &specs {
            if !matches!(spec.kind, Kind::Flag | Kind::Assoc) {
                continue;
            }
            if assoc_seen.iter().any(|s| s == &spec.name) {
                continue;
            }
            let mut opt = format!("--{}", spec.name);
            if matches!(spec.kind, Kind::Flag) {
                opt.push(' ');
            } else if !spec.value_optional {
                opt.push('=');
            }
            add(opt);
        }
        for (param, takes_eq) in global_completion_params() {
            if assoc_seen.iter().any(|s| s == &param) {
                continue;
            }
            let mut opt = format!("--{param}");
            opt.push(if takes_eq { '=' } else { ' ' });
            add(opt);
        }
    }

    for opt in opts {
        cli.line(opt.as_bytes());
    }
    Ok(())
}

const ALIAS_SPEC: &[&str] = &["user", "url", "path", "ssh", "http", "proxyjump", "key"];

fn emit_line(msg: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{msg}");
}

fn emit_success(quiet: bool, msg: &str) {
    if !quiet {
        emit_line(&format!("Success: {msg}"));
    }
}

/// `@when before_wp_load` entry point for `wp cli cache` and `wp cli alias`.
pub(super) fn try_run_before_wp_load(
    path: &str,
    globals: &Globals,
    args: &[String],
    assoc: &Assoc,
) -> Option<Result<(), Halt>> {
    match path {
        "cli cache clear" => Some(cache_clear(globals.quiet)),
        "cli cache prune" => Some(cache_prune(globals.quiet)),
        "cli alias add" => Some(alias_add(globals.quiet, args, assoc)),
        "cli alias update" => Some(alias_update(globals.quiet, args, assoc)),
        "cli alias delete" => Some(alias_delete(globals.quiet, args, assoc)),
        "cli alias list" => Some(alias_list_direct(assoc)),
        "cli alias get" => Some(alias_get_direct(globals.quiet, args)),
        "cli alias is-group" => Some(alias_is_group_direct(args)),
        "cli cmd-dump" => Some(super::help::cmd_dump()),
        "cli info" => Some(info_direct(assoc)),
        "cli check-update" => Some(Err(super::unsupported(
            "checking GitHub for WP-CLI updates",
        ))),
        "cli update" => Some(Err(super::unsupported(
            "self-updating wprs via `wp cli update`",
        ))),
        _ => None,
    }
}

fn info_cli(_: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    info_direct(assoc)
}

fn check_update_cli(_: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    Err(super::unsupported("checking GitHub for WP-CLI updates"))
}

fn update_cli(_: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    Err(super::unsupported("self-updating wprs via `wp cli update`"))
}

fn info_direct(assoc: &Assoc) -> Result<(), Halt> {
    let os = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let shell = std::env::var("SHELL").unwrap_or_default();
    let cache_dir = resolve_cache_dir(true)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let format = assoc
        .get("format")
        .map(arg_string)
        .unwrap_or_else(|| "table".to_string());
    if format == "json" {
        let mut map = PhpArray::new();
        map.insert(key("system_os"), text(&os));
        map.insert(key("shell"), text(&shell));
        map.insert(key("wp_cli_cache_dir_path"), text(&cache_dir));
        map.insert(key("wp_cli_version"), text(WP_CLI_VERSION));
        let bytes = json_encode(&Value::Array(map))?;
        emit_line(&String::from_utf8_lossy(&bytes));
    } else {
        emit_line(&format!("OS:\t{os}"));
        emit_line(&format!("Shell:\t{shell}"));
        emit_line(&format!("WP-CLI cache dir:\t{cache_dir}"));
        emit_line(&format!("WP-CLI version:\t{WP_CLI_VERSION}"));
    }
    Ok(())
}

fn cmd_dump_cli(_: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    super::help::cmd_dump()
}

fn home_dir() -> String {
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return home.trim_end_matches(['/', '\\']).to_string();
    }
    String::new()
}

fn is_null_device_path(dir: &str) -> bool {
    for part in dir.split(['/', '\\']) {
        if matches!(part, "$null" | "nul" | "NUL") {
            return true;
        }
    }
    dir == "/dev/null" || dir.starts_with("/dev/null/") || dir.contains("/dev/null/")
}

fn resolve_cache_dir(quiet: bool) -> Result<PathBuf, Halt> {
    let dir_str = match std::env::var("WP_CLI_CACHE_DIR") {
        Ok(v) if !v.is_empty() => v,
        _ => format!("{}/.wp-cli/cache", home_dir()),
    };
    if is_null_device_path(&dir_str) {
        return Err(error("Cache directory does not exist."));
    }
    let path = PathBuf::from(&dir_str);
    if !path.is_dir()
        && let Err(e) = fs::create_dir_all(&path)
    {
        if !quiet {
            warning(&format!("Failed to create directory '{dir_str}/': {e}."));
        }
        return Err(error("Cache directory does not exist."));
    }
    Ok(path)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

/// CLI_Cache_Command::cache_clear.
fn cache_clear(quiet: bool) -> Result<(), Halt> {
    let root = resolve_cache_dir(quiet)?;
    let mut files = Vec::new();
    collect_files(&root, &mut files);
    for file in files {
        let _ = fs::remove_file(file);
    }
    emit_success(quiet, "Cache cleared.");
    Ok(())
}

/// CLI_Cache_Command::cache_prune (`WP_CLI\FileCache::prune`).
fn cache_prune(quiet: bool) -> Result<(), Halt> {
    let root = resolve_cache_dir(quiet)?;
    let mut files = Vec::new();
    collect_files(&root, &mut files);
    files.sort();
    let mut files_to_delete: HashMap<String, PathBuf> = HashMap::new();
    for file in files {
        let Some(basename) = file.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let ext = file.extension().and_then(|s| s.to_str()).unwrap_or("");
        let without_ext = basename.strip_suffix(ext).unwrap_or(basename);
        let Some(timestamp) = without_ext.rsplit('-').next() else {
            continue;
        };
        if Value::String(timestamp.as_bytes().to_vec())
            .numeric_value()
            .is_none()
        {
            continue;
        }
        let needle = format!("-{timestamp}");
        let base_without_ts = basename.replace(&needle, "");
        if let Some(older) = files_to_delete.insert(base_without_ts, file) {
            let _ = fs::remove_file(older);
        }
    }
    emit_success(quiet, "Cache pruned.");
    Ok(())
}

fn cache_clear_cli(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    cache_clear(cli.quiet)
}

fn cache_prune_cli(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    cache_prune(cli.quiet)
}

fn is_valid_alias_name(s: &str) -> bool {
    s.starts_with('@')
        && s.len() > 1
        && s.as_bytes()[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn normalize_alias(alias: &str) -> String {
    if alias.starts_with('@') {
        alias.to_string()
    } else {
        format!("@{}", alias.trim_start_matches('@'))
    }
}

fn global_config_path(create: bool) -> String {
    let config_path = match std::env::var("WP_CLI_CONFIG_PATH") {
        Ok(v) if !v.is_empty() => v,
        _ => format!("{}/.wp-cli/config.yml", home_dir()),
    };
    let p = Path::new(&config_path);
    if create && !p.exists() {
        // Matches PHP `touch $config_path` (only succeeds if parent dir exists).
        let _ = fs::OpenOptions::new().create(true).append(true).open(p);
    }
    if p.is_file() && fs::File::open(p).is_ok() {
        config_path
    } else {
        String::new()
    }
}

fn project_config_path() -> String {
    let Ok(mut dir) = std::env::current_dir() else {
        return String::new();
    };
    let mut wp_load_count = 0usize;
    loop {
        if dir.join("wp-load.php").exists() {
            wp_load_count += 1;
            if wp_load_count > 1 {
                return String::new();
            }
        }
        for name in ["wp-cli.local.yml", "wp-cli.yml"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return candidate.to_string_lossy().into_owned();
            }
        }
        if !dir.pop() {
            return String::new();
        }
    }
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let inner = &s[1..s.len() - 1];
        return inner
            .replace("\\\"", "\"")
            .replace("\\n", "\n")
            .replace("\\\\", "\\");
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return s[1..s.len() - 1].replace("''", "'");
    }
    s.to_string()
}

/// Minimal Spyc-compatible YAML parser for WP-CLI config/alias files.
fn load_yaml_file(path: &str) -> PhpArray {
    let mut root = PhpArray::new();
    if path.is_empty() {
        return root;
    }
    let Ok(content) = fs::read_to_string(path) else {
        return root;
    };
    let mut current_key: Option<String> = None;
    let mut current_map: Option<PhpArray> = None;

    let flush = |root: &mut PhpArray, k: &mut Option<String>, m: &mut Option<PhpArray>| {
        if let (Some(name), Some(arr)) = (k.take(), m.take()) {
            root.insert(key(&name), Value::Array(arr));
        }
    };

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" || trimmed == "..." {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent == 0 {
            flush(&mut root, &mut current_key, &mut current_map);
            if let Some((k, rest)) = trimmed.split_once(':') {
                let k = unquote_yaml_scalar(k);
                let val = rest.trim();
                if val.is_empty() {
                    current_key = Some(k);
                    current_map = Some(PhpArray::new());
                } else {
                    root.insert(key(&k), text(&unquote_yaml_scalar(val)));
                }
            }
        } else if let Some(ref mut arr) = current_map {
            if let Some(item) = trimmed.strip_prefix("- ") {
                let idx = arr.iter().count() as i64;
                arr.insert(Key::Int(idx), text(&unquote_yaml_scalar(item)));
            } else if let Some((k, rest)) = trimmed.split_once(':') {
                let k = unquote_yaml_scalar(k);
                let val = unquote_yaml_scalar(rest);
                arr.insert(key(&k), text(&val));
            }
        }
    }
    flush(&mut root, &mut current_key, &mut current_map);
    root
}

fn extract_aliases_from_yaml(yaml: &PhpArray, out: &mut PhpArray) {
    for (k, v) in yaml.iter() {
        let Key::String(kb) = k else {
            continue;
        };
        let name = String::from_utf8_lossy(kb);
        if !is_valid_alias_name(&name) {
            continue;
        }
        let Value::Array(entry) = v else {
            continue;
        };
        let is_group = entry.iter().next().is_some_and(|(ek, ev)| {
            matches!(ek, Key::Int(_)) && matches!(ev, Value::String(s) if s.starts_with(b"@"))
        });
        if is_group {
            out.insert(k.clone(), Value::Array(entry.clone()));
        } else {
            let mut ordered = PhpArray::new();
            for spec_key in ALIAS_SPEC {
                if let Some(val) = entry.get(&key(spec_key)) {
                    ordered.insert(key(spec_key), val.clone());
                }
            }
            out.insert(k.clone(), Value::Array(ordered));
        }
    }
}

/// Aliases loaded from `WP_CLI_RUNTIME_ALIAS` or global/project YAML config files
/// (`Configurator::get_aliases`).
fn runtime_aliases() -> PhpArray {
    if let Ok(raw) = std::env::var("WP_CLI_RUNTIME_ALIAS") {
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return PhpArray::new();
        };
        let Value::Array(parsed) = Value::from_json(json) else {
            return PhpArray::new();
        };
        let mut out = PhpArray::new();
        extract_aliases_from_yaml(&parsed, &mut out);
        return out;
    }

    let mut extracted = PhpArray::new();
    let g_path = global_config_path(false);
    if !g_path.is_empty() {
        extract_aliases_from_yaml(&load_yaml_file(&g_path), &mut extracted);
    }
    let p_path = project_config_path();
    if !p_path.is_empty() {
        extract_aliases_from_yaml(&load_yaml_file(&p_path), &mut extracted);
    }
    if extracted.is_empty() {
        return PhpArray::new();
    }
    let mut with_all = PhpArray::new();
    with_all.insert(
        key("@all"),
        text("Run command against every registered alias."),
    );
    for (k, v) in extracted.iter() {
        with_all.insert(k.clone(), v.clone());
    }
    with_all
}

fn get_aliases_data(
    config: &str,
    alias: &str,
    create_config_file: bool,
) -> Result<(String, PhpArray), Halt> {
    let g_path = global_config_path(create_config_file);
    let g_aliases = load_yaml_file(&g_path);
    let p_path = project_config_path();
    let p_aliases = load_yaml_file(&p_path);

    if config == "global" {
        Ok((g_path, g_aliases))
    } else if config == "project" {
        Ok((p_path, p_aliases))
    } else {
        let in_g = g_aliases.get(&key(alias)).is_some();
        let in_p = p_aliases.get(&key(alias)).is_some();
        if in_g && in_p {
            Err(error(&format!(
                "Key '{alias}' found in more than one path. Please pass --config param."
            )))
        } else if in_g {
            Ok((g_path, g_aliases))
        } else {
            Ok((p_path, p_aliases))
        }
    }
}

fn validate_config_file(config_path: &str) -> Result<(), Halt> {
    let p = Path::new(config_path);
    if config_path.is_empty() || !p.exists() || fs::OpenOptions::new().write(true).open(p).is_err()
    {
        return Err(error(&format!("Config file does not exist: {config_path}")));
    }
    Ok(())
}

fn validate_alias_input(assoc: &Assoc, grouping: Option<&str>) -> Result<(), Halt> {
    let grouping_empty = grouping.is_none_or(str::is_empty);
    let set_keys: Vec<(&str, &Arg)> = assoc
        .iter()
        .filter(|(k, _)| {
            k.starts_with("set-") && k.len() > 4 && k.as_bytes()[4].is_ascii_alphanumeric()
                || k.as_bytes().get(4) == Some(&b'_')
        })
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    if grouping_empty && set_keys.is_empty() {
        return Err(error("No valid arguments passed."));
    }
    let has_value = set_keys.iter().any(|(_, v)| truthy(&arg_string(v)));
    if grouping_empty && !has_value {
        return Err(error("No value passed to arguments."));
    }
    Ok(())
}

fn validate_alias_type(
    aliases: &PhpArray,
    alias: &str,
    assoc: &Assoc,
    grouping: Option<&str>,
) -> Result<(), Halt> {
    let Some(Value::Array(alias_data)) = aliases.get(&key(alias)) else {
        return Ok(());
    };
    let is_group = alias_data.iter().any(|(_, v)| {
        matches!(v, Value::String(s) if s.starts_with(b"@") && s.len() > 1 && (s[1].is_ascii_alphanumeric() || s[1] == b'_'))
    });
    let has_set_arg = assoc
        .iter()
        .any(|(k, _)| k.starts_with("set-") && k.len() > 4);
    let grouping_nonempty = grouping.is_some_and(|g| !g.is_empty());
    if is_group && has_set_arg {
        return Err(error(
            "Trying to update group alias with invalid arguments.",
        ));
    }
    if !is_group && grouping_nonempty {
        return Err(error(
            "Trying to update simple alias with invalid --grouping argument.",
        ));
    }
    Ok(())
}

fn build_aliases(
    mut aliases: PhpArray,
    raw_alias: &str,
    assoc: &Assoc,
    grouping: Option<&str>,
    is_update: bool,
) -> Result<PhpArray, Halt> {
    let alias = normalize_alias(raw_alias);
    if grouping.is_some() {
        let invalid: Vec<&str> = assoc
            .iter()
            .map(|(k, _)| k.as_str())
            .filter(|k| *k != "config" && *k != "grouping")
            .collect();
        if !invalid.is_empty() {
            return Err(error(&format!(
                "--grouping argument works alone. Found invalid arg(s) '{}'.",
                invalid.join(",")
            )));
        }
    }
    if is_update {
        validate_alias_type(&aliases, &alias, assoc, grouping)?;
    }
    if let Some(group_str) = grouping {
        if !group_str.is_empty() {
            let mut list = PhpArray::new();
            for (idx, part) in group_str.split(',').enumerate() {
                list.insert(
                    Key::Int(idx as i64),
                    text(&format!("@{}", part.trim_start_matches('@'))),
                );
            }
            aliases.insert(key(&alias), Value::Array(list));
        }
    } else {
        let mut entry = match aliases.get(&key(&alias)) {
            Some(Value::Array(a)) => a.clone(),
            _ => PhpArray::new(),
        };
        for (k, v) in assoc.iter() {
            if k.contains("set-") {
                let alias_key = k.split('-').nth(1).unwrap_or("");
                let val_str = arg_string(v);
                if !alias_key.is_empty() && !val_str.is_empty() && val_str != "0" {
                    entry.insert(key(alias_key), text(&val_str));
                }
            }
        }
        aliases.insert(key(&alias), Value::Array(entry));
    }
    Ok(aliases)
}

fn process_aliases(
    quiet: bool,
    aliases: &PhpArray,
    raw_alias: &str,
    config_path: &str,
    operation: &str,
) -> Result<(), Halt> {
    let alias = normalize_alias(raw_alias);
    let yaml_bytes = yaml_dump(&Value::Array(aliases.clone()));
    if !yaml_bytes.is_empty() && fs::write(config_path, &yaml_bytes).is_ok() {
        emit_success(quiet, &format!("{operation} '{alias}' alias."));
    }
    Ok(())
}

/// CLI_Alias_Command::add.
fn alias_add(quiet: bool, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let config = assoc
        .str("config")
        .filter(|s| !s.is_empty())
        .unwrap_or("global");
    let (config_path, aliases) = get_aliases_data(config, "", true)?;
    validate_config_file(&config_path)?;
    let alias = &args[0];
    let grouping = assoc.get("grouping").map(arg_string);
    validate_alias_input(assoc, grouping.as_deref())?;
    if aliases.get(&key(alias)).is_some() {
        return Err(error(&format!("Key '{alias}' exists already.")));
    }
    let aliases = build_aliases(aliases, alias, assoc, grouping.as_deref(), false)?;
    process_aliases(quiet, &aliases, alias, &config_path, "Added")
}

/// CLI_Alias_Command::update.
fn alias_update(quiet: bool, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let config = assoc.str("config").filter(|s| !s.is_empty()).unwrap_or("");
    let alias = &args[0];
    let grouping = assoc.get("grouping").map(arg_string);
    let (config_path, aliases) = get_aliases_data(config, alias, true)?;
    validate_config_file(&config_path)?;
    validate_alias_input(assoc, grouping.as_deref())?;
    let missing = match aliases.get(&key(alias)) {
        None | Some(Value::Null) => true,
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::String(s)) => s.is_empty(),
        _ => false,
    };
    if missing {
        return Err(error(&format!("No alias found with key '{alias}'.")));
    }
    let aliases = build_aliases(aliases, alias, assoc, grouping.as_deref(), true)?;
    process_aliases(quiet, &aliases, alias, &config_path, "Updated")
}

/// CLI_Alias_Command::delete.
fn alias_delete(quiet: bool, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let alias = &args[0];
    let config = assoc.str("config").filter(|s| !s.is_empty()).unwrap_or("");
    let (config_path, mut aliases) = get_aliases_data(config, alias, false)?;
    validate_config_file(&config_path)?;
    let missing = match aliases.get(&key(alias)) {
        None | Some(Value::Null) => true,
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::String(s)) => s.is_empty(),
        _ => false,
    };
    if missing {
        return Err(error(&format!("No alias found with key '{alias}'.")));
    }
    aliases.remove(&key(alias));
    process_aliases(quiet, &aliases, alias, &config_path, "Deleted")
}

fn alias_add_cli(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    alias_add(cli.quiet, args, assoc)
}

fn alias_update_cli(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    alias_update(cli.quiet, args, assoc)
}

fn alias_delete_cli(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    alias_delete(cli.quiet, args, assoc)
}

fn alias_list_direct(assoc: &Assoc) -> Result<(), Halt> {
    let aliases = runtime_aliases();
    let mut assoc = assoc.clone();
    if assoc.get("format").is_none() {
        assoc.set("format", Arg::Str("yaml".into()));
    }
    print_value(&Value::Array(aliases), &assoc)
}

fn alias_get_direct(quiet: bool, args: &[String]) -> Result<(), Halt> {
    let alias = &args[0];
    let aliases = runtime_aliases();
    let Some(Value::Array(entry)) = aliases.get(&key(alias)) else {
        return Err(error(&format!("No alias found with key '{alias}'.")));
    };
    if entry.is_empty() {
        return Err(error(&format!("No alias found with key '{alias}'.")));
    }
    for (k, v) in entry.iter() {
        let k_str = match k {
            Key::Int(i) => i.to_string(),
            Key::String(s) => String::from_utf8_lossy(s).into_owned(),
        };
        let v_bytes = scalar_string(v)?;
        let v_str = String::from_utf8_lossy(&v_bytes);
        if !quiet {
            emit_line(&format!("{k_str}: {v_str}"));
        }
    }
    Ok(())
}

fn alias_is_group_direct(args: &[String]) -> Result<(), Halt> {
    let alias = &args[0];
    let aliases = runtime_aliases();
    let Some(Value::Array(entry)) = aliases.get(&key(alias)) else {
        return Err(error(&format!("No alias found with key '{alias}'.")));
    };
    let Some((first_key, first_val)) = entry.iter().next() else {
        return Err(error(&format!("No alias found with key '{alias}'.")));
    };
    let is_numeric_key = match first_key {
        Key::Int(_) => true,
        Key::String(s) => Value::String(s.clone()).numeric_value().is_some(),
    };
    let starts_with_at = match first_val {
        Value::String(s) => s.starts_with(b"@"),
        _ => false,
    };
    if is_numeric_key && starts_with_at {
        Ok(())
    } else {
        Err(Halt(1))
    }
}

/// CLI_Alias_Command::list_.
fn alias_list(_cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    alias_list_direct(assoc)
}

/// CLI_Alias_Command::get.
fn alias_get(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    alias_get_direct(cli.quiet, args)
}

/// CLI_Alias_Command::is_group.
fn alias_is_group(_cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    alias_is_group_direct(args)
}
