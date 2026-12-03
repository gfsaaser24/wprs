//! `wp import` (`Import_Command`), `wp eval` (`Eval_Command`),
//! `wp eval-file` (`EvalFile_Command`), `wp shell` (`Shell_Command`),
//! and `wp server` (`Server_Command`, WP-CLI 2.11.0).

use super::format::{arg_string, truthy};
use super::{Assoc, Cli, Command, Globals, Halt, Param, error, unsupported};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

const IMPORT_AUTHORS: Param = Param {
    name: "authors",
    desc: "How the author mapping should be handled. Options are 'create', 'mapping.csv', or 'skip'. The first will create any non-existent users from the WXR file. The second will read author mapping associations from a CSV, or create a CSV for editing if the file path doesn't exist. The CSV requires two columns, and a header row like \"old_user_login,new_user_login\". The last option will skip any author mapping.",
    options: &[],
    default: None,
};

const SERVER_PARAMS: &[Param] = &[
    Param {
        name: "host",
        desc: "The hostname to bind the server to.",
        options: &[],
        default: Some("localhost"),
    },
    Param {
        name: "port",
        desc: "The port number to bind the server to.",
        options: &[],
        default: Some("8080"),
    },
];

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "eval",
        alias: None,
        synopsis: "<php-code> [--skip-wordpress]",
        params: &[],
        run: Some(eval_cmd),
    },
    Command {
        path: "eval-file",
        alias: None,
        synopsis: "<file> [<arg>...] [--skip-wordpress] [--use-include]",
        params: &[],
        run: Some(eval_file),
    },
    Command {
        path: "import",
        alias: None,
        synopsis: "<file>... --authors=<authors> [--skip=<data-type>]",
        params: &[IMPORT_AUTHORS],
        run: Some(import_cmd),
    },
    Command {
        path: "server",
        alias: None,
        synopsis: "[--host=<host>] [--port=<port>] [--docroot=<path>] [--config=<file>]",
        params: SERVER_PARAMS,
        run: Some(server_unreachable),
    },
    Command {
        path: "shell",
        alias: None,
        synopsis: "[--basic]",
        params: &[],
        run: Some(shell_cmd),
    },
];

/// Dispatch `@when before_wp_load` commands: `wp server`,
/// `wp eval --skip-wordpress`, and `wp eval-file --skip-wordpress`.
pub(super) fn try_run_before_wp_load(
    path: &str,
    globals: &Globals,
    args: &[String],
    assoc: &Assoc,
) -> Option<Result<(), Halt>> {
    if path == "server" {
        return Some(run_server(globals, assoc));
    }
    let skip_wp = assoc
        .get("skip-wordpress")
        .is_some_and(|v| truthy(&arg_string(v)));
    if path == "eval" && skip_wp {
        return Some(run_eval(args));
    }
    if path == "eval-file" && skip_wp {
        return Some(run_eval_file(args));
    }
    None
}

fn server_unreachable(_: &mut Cli, _: &[String], _: &Assoc) -> Result<(), Halt> {
    unreachable!("wp server runs before_wp_load")
}

/// `Server_Command::__invoke`: launches `wprs serve` bound to `host:port`
/// serving `docroot` (defaulting to `--path` or current directory).
fn run_server(globals: &Globals, assoc: &Assoc) -> Result<(), Halt> {
    let host = assoc
        .get("host")
        .map(arg_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_string());
    let listen_host = if host == "localhost" {
        "127.0.0.1"
    } else {
        host.as_str()
    };
    let port = assoc
        .get("port")
        .map(arg_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "8080".to_string());
    let docroot = assoc
        .get("docroot")
        .map(arg_string)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| globals.path.clone())
        .unwrap_or_else(|| PathBuf::from("."));
    let exe = std::env::current_exe()
        .map_err(|e| error(&format!("Failed to locate wprs binary: {e}")))?;
    let mut cmd = ProcessCommand::new(exe);
    cmd.arg("serve")
        .arg("--listen")
        .arg(format!("{listen_host}:{port}"))
        .arg("--root")
        .arg(&docroot);
    if let Some(config) = &globals.config {
        cmd.arg("--config").arg(config);
    }
    let status = cmd
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| error(&format!("Failed to launch server: {e}")))?;
    let code = status.code().unwrap_or(1);
    if code == 0 { Ok(()) } else { Err(Halt(code)) }
}

fn run_eval(args: &[String]) -> Result<(), Halt> {
    let code = args.first().map(String::as_str).unwrap_or("");
    if code.trim().is_empty() {
        return Ok(());
    }
    Err(unsupported("executing PHP in `wp eval`"))
}

/// `Eval_Command::__invoke` after loading WordPress.
fn eval_cmd(_cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    run_eval(args)
}

/// `Shell_Command::__invoke`: empty stdin exits 0; non-empty PHP refuses.
fn shell_cmd(_cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let mut buf = String::new();
    let _ = std::io::stdin().read_to_string(&mut buf);
    if buf.trim().is_empty() {
        return Ok(());
    }
    Err(unsupported("evaluating PHP in `wp shell`"))
}

fn run_eval_file(args: &[String]) -> Result<(), Halt> {
    let file = args.first().map(String::as_str).unwrap_or("");
    if file != "-" && !Path::new(file).exists() {
        return Err(error(&format!("'{file}' does not exist.")));
    }
    Err(unsupported("executing PHP in `wp eval-file`"))
}

/// `EvalFile_Command::__invoke` after loading WordPress.
fn eval_file(_cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    run_eval_file(args)
}

/// `Import_Command::__invoke`: wprs compiles in no PHP plugins, so the
/// WordPress Importer plugin is not installed.
fn import_cmd(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    Err(cli.error(
        "WordPress Importer needs to be installed. Try 'wp plugin install wordpress-importer --activate'.",
    ))
}
