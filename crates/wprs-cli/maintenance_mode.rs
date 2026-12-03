//! `wp maintenance-mode` (wp-cli/maintenance-mode-command
//! MaintenanceModeCommand, WP-CLI 2.11.0) over WP_Upgrader::maintenance_mode
//! and the `ABSPATH/.maintenance` file. WP-CLI itself always runs under
//! maintenance mode (Runner filters `enable_maintenance_mode` to false).

use super::format::{arg_string, truthy};
use super::{Assoc, Cli, Command, Halt};
use std::path::PathBuf;
use wprs_options::transients::TransientContext;

const MINUTE_IN_SECONDS: i64 = 60;

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "maintenance-mode activate",
        alias: None,
        synopsis: "[--force]",
        params: &[],
        run: Some(activate),
    },
    Command {
        path: "maintenance-mode deactivate",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(deactivate),
    },
    Command {
        path: "maintenance-mode is-active",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(is_active),
    },
    Command {
        path: "maintenance-mode status",
        alias: None,
        synopsis: "",
        params: &[],
        run: Some(status),
    },
];

/// `trailingslashit( $wp_filesystem->abspath() ) . '.maintenance'`.
fn maintenance_file(cli: &Cli) -> PathBuf {
    cli.root.join(".maintenance")
}

fn now(cli: &mut Cli) -> Result<i64, Halt> {
    cli.ctx
        .unix_time()
        .map_err(|e| super::error(&format!("wprs: {e}")))
}

/// `preg_match( '/upgrading\s*=\s*(\d+)\s*;/i', $contents )`, then `(int)`.
fn upgrading_timestamp(contents: &[u8]) -> Option<i64> {
    const NAME: &[u8] = b"upgrading";
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c');
    for start in 0..contents.len() {
        let Some(head) = contents.get(start..start + NAME.len()) else {
            break;
        };
        if !head.eq_ignore_ascii_case(NAME) {
            continue;
        }
        let mut i = start + NAME.len();
        while contents.get(i).is_some_and(|&b| is_space(b)) {
            i += 1;
        }
        if contents.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while contents.get(i).is_some_and(|&b| is_space(b)) {
            i += 1;
        }
        let digits = i;
        while contents.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == digits {
            continue;
        }
        let number = &contents[digits..i];
        while contents.get(i).is_some_and(|&b| is_space(b)) {
            i += 1;
        }
        if contents.get(i) != Some(&b';') {
            continue;
        }
        // (int) of a numeric string saturates at PHP_INT_MAX.
        let value = number.iter().try_fold(0i64, |acc, &d| {
            acc.checked_mul(10)?.checked_add(i64::from(d - b'0'))
        });
        return Some(value.unwrap_or(i64::MAX));
    }
    None
}

/// MaintenanceModeCommand::get_maintenance_mode_status.
fn is_maintenance(cli: &mut Cli) -> Result<bool, Halt> {
    let file = maintenance_file(cli);
    if !file.exists() {
        return Ok(false);
    }
    let contents = std::fs::read(&file).unwrap_or_default();
    let upgrading = match upgrading_timestamp(&contents) {
        Some(upgrading) => upgrading,
        None => {
            cli.warning(
                "Unable to read the maintenance file timestamp, non-numeric value detected.",
            );
            0
        }
    };
    Ok(now(cli)?.saturating_sub(upgrading) < 10 * MINUTE_IN_SECONDS)
}

fn activate(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    super::init::schedule_temp_backup_cleanup(&mut cli.ctx)?;
    let force = assoc.get("force").is_some_and(|a| truthy(&arg_string(a)));
    if is_maintenance(cli)? && !force {
        return Err(cli.error("Maintenance mode already activated."));
    }
    // WP_Upgrader::maintenance_mode( true ), with WP_CLI\UpgraderSkin feedback.
    cli.log(b"Enabling Maintenance mode...");
    let file = maintenance_file(cli);
    let contents = format!("<?php $upgrading = {}; ?>", now(cli)?);
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::write(&file, contents);
    cli.success("Activated Maintenance mode.");
    Ok(())
}

fn deactivate(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    super::init::schedule_temp_backup_cleanup(&mut cli.ctx)?;
    if !is_maintenance(cli)? {
        return Err(cli.error("Maintenance mode already deactivated."));
    }
    // WP_Upgrader::maintenance_mode( false ).
    let file = maintenance_file(cli);
    if file.exists() {
        cli.log(b"Disabling Maintenance mode...");
        let _ = std::fs::remove_file(&file);
    }
    cli.success("Deactivated Maintenance mode.");
    Ok(())
}

fn status(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    super::init::schedule_temp_backup_cleanup(&mut cli.ctx)?;
    let status = if is_maintenance(cli)? {
        "active"
    } else {
        "not active"
    };
    cli.line(format!("Maintenance mode is {status}.").as_bytes());
    Ok(())
}

fn is_active(cli: &mut Cli, _args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    super::init::schedule_temp_backup_cleanup(&mut cli.ctx)?;
    if is_maintenance(cli)? {
        Ok(())
    } else {
        Err(Halt(1))
    }
}

#[cfg(test)]
mod tests {
    use super::upgrading_timestamp;

    #[test]
    fn reads_the_timestamp_like_the_command_regex() {
        assert_eq!(
            upgrading_timestamp(b"<?php $upgrading = 1700000000; ?>"),
            Some(1700000000)
        );
        assert_eq!(upgrading_timestamp(b"$UPGRADING=5 ;"), Some(5));
        assert_eq!(
            upgrading_timestamp(b"$upgrading = x; $upgrading=7;"),
            Some(7)
        );
        assert_eq!(upgrading_timestamp(b"$upgrading = 5"), None);
        assert_eq!(upgrading_timestamp(b""), None);
    }
}
