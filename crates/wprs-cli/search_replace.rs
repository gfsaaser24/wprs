//! `wp search-replace` (wp-cli/search-replace-command Search_Replace_Command
//! and WP_CLI\SearchReplacer, WP-CLI 2.11.0).
//!
//! Ported: plain string replacement over the site's tables (or `<table>...`
//! and `--all-tables-with-prefix`), the SQL `REPLACE()` path, the
//! serialization-safe PHP path (`--precise`, or any column holding
//! serialized rows), `--dry-run`, `--skip-tables`, `--skip-columns`,
//! `--include-columns`, `--[no-]recurse-objects`, `--verbose`, `--report`,
//! `--report-changed-only`, `--format=table|count`, `--regex` (`--regex-flags`,
//! `--regex-delimiter`, `--regex-limit`), `--log` (`--before_context`,
//! `--after_context`, `WP_CLI_SEARCH_REPLACE_LOG_PREFIXES`), and `--export`
//! (`--export_insert_size`).
//!
//! Refused explicitly:
//! `--all-tables` with a table outside the site prefix, serialized objects
//! of classes other than stdClass and WP_Error while recursing into objects, and
//! serialized data that wprs cannot round-trip byte for byte (custom
//! `C:`/`E:` payloads, references, trailing bytes after the value).

use super::format::{arg_string, show_table, truthy};
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::time::Instant;
use wprs_db::Field;
use wprs_php::{Key, PhpArray, Value};

pub(super) static COMMANDS: &[Command] = &[Command {
    path: "search-replace",
    alias: None,
    synopsis: "<old> <new> [<table>...] [--dry-run] [--network] [--all-tables-with-prefix] [--all-tables] [--export[=<file>]] [--export_insert_size=<rows>] [--skip-tables=<tables>] [--skip-columns=<columns>] [--include-columns=<columns>] [--precise] [--recurse-objects] [--verbose] [--regex] [--regex-flags=<regex-flags>] [--regex-delimiter=<regex-delimiter>] [--regex-limit=<regex-limit>] [--format=<format>] [--report] [--report-changed-only] [--log[=<file>]] [--before_context=<num>] [--after_context=<num>]",
    params: &[Param {
        name: "format",
        desc: "Render output in a particular format.",
        options: &["table", "count"],
        default: Some("table"),
    }],
    run: Some(search_replace),
}];

/// Utils\get_flag_value( $assoc_args, $name, $default ) as PHP truthiness.
fn flag(assoc: &Assoc, name: &str, default: bool) -> bool {
    assoc.get(name).map_or(default, |a| truthy(&arg_string(a)))
}

fn db_error(e: impl std::fmt::Display) -> Halt {
    super::error(&format!("wprs: the search-replace query failed: {e}"))
}

/// Search_Replace_Command::esc_sql_ident.
fn ident(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// `'…'` around wpdb::_real_escape.
fn quote(value: &[u8]) -> Result<String, Halt> {
    let escaped = wprs_db::esc_sql(value);
    let text = String::from_utf8(escaped)
        .map_err(|_| unsupported("search-replace SQL with non-UTF-8 values"))?;
    Ok(format!("'{text}'"))
}

/// Search_Replace_Command::esc_sql_value: integers stay unquoted.
fn sql_value(value: &[u8]) -> Result<String, Halt> {
    let digits = value
        .strip_prefix(b"+")
        .or_else(|| value.strip_prefix(b"-"));
    let body = digits.unwrap_or(value);
    if (1..=20).contains(&body.len()) && body.iter().all(u8::is_ascii_digit) {
        return Ok(String::from_utf8_lossy(value).into_owned());
    }
    quote(value)
}

/// `'%' . $wpdb->esc_like( $old ) . '%'` through prepare( '%s' ).
fn like_pattern(old: &[u8]) -> Result<String, Halt> {
    let mut pattern = b"%".to_vec();
    for &b in old {
        if matches!(b, b'_' | b'%' | b'\\') {
            pattern.push(b'\\');
        }
        pattern.push(b);
    }
    pattern.push(b'%');
    quote(&pattern)
}

/// PHP fnmatch() with no flags, for `*` and `?` patterns.
fn fnmatch(pattern: &[u8], subject: &[u8]) -> Result<bool, Halt> {
    if pattern.iter().any(|b| matches!(b, b'[' | b'\\')) {
        return Err(unsupported("fnmatch() bracket or escape patterns"));
    }
    fn go(p: &[u8], s: &[u8]) -> bool {
        match p.split_first() {
            None => s.is_empty(),
            Some((b'*', rest)) => (0..=s.len()).any(|i| go(rest, &s[i..])),
            Some((b'?', rest)) => !s.is_empty() && go(rest, &s[1..]),
            Some((c, rest)) => s.first() == Some(c) && go(rest, &s[1..]),
        }
    }
    Ok(go(pattern, subject))
}

/// PHP str_replace() for one search string.
fn str_replace(from: &[u8], to: &[u8], subject: &[u8]) -> Vec<u8> {
    if from.is_empty() {
        return subject.to_vec();
    }
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if subject[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

/// WP_CLI\SearchReplacer with optional PCRE `--regex` and `--log` support.
struct Replacer<'a> {
    from: &'a [u8],
    to: &'a [u8],
    recurse_objects: bool,
    regex_pattern: Option<&'a [u8]>,
    regex_limit: Option<usize>,
    logging: bool,
    log_data: RefCell<Vec<Vec<u8>>>,
}

impl Replacer<'_> {
    /// `@unserialize( $data )`: None where PHP returns false. Data wprs
    /// cannot read or re-serialize exactly is refused, never rewritten.
    fn unserialize(bytes: &[u8]) -> Result<Option<Value>, Halt> {
        match wprs_php::php_unserialize(bytes) {
            Ok(Value::Bool(false)) => Ok(None),
            Ok(value) => {
                let again = wprs_php::php_serialize(&value).ok();
                if again.as_deref() != Some(bytes) {
                    return Err(unsupported(
                        "search-replace of serialized data that does not re-serialize to the same bytes",
                    ));
                }
                Ok(Some(value))
            }
            Err(e) => {
                let message = e.to_string();
                let custom = bytes.len() > 2
                    && matches!(bytes[0], b'C' | b'E')
                    && bytes[1] == b':'
                    && bytes[2].is_ascii_digit();
                if message.contains("trailing bytes")
                    || message.contains("cyclic")
                    || (message.contains("unsupported serialized tag")
                        && (custom || wprs_php::is_serialized(bytes, false)))
                {
                    return Err(unsupported(
                        "search-replace of serialized data wprs cannot unserialize",
                    ));
                }
                Ok(None)
            }
        }
    }

    /// SearchReplacer::run_recursively.
    fn run(&self, mut data: Value, serialised: bool) -> Result<Value, Halt> {
        let unserialized = match &data {
            Value::String(bytes) => Self::unserialize(bytes)?,
            _ => None,
        };
        if let Some(value) = unserialized {
            data = self.run(value, true)?;
        } else {
            match &mut data {
                // A stored object (wprs_php::encode_stored's class map).
                Value::Array(array) if stored_object(array).is_some() => {
                    if self.recurse_objects {
                        let class = stored_object(array).unwrap_or_default();
                        if !supports_object(&class) {
                            return Err(unsupported(format_args!(
                                "search-replace inside serialized {} objects",
                                String::from_utf8_lossy(&class)
                            )));
                        }
                        let key = Key::String(b"__php_properties".to_vec());
                        if let Some(Value::Array(properties)) = array.get_mut(&key) {
                            self.run_values(properties, Some(&class))?;
                        }
                    }
                }
                Value::Array(array) => self.run_values(array, None)?,
                Value::Object { class, properties } if self.recurse_objects => {
                    if !supports_object(class.as_bytes()) {
                        return Err(unsupported(format_args!(
                            "search-replace inside serialized {class} objects"
                        )));
                    }
                    self.run_values(properties, Some(class.as_bytes()))?;
                }
                Value::String(bytes) => {
                    let old_data = if self.logging {
                        Some(bytes.clone())
                    } else {
                        None
                    };
                    if let Some(pattern) = self.regex_pattern {
                        if let Ok((replaced, _)) =
                            wprs_php::pcre::preg_replace(pattern, self.to, bytes, self.regex_limit)
                        {
                            *bytes = replaced;
                        }
                    } else {
                        *bytes = str_replace(self.from, self.to, bytes);
                    }
                    if let Some(orig) = old_data
                        && orig != *bytes
                    {
                        self.log_data.borrow_mut().push(orig);
                    }
                }
                _ => {}
            }
        }
        if serialised {
            let bytes = wprs_php::php_serialize(&data)
                .map_err(|e| unsupported(format_args!("serialize() here ({e})")))?;
            return Ok(Value::String(bytes));
        }
        Ok(data)
    }

    /// The array loop, or `foreach ( $object as $key => $value )`, which
    /// sees only public (unmangled) properties.
    fn run_values(&self, array: &mut PhpArray, object_class: Option<&[u8]>) -> Result<(), Halt> {
        let keys: Vec<Key> = array.iter().map(|(k, _)| k.clone()).collect();
        for key in keys {
            if let (Some(class), Key::String(name)) = (object_class, &key)
                && (name.first() == Some(&0)
                    // Older pattern-directory caches stored this protected property without mangling.
                    || (class.eq_ignore_ascii_case(b"WP_Error") && name == b"additional_data"))
            {
                continue;
            }
            if let Some(slot) = array.get_mut(&key) {
                let value = std::mem::replace(slot, Value::Null);
                *slot = self.run(value, false)?;
            }
        }
        Ok(())
    }
}

enum StreamTarget {
    Stdout,
    File(File),
}

impl StreamTarget {
    fn write_bytes(&mut self, bytes: &[u8]) {
        match self {
            Self::Stdout => {
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(bytes);
                let _ = out.flush();
            }
            Self::File(f) => {
                let _ = f.write_all(bytes);
            }
        }
    }
}

struct ExportConfig {
    target: RefCell<StreamTarget>,
    path: Option<String>,
    insert_size: usize,
}

impl ExportConfig {
    fn is_stdout(&self) -> bool {
        self.path.is_none()
    }

    fn write_bytes(&self, bytes: &[u8]) {
        self.target.borrow_mut().write_bytes(bytes);
    }
}

struct LogConfig {
    target: RefCell<StreamTarget>,
    before_context: usize,
    after_context: usize,
    prefixes: (String, String),
}

impl LogConfig {
    fn write_bytes(&self, bytes: &[u8]) {
        self.target.borrow_mut().write_bytes(bytes);
    }
}

fn supports_object(class: &[u8]) -> bool {
    class.eq_ignore_ascii_case(b"stdClass") || class.eq_ignore_ascii_case(b"WP_Error")
}

struct Run<'a> {
    old: &'a [u8],
    new: &'a [u8],
    dry_run: bool,
    verbose: bool,
    format: String,
    recurse_objects: bool,
    regex_pattern: Option<Vec<u8>>,
    regex_limit: Option<usize>,
    log: Option<LogConfig>,
    export: Option<ExportConfig>,
    started: Instant,
}

fn safe_substr_tail(bytes: &[u8], chars: usize) -> Vec<u8> {
    if chars == 0 || bytes.is_empty() {
        return Vec::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        let count = s.chars().count();
        if count <= chars {
            return bytes.to_vec();
        }
        let start = s
            .char_indices()
            .nth(count - chars)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        return bytes[start..].to_vec();
    }
    let start = bytes.len().saturating_sub(chars);
    bytes[start..].to_vec()
}

fn safe_substr_head(bytes: &[u8], chars: usize) -> Vec<u8> {
    if chars == 0 || bytes.is_empty() {
        return Vec::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        let end = s
            .char_indices()
            .nth(chars)
            .map(|(idx, _)| idx)
            .unwrap_or(bytes.len());
        return bytes[..end].to_vec();
    }
    let end = bytes.len().min(chars);
    bytes[..end].to_vec()
}

fn log_bits(run: &Run, log: &LogConfig, old_data: &[u8]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut old_matches: Vec<(Vec<u8>, usize)> = Vec::new();
    let mut new_matches: Vec<(Vec<u8>, usize)> = Vec::new();
    let new_data: Vec<u8>;

    if let Some(pattern) = run.regex_pattern.as_deref() {
        let mut diff: isize = 0;
        let replaced = wprs_php::pcre::preg_replace_callback(
            pattern,
            old_data,
            run.regex_limit,
            |subject, groups, out| {
                let (start, end) = groups[0].unwrap_or((0, 0));
                let old_m = subject[start..end].to_vec();
                let before_len = out.len();
                expand_regex_replacement(run.new, subject, groups, out);
                let new_m = out[before_len..].to_vec();
                let new_off = (start as isize + diff) as usize;
                diff += new_m.len() as isize - old_m.len() as isize;
                old_matches.push((old_m, start));
                new_matches.push((new_m, new_off));
            },
        );
        new_data = match replaced {
            Ok((d, _)) => d,
            Err(_) => return (Vec::new(), Vec::new()),
        };
    } else {
        if run.old.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let mut out = Vec::with_capacity(old_data.len());
        let mut i = 0;
        let mut diff: isize = 0;
        while i < old_data.len() {
            if old_data[i..].starts_with(run.old) {
                let new_off = (i as isize + diff) as usize;
                old_matches.push((run.old.to_vec(), i));
                new_matches.push((run.new.to_vec(), new_off));
                diff += run.new.len() as isize - run.old.len() as isize;
                out.extend_from_slice(run.new);
                i += run.old.len();
            } else {
                out.push(old_data[i]);
                i += 1;
            }
        }
        new_data = out;
    }

    let match_cnt = old_matches.len();
    if match_cnt == 0 {
        return (Vec::new(), Vec::new());
    }
    let mut old_bits: Vec<Vec<u8>> = Vec::new();
    let mut new_bits: Vec<Vec<u8>> = Vec::new();
    let mut append_next = false;
    let mut last_old_offset = 0usize;
    let mut last_new_offset = 0usize;

    for i in 0..match_cnt {
        let (old_match, old_offset) = &old_matches[i];
        let (new_match, new_offset) = &new_matches[i];
        let old_offset = *old_offset;
        let new_offset = *new_offset;

        let mut old_before = Vec::new();
        let mut new_before = Vec::new();
        let mut old_after = Vec::new();
        let mut new_after = Vec::new();
        let mut after_shortened = false;

        if log.before_context > 0 && old_offset > 0 && !append_next {
            old_before =
                safe_substr_tail(&old_data[last_old_offset..old_offset], log.before_context);
            new_before =
                safe_substr_tail(&new_data[last_new_offset..new_offset], log.before_context);
        }
        if log.after_context > 0 {
            let old_end = old_offset + old_match.len();
            let new_end = new_offset + new_match.len();
            old_after = safe_substr_head(&old_data[old_end..], log.after_context);
            new_after = safe_substr_head(&new_data[new_end..], log.after_context);
            if i + 1 < match_cnt && old_end + old_after.len() > old_matches[i + 1].1 {
                let old_cut = old_matches[i + 1].1.saturating_sub(old_end);
                let new_cut = new_matches[i + 1].1.saturating_sub(new_end);
                old_after.truncate(old_cut);
                new_after.truncate(new_cut);
                after_shortened = true;
            }
        }

        if append_next {
            if let Some(last) = old_bits.last_mut() {
                last.extend_from_slice(old_match);
                last.extend_from_slice(&old_after);
            }
            if let Some(last) = new_bits.last_mut() {
                last.extend_from_slice(new_match);
                last.extend_from_slice(&new_after);
            }
        } else {
            let mut ob = old_before;
            ob.extend_from_slice(old_match);
            ob.extend_from_slice(&old_after);
            old_bits.push(ob);

            let mut nb = new_before;
            nb.extend_from_slice(new_match);
            nb.extend_from_slice(&new_after);
            new_bits.push(nb);
        }
        append_next = after_shortened;
        last_old_offset = old_offset;
        last_new_offset = new_offset;
    }

    (old_bits, new_bits)
}

/// Expand PHP preg_replace backreferences (`\0`..`\99`, `$0`..`$99`, `${0}`..`${99}`, `\\`).
fn expand_regex_replacement(
    replacement: &[u8],
    subject: &[u8],
    groups: &[Option<(usize, usize)>],
    out: &mut Vec<u8>,
) {
    let mut i = 0;
    while i < replacement.len() {
        let c = replacement[i];
        if (c == b'\\' || c == b'$') && i + 1 < replacement.len() {
            let next = replacement[i + 1];
            let braced = c == b'$' && next == b'{';
            let start = i + 1 + usize::from(braced);
            let mut j = start;
            while j < replacement.len() && j < start + 2 && replacement[j].is_ascii_digit() {
                j += 1;
            }
            if j > start && (!braced || replacement.get(j) == Some(&b'}')) {
                let n: usize = std::str::from_utf8(&replacement[start..j])
                    .unwrap_or("0")
                    .parse()
                    .unwrap_or(0);
                if let Some(Some((s, e))) = groups.get(n) {
                    out.extend_from_slice(&subject[*s..*e]);
                }
                i = j + usize::from(braced);
                continue;
            }
            if c == b'\\' && next == b'\\' {
                out.push(b'\\');
                i += 2;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
}

fn flatten_log_bits(bits: &[Vec<u8>]) -> Vec<u8> {
    let mut joined = Vec::new();
    for (idx, bit) in bits.iter().enumerate() {
        if idx > 0 {
            joined.extend_from_slice(b" [...] ");
        }
        let mut i = 0;
        while i < bit.len() {
            if bit[i] == b'\r' && bit.get(i + 1) == Some(&b'\n') {
                joined.push(b' ');
                i += 2;
            } else if bit[i] == b'\n' {
                joined.push(b' ');
                i += 1;
            } else {
                joined.push(bit[i]);
                i += 1;
            }
        }
    }
    joined
}

fn log_write(
    log: &LogConfig,
    table: &str,
    col: &str,
    keys_joined: Option<&str>,
    old_bits: &[Vec<u8>],
    new_bits: &[Vec<u8>],
) {
    let id_log = match keys_joined {
        Some(k) if !k.is_empty() => format!(":{k}"),
        _ => String::new(),
    };
    let mut out = Vec::new();
    out.extend_from_slice(format!("{table}.{col}{id_log}\n").as_bytes());
    if !log.prefixes.0.is_empty() {
        out.extend_from_slice(log.prefixes.0.as_bytes());
    }
    out.extend_from_slice(&flatten_log_bits(old_bits));
    out.push(b'\n');
    if !log.prefixes.1.is_empty() {
        out.extend_from_slice(log.prefixes.1.as_bytes());
    }
    out.extend_from_slice(&flatten_log_bits(new_bits));
    out.push(b'\n');
    log.write_bytes(&out);
}

fn log_php_diff(
    run: &Run,
    log: &LogConfig,
    table: &str,
    col: &str,
    keys: &[(String, Option<Vec<u8>>)],
    log_data: &[Vec<u8>],
) {
    let mut all_old = Vec::new();
    let mut all_new = Vec::new();
    for data in log_data {
        let (ob, nb) = log_bits(run, log, data);
        all_old.extend(ob);
        all_new.extend(nb);
    }
    if !all_old.is_empty() {
        let keys_joined: Vec<String> = keys
            .iter()
            .map(|(_, v)| String::from_utf8_lossy(v.as_deref().unwrap_or_default()).into_owned())
            .collect();
        let joined = keys_joined.join(",");
        log_write(
            log,
            table,
            col,
            if keys.is_empty() { None } else { Some(&joined) },
            &all_old,
            &all_new,
        );
    }
}

fn log_sql_diff(
    cli: &mut Cli,
    run: &Run,
    log: &LogConfig,
    primary_keys: &[String],
    table: &str,
    col: &str,
) -> Result<i64, Halt> {
    let (table_sql, col_sql) = (ident(table), ident(col));
    let pk_select = if primary_keys.is_empty() {
        String::new()
    } else if primary_keys.len() == 1 {
        format!("{} AS __wprs_pk, ", ident(&primary_keys[0]))
    } else {
        let parts: Vec<String> = primary_keys.iter().map(|k| ident(k)).collect();
        format!("CONCAT_WS(',', {}) AS __wprs_pk, ", parts.join(", "))
    };
    let sql = format!(
        "SELECT {pk_select}{col_sql} AS __wprs_val FROM {table_sql} WHERE {col_sql} LIKE BINARY {};",
        like_pattern(run.old)?
    );
    let matched = rows(cli, &sql)?;
    for row in &matched {
        let pk_str = if primary_keys.is_empty() {
            None
        } else {
            Some(String::from_utf8_lossy(cell(row, "__wprs_pk")).into_owned())
        };
        let data = cell(row, "__wprs_val");
        let (old_bits, new_bits) = log_bits(run, log, data);
        if !old_bits.is_empty() {
            log_write(log, table, col, pk_str.as_deref(), &old_bits, &new_bits);
        }
    }
    Ok(matched.len() as i64)
}

fn write_sql_row_fields(
    export: &ExportConfig,
    table: &str,
    all_columns: &[String],
    rows_out: &[Vec<Option<Vec<u8>>>],
) -> Result<(), Halt> {
    if rows_out.is_empty() {
        return Ok(());
    }
    let table_sql = ident(table);
    let cols_sql: Vec<String> = all_columns.iter().map(|c| ident(c)).collect();
    let insert = format!(
        "INSERT INTO {table_sql} ({}) VALUES \n",
        cols_sql.join(", ")
    );
    let count = rows_out.len();
    let insert_size = export.insert_size.max(1);
    let mut sql = insert.clone();
    for (idx_zero, row_fields) in rows_out.iter().enumerate() {
        let index = idx_zero + 1;
        let mut subs = Vec::with_capacity(row_fields.len());
        for field_value in row_fields {
            match field_value {
                None => subs.push("NULL".to_string()),
                Some(bytes) => subs.push(quote(bytes)?),
            }
        }
        sql.push('(');
        sql.push_str(&subs.join(", "));
        sql.push(')');
        if index % insert_size == 0 || index == count {
            sql.push_str(";\n");
            export.write_bytes(sql.as_bytes());
            if count > index {
                sql = insert.clone();
            }
        } else {
            sql.push_str(",\n");
        }
    }
    Ok(())
}

/// Search_Replace_Command::php_export_table.
fn php_export_table(
    cli: &mut Cli,
    run: &Run,
    export: &ExportConfig,
    table: &str,
    skip_columns: &[String],
    report_on: bool,
    report_changed_only: bool,
) -> Result<(Vec<[Value; 4]>, i64), Halt> {
    let (primary_keys, _text_columns, all_columns) = get_columns(cli, table);
    let table_sql = ident(table);
    export.write_bytes(format!("\nDROP TABLE IF EXISTS {table_sql};\n").as_bytes());
    let create_rows = rows(cli, &format!("SHOW CREATE TABLE {table_sql}"))?;
    if let Some(first) = create_rows.first()
        && let Some((_, Some(ddl))) = first.get(1)
    {
        export.write_bytes(ddl);
        export.write_bytes(b";\n");
    }

    let replacer = Replacer {
        from: run.old,
        to: run.new,
        recurse_objects: run.recurse_objects,
        regex_pattern: run.regex_pattern.as_deref(),
        regex_limit: run.regex_limit,
        logging: false,
        log_data: RefCell::new(Vec::new()),
    };
    let mut col_counts: Vec<i64> = vec![0; all_columns.len()];
    if run.verbose && run.format == "table" {
        cli.log(format!("Checking: {table}").as_bytes());
    }
    let cols_select: Vec<String> = all_columns.iter().map(|c| ident(c)).collect();
    let db_rows = rows(
        cli,
        &format!("SELECT {} FROM {table_sql}", cols_select.join(", ")),
    )?;
    let mut exported_rows: Vec<Vec<Option<Vec<u8>>>> = Vec::with_capacity(db_rows.len());
    for db_row in &db_rows {
        let mut row_fields: Vec<Option<Vec<u8>>> = Vec::with_capacity(all_columns.len());
        for (ci, col) in all_columns.iter().enumerate() {
            let raw = db_row
                .iter()
                .find(|(n, _)| n == col)
                .and_then(|(_, v)| v.clone());
            let out_val = match raw {
                Some(bytes)
                    if !bytes.is_empty()
                        && !primary_keys.contains(col)
                        && !skip_columns.contains(col) =>
                {
                    if is_stored(cli, table, col) {
                        let decoded = wprs_php::decode_stored(&bytes);
                        let replaced = replacer.run(decoded.clone(), false)?;
                        if replaced != decoded {
                            col_counts[ci] += 1;
                            let encoded = wprs_php::encode_stored(&replaced).map_err(|e| {
                                unsupported(format_args!("storing this value ({e})"))
                            })?;
                            Some(encoded)
                        } else {
                            Some(bytes)
                        }
                    } else {
                        match replacer.run(Value::String(bytes.clone()), false)? {
                            Value::String(replaced) if replaced != bytes => {
                                col_counts[ci] += 1;
                                Some(replaced)
                            }
                            _ => Some(bytes),
                        }
                    }
                }
                other => other,
            };
            row_fields.push(out_val);
        }
        exported_rows.push(row_fields);
    }
    write_sql_row_fields(export, table, &all_columns, &exported_rows)?;

    let mut table_report: Vec<[Value; 4]> = Vec::new();
    let mut total_rows: i64 = 0;
    let mut total_cols: i64 = 0;
    for (ci, col) in all_columns.iter().enumerate() {
        let col_count = col_counts[ci];
        if report_on && (col_count != 0 || !report_changed_only) {
            table_report.push([
                Value::String(table.as_bytes().to_vec()),
                Value::String(col.as_bytes().to_vec()),
                Value::Int(col_count),
                Value::String(b"PHP".to_vec()),
            ]);
        }
        if col_count != 0 {
            total_cols += 1;
            total_rows += col_count;
        }
    }
    if run.verbose && run.format == "table" {
        let time = seconds(run.started);
        cli.log(
            format!(
                "{total_cols} columns and {total_rows} total rows affected using PHP (in {time}s)."
            )
            .as_bytes(),
        );
    }
    Ok((table_report, total_rows))
}

fn format_preg_error(err: &wprs_php::pcre::PcreError) -> String {
    match err {
        wprs_php::pcre::PcreError::Pattern(msg) => {
            if let Some(rest) = msg.strip_prefix("PCRE2: error compiling pattern at offset ")
                && let Some((offset, detail)) = rest.split_once(": ")
            {
                return format!("preg_match(): Compilation failed: {detail} at offset {offset}.");
            }
            if let Some(m) = msg.strip_prefix("unsupported modifier ") {
                return format!("preg_match(): Unknown modifier '{m}'.");
            }
            format!("preg_match(): {msg}.")
        }
        wprs_php::pcre::PcreError::Match(msg) => format!("preg_match(): {msg}."),
    }
}

/// The table's name without the site prefix, for wpdb::update.
fn short_name<'a>(cli: &Cli, table: &'a str) -> Result<&'a str, Halt> {
    table
        .strip_prefix(cli.ctx.database.prefix())
        .ok_or_else(|| unsupported(format_args!("search-replace in table '{table}'")))
}

/// One wpdb result row: column names and nullable text.
type Row = Vec<(String, Option<Vec<u8>>)>;

fn rows(cli: &mut Cli, sql: &str) -> Result<Vec<Row>, Halt> {
    let database = cli.ctx.database.clone();
    database
        .query_rows(&mut cli.ctx.connection, sql)
        .map_err(db_error)
}

fn column(cli: &mut Cli, sql: &str) -> Result<Vec<Vec<u8>>, Halt> {
    let database = cli.ctx.database.clone();
    database
        .query_column(&mut cli.ctx.connection, sql)
        .map_err(db_error)
}

fn cell<'a>(row: &'a [(String, Option<Vec<u8>>)], name: &str) -> &'a [u8] {
    row.iter()
        .find(|(n, _)| n == name)
        .and_then(|(_, v)| v.as_deref())
        .unwrap_or_default()
}

/// Search_Replace_Command::get_columns.
fn get_columns(cli: &mut Cli, table: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut primary, mut text, mut all) = (Vec::new(), Vec::new(), Vec::new());
    // $wpdb->suppress_errors(): a missing table describes as nothing.
    let described = rows(cli, &format!("DESCRIBE {}", ident(table))).unwrap_or_default();
    for row in &described {
        let field = String::from_utf8_lossy(cell(row, "Field")).into_owned();
        if cell(row, "Key") == b"PRI" {
            primary.push(field.clone());
        }
        let kind = String::from_utf8_lossy(cell(row, "Type")).to_ascii_lowercase();
        if kind.contains("text") || kind.contains("varchar") {
            text.push(field.clone());
        }
        all.push(field);
    }
    (primary, text, all)
}

/// PHP's round( $seconds, 3 ) echoed as a float.
fn seconds(started: Instant) -> String {
    let rounded = (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0;
    format!("{rounded}")
}

/// Search_Replace_Command::sql_handle_col.
fn sql_handle_col(
    cli: &mut Cli,
    run: &Run,
    primary_keys: &[String],
    table: &str,
    col: &str,
) -> Result<i64, Halt> {
    let (table_sql, col_sql) = (ident(table), ident(col));
    let count = if run.dry_run {
        if let Some(log) = &run.log {
            log_sql_diff(cli, run, log, primary_keys, table, col)?
        } else {
            let sql = format!(
                "SELECT COUNT({col_sql}) FROM {table_sql} WHERE {col_sql} LIKE BINARY {};",
                like_pattern(run.old)?
            );
            let value = column(cli, &sql)?.into_iter().next().unwrap_or_default();
            Value::String(value).to_int()
        }
    } else {
        if let Some(log) = &run.log {
            let _ = log_sql_diff(cli, run, log, primary_keys, table, col)?;
        }
        let sql = format!(
            "UPDATE {table_sql} SET {col_sql} = REPLACE({col_sql}, {}, {});",
            quote(run.old)?,
            quote(run.new)?
        );
        let database = cli.ctx.database.clone();
        database
            .execute(&mut cli.ctx.connection, &sql)
            .map_err(db_error)? as i64
    };
    if run.verbose && run.format == "table" {
        let time = seconds(run.started);
        cli.log(format!("{count} rows affected using SQL (in {time}s).").as_bytes());
    }
    Ok(count)
}

/// Columns wprs writes through maybe_serialize(): structured values are
/// stored as JSON there (SPEC 5.3), not PHP serialization.
fn is_stored(cli: &Cli, table: &str, col: &str) -> bool {
    match table.strip_prefix(cli.ctx.database.prefix()) {
        Some("options") => col == "option_value",
        Some("postmeta" | "commentmeta" | "termmeta" | "usermeta") => col == "meta_value",
        _ => false,
    }
}

/// The class of a stored object map (`{"__php_class", "__php_properties"}`).
fn stored_object(array: &PhpArray) -> Option<Vec<u8>> {
    let mut keys = array.iter().map(|(k, _)| k);
    let (Some(Key::String(a)), Some(Key::String(b)), None) =
        (keys.next(), keys.next(), keys.next())
    else {
        return None;
    };
    if a != b"__php_class" || b != b"__php_properties" {
        return None;
    }
    match array.get(&Key::String(b"__php_class".to_vec())) {
        Some(Value::String(class)) => Some(class.clone()),
        _ => None,
    }
}

/// `SELECT * FROM $table WHERE $col REGEXP '^[aiO]:[1-9]' LIMIT 1` as it
/// would match the PHP-serialized form of the column's values.
fn has_serialized_rows(cli: &mut Cli, table: &str, col: &str) -> Result<bool, Halt> {
    let (table_sql, col_sql) = (ident(table), ident(col));
    if !is_stored(cli, table, col) {
        let sql =
            format!("SELECT * FROM {table_sql} WHERE {col_sql} REGEXP '^[aiO]:[1-9]' LIMIT 1");
        return Ok(!rows(cli, &sql)?.is_empty());
    }
    let sql = format!(
        "SELECT {col_sql} FROM {table_sql} WHERE LEFT({col_sql}, 1) IN ('[', '{{') OR {col_sql} REGEXP '^[aiO]:[1-9]'"
    );
    for value in column(cli, &sql)? {
        let matched = match wprs_php::decode_stored(&value) {
            // a:N:{…} with N > 0, or O:N:"class"…
            Value::Array(array) => !array.is_empty(),
            Value::Object { .. } => true,
            // A JSON-quoted string is s:…; a string maybe_serialize() would
            // serialize again is s:… as well.
            Value::String(_) if matches!(value.first(), Some(b'"' | b'[' | b'{')) => false,
            Value::String(_) => !wprs_php::is_serialized(&value, false),
            _ => false,
        };
        if matched {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Search_Replace_Command::php_handle_col.
fn php_handle_col(
    cli: &mut Cli,
    run: &Run,
    primary_keys: &[String],
    table: &str,
    col: &str,
    label: &str,
) -> Result<i64, Halt> {
    let stored = is_stored(cli, table, col);
    let replacer = Replacer {
        from: run.old,
        to: run.new,
        recurse_objects: run.recurse_objects,
        regex_pattern: run.regex_pattern.as_deref(),
        regex_limit: run.regex_limit,
        logging: run.log.is_some(),
        log_data: RefCell::new(Vec::new()),
    };
    let (table_sql, col_sql) = (ident(table), ident(col));
    let base_key_condition = if run.regex_pattern.is_some() {
        None
    } else {
        let mut cond = format!("{col_sql} LIKE BINARY {}", like_pattern(run.old)?);
        if stored {
            // JSON escapes strings, so every structured row is a candidate.
            cond = format!("( {cond} OR LEFT({col_sql}, 1) IN ('[', '{{', '\"') )");
        }
        Some(cond)
    };
    let mut where_key = match &base_key_condition {
        Some(cond) => format!("WHERE {cond}"),
        None => String::new(),
    };
    let keys_sql: Vec<String> = primary_keys.iter().map(|k| ident(k)).collect();
    let primary_keys_sql = keys_sql.join(",");
    let order_by: Vec<String> = keys_sql.iter().map(|k| format!("{k} ASC")).collect();
    let order_by_sql = format!("ORDER BY {}", order_by.join(","));
    let mut count = 0;
    loop {
        let chunk = rows(
            cli,
            &format!(
                "SELECT {primary_keys_sql} FROM {table_sql} {where_key} {order_by_sql} LIMIT 1000"
            ),
        )?;
        let Some(last_row) = chunk.last().cloned() else {
            break;
        };
        for keys in &chunk {
            let mut where_sql = Vec::new();
            for (k, v) in keys {
                let v = v.as_deref().unwrap_or_default();
                where_sql.push(format!("{} = {}", ident(k), sql_value(v)?));
            }
            let where_sql = where_sql.join(" AND ");
            let col_value = column(
                cli,
                &format!("SELECT {col_sql} FROM {table_sql} WHERE {where_sql}"),
            )?
            .into_iter()
            .next()
            .unwrap_or_default();
            if col_value.is_empty() {
                continue;
            }
            replacer.log_data.borrow_mut().clear();
            let value = if stored {
                // maybe_unserialize() and maybe_serialize() in wprs storage
                // (SPEC 5.3): the decoded value is what PHP unserializes.
                let decoded = wprs_php::decode_stored(&col_value);
                let replaced = replacer.run(decoded.clone(), false)?;
                if replaced == decoded {
                    continue;
                }
                wprs_php::encode_stored(&replaced)
                    .map_err(|e| unsupported(format_args!("storing this value ({e})")))?
            } else {
                match replacer.run(Value::String(col_value.clone()), false)? {
                    Value::String(value) if value != col_value => value,
                    // Unchanged, or gettype( $value ) !== gettype( $col_value ).
                    _ => continue,
                }
            };
            if let Some(log) = &run.log {
                let logged = replacer.log_data.borrow();
                log_php_diff(run, log, table, col, keys, &logged);
            }
            count += 1;
            if !run.dry_run {
                let short = short_name(cli, table)?;
                let conditions: Vec<(&str, Field)> = keys
                    .iter()
                    .map(|(k, v)| (k.as_str(), Field::text(v.as_deref().unwrap_or_default())))
                    .collect();
                let database = cli.ctx.database.clone();
                database
                    .update_rows(
                        &mut cli.ctx.connection,
                        short,
                        &[(col, Field::Text(value))],
                        &conditions,
                    )
                    .map_err(db_error)?;
            }
        }

        // ( X = lastX AND Y > lastY ) OR ( X > lastX ) for the next chunk.
        let mut next_key_conditions = Vec::new();
        for last_key_index in (0..primary_keys.len()).rev() {
            let mut sub = Vec::new();
            for (i, key) in primary_keys.iter().enumerate().take(last_key_index + 1) {
                let v = cell(&last_row, key);
                let op = if i < last_key_index { "=" } else { ">" };
                sub.push(format!("{} {op} {}", ident(key), sql_value(v)?));
            }
            next_key_conditions.push(format!("( {} )", sub.join(" AND ")));
        }
        where_key = match &base_key_condition {
            Some(cond) => format!("WHERE {cond} AND ( {} )", next_key_conditions.join(" OR ")),
            None => format!("WHERE ( {} )", next_key_conditions.join(" OR ")),
        };
    }
    if run.verbose && run.format == "table" {
        let time = seconds(run.started);
        cli.log(format!("{count} rows affected using {label} (in {time}s).").as_bytes());
    }
    Ok(count)
}

/// Utils\wp_get_table_names() for a single site.
pub(super) fn table_names(
    cli: &mut Cli,
    args: &[String],
    assoc: &Assoc,
) -> Result<Vec<String>, Halt> {
    let prefix = cli.ctx.database.prefix().to_string();
    let all = column(cli, "SHOW TABLES")?;
    let all: Vec<String> = all
        .into_iter()
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .collect();
    let tables: Vec<String> = if flag(assoc, "all-tables", false) {
        all
    } else if flag(assoc, "all-tables-with-prefix", false) {
        // SHOW TABLES LIKE 'prefix%': LIKE is case-insensitive here.
        let wanted = prefix.to_ascii_lowercase();
        all.into_iter()
            .filter(|t| t.to_ascii_lowercase().starts_with(&wanted))
            .collect()
    } else {
        // $wpdb->tables( $scope ) on a single site, without sitecategories.
        const GLOBAL: &[&str] = &["users", "usermeta"];
        const BLOG: &[&str] = &[
            "posts",
            "comments",
            "links",
            "options",
            "postmeta",
            "terms",
            "term_taxonomy",
            "term_relationships",
            "termmeta",
            "commentmeta",
        ];
        const MS_GLOBAL: &[&str] = &[
            "blogs",
            "blogmeta",
            "signups",
            "site",
            "sitemeta",
            "registration_log",
        ];
        const OLD: &[&str] = &["categories", "post2cat", "link2cat"];
        // get_flag_value( $assoc_args, 'scope', 'all' ); `--scope` alone is
        // true, which `switch` matches against 'all' first.
        let scope = match assoc.get("scope") {
            None | Some(super::Arg::Bool(true)) => "all".to_string(),
            Some(arg) => arg_string(arg),
        };
        let names: Vec<&str> = match scope.as_str() {
            "all" => GLOBAL.iter().chain(BLOG).copied().collect(),
            "blog" => BLOG.to_vec(),
            "global" => GLOBAL.to_vec(),
            "ms_global" => MS_GLOBAL.to_vec(),
            "old" => OLD.to_vec(),
            _ => Vec::new(),
        };
        let wp: Vec<String> = names.iter().map(|t| format!("{prefix}{t}")).collect();
        all.into_iter()
            .filter(|t| wp.iter().any(|w| w.eq_ignore_ascii_case(t)))
            .collect()
    };
    if args.is_empty() {
        return Ok(tables);
    }
    let mut args_tables: Vec<String> = Vec::new();
    for arg in args {
        if arg.contains('*') || arg.contains('?') {
            for table in &tables {
                if fnmatch(arg.as_bytes(), table.as_bytes())? && !args_tables.contains(table) {
                    args_tables.push(table.clone());
                }
            }
        } else if !args_tables.contains(arg) {
            args_tables.push(arg.clone());
        }
    }
    let tables: Vec<String> = tables
        .into_iter()
        .filter(|t| args_tables.contains(t))
        .collect();
    if tables.is_empty() {
        return Err(super::error(&format!(
            "Couldn't find any tables matching: {}",
            args.join(" ")
        )));
    }
    Ok(tables)
}

/// Search_Replace_Command::__invoke.
fn search_replace(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let (old, new) = (args[0].as_bytes(), args[1].as_bytes());
    let dry_run = flag(assoc, "dry-run", false);
    let mut php_only = flag(assoc, "precise", false);
    let recurse_objects = flag(assoc, "recurse-objects", true);
    let mut verbose = flag(assoc, "verbose", false);
    let format = assoc.get("format").map(arg_string).unwrap_or_default();
    let regex = flag(assoc, "regex", false);

    let mut regex_limit: Option<usize> = None;
    if let Some(limit) = assoc.get("regex-limit") {
        let limit = arg_string(limit);
        let shape =
            limit == "-1" || (!limit.is_empty() && limit.bytes().all(|b| b.is_ascii_digit()));
        let parsed = Value::String(limit.clone().into_bytes()).to_int();
        if !shape || parsed == 0 {
            return Err(cli.error("`--regex-limit` expects a non-zero positive integer or -1."));
        }
        if parsed > 0 {
            regex_limit = Some(parsed as usize);
        }
    }
    let regex_pattern = if regex {
        let regex_flags = assoc
            .get("regex-flags")
            .map(arg_string)
            .filter(|f| truthy(f))
            .unwrap_or_default();
        let raw_delim = assoc
            .get("regex-delimiter")
            .map(arg_string)
            .unwrap_or_default();
        let (delim, default_delim) = if raw_delim.is_empty() {
            ("\x01".to_string(), true)
        } else {
            (raw_delim, false)
        };
        let mut pat = Vec::with_capacity(old.len() + delim.len() * 2 + regex_flags.len());
        pat.extend_from_slice(delim.as_bytes());
        pat.extend_from_slice(old);
        pat.extend_from_slice(delim.as_bytes());
        pat.extend_from_slice(regex_flags.as_bytes());
        if let Err(err) = wprs_php::pcre::compile(&pat) {
            let preg_msg = format_preg_error(&err);
            let msg = if default_delim {
                let flags_msg = if regex_flags.is_empty() {
                    "no flags".to_string()
                } else {
                    format!("flags '{regex_flags}'")
                };
                format!(
                    "The regex pattern '{}' with default delimiter 'chr(1)' and {flags_msg} fails.\n{preg_msg}",
                    args[0]
                )
            } else {
                let pat_str = String::from_utf8_lossy(&pat);
                format!("The regex '{pat_str}' fails.\n{preg_msg}")
            };
            return Err(cli.error(&msg));
        }
        Some(pat)
    } else {
        None
    };

    let list = |name: &str| -> Vec<String> {
        assoc
            .get(name)
            .map(arg_string)
            .unwrap_or_default()
            .split(',')
            .map(str::to_string)
            .collect()
    };
    let mut skip_columns = list("skip-columns");
    let skip_tables = list("skip-tables");
    let include_columns: Vec<String> = list("include-columns")
        .into_iter()
        .filter(|c| truthy(c))
        .collect();

    if old == new && !regex {
        cli.warning(&format!(
            "Replacement value '{}' is identical to search value '{}'. Skipping operation.",
            args[0], args[1]
        ));
        return Err(Halt(0));
    }
    let export = if let Some(export_arg) = assoc.get("export") {
        if dry_run {
            return Err(cli.error("You cannot supply --dry-run and --export at the same time."));
        }
        let target_and_path = match export_arg {
            Arg::Bool(true) => {
                verbose = false;
                Some((StreamTarget::Stdout, None))
            }
            Arg::Bool(false) => None,
            Arg::Str(path) => match File::create(path) {
                Ok(file) => Some((StreamTarget::File(file), Some(path.clone()))),
                Err(e) => {
                    let reason = match e.kind() {
                        std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
                        std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
                        std::io::ErrorKind::IsADirectory => "Is a directory".to_string(),
                        _ => e.to_string(),
                    };
                    return Err(cli.error(&format!(
                        "Unable to open export file \"{path}\" for writing: fopen({path}): Failed to open stream: {reason}."
                    )));
                }
            },
        };
        target_and_path.map(|(t, path)| {
            let insert_size = assoc
                .get("export_insert_size")
                .map(arg_string)
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|&n| n > 0)
                .map(|n| n as usize)
                .unwrap_or(50);
            php_only = true;
            ExportConfig {
                target: RefCell::new(t),
                path,
                insert_size,
            }
        })
    } else {
        None
    };
    let log = if let Some(log_arg) = assoc.get("log") {
        let target = match log_arg {
            Arg::Bool(true) => Some(StreamTarget::Stdout),
            Arg::Bool(false) => None,
            Arg::Str(s) if s == "-" => Some(StreamTarget::Stdout),
            Arg::Str(path) => match File::create(path) {
                Ok(file) => Some(StreamTarget::File(file)),
                Err(e) => {
                    let reason = match e.kind() {
                        std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
                        std::io::ErrorKind::PermissionDenied => "Permission denied".to_string(),
                        std::io::ErrorKind::IsADirectory => "Is a directory".to_string(),
                        _ => e.to_string(),
                    };
                    return Err(cli.error(&format!(
                        "Unable to open log file \"{path}\" for writing: fopen({path}): Failed to open stream: {reason}."
                    )));
                }
            },
        };
        target.map(|t| {
            let before_context = assoc
                .get("before_context")
                .map(arg_string)
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(40);
            let after_context = assoc
                .get("after_context")
                .map(arg_string)
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(40);
            let prefixes = std::env::var("WP_CLI_SEARCH_REPLACE_LOG_PREFIXES")
                .ok()
                .and_then(|v| {
                    let mut parts = v.split(',');
                    let a = parts.next()?.to_string();
                    let b = parts.next()?.to_string();
                    if parts.next().is_none() {
                        Some((a, b))
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| ("< ".to_string(), "> ".to_string()));
            LogConfig {
                target: RefCell::new(t),
                before_context,
                after_context,
                prefixes,
            }
        })
    } else {
        None
    };
    let report_on = flag(assoc, "report", true);
    let report_changed_only = flag(assoc, "report-changed-only", log.is_some());
    if assoc
        .get("regex-flags")
        .is_some_and(|f| truthy(&arg_string(f)))
    {
        php_only = true;
    }
    skip_columns.push("user_pass".into());

    let mut run = Run {
        old,
        new,
        dry_run,
        verbose,
        format,
        recurse_objects,
        regex_pattern,
        regex_limit,
        log,
        export,
        started: Instant::now(),
    };
    let mut report: Vec<[Value; 4]> = Vec::new();
    let mut total: i64 = 0;
    let tables = table_names(cli, &args[2..], assoc)?;
    'tables: for table in &tables {
        for skip in &skip_tables {
            if fnmatch(skip.as_bytes(), table.as_bytes())? {
                continue 'tables;
            }
        }
        if let Some(export_cfg) = &run.export {
            run.started = Instant::now();
            let (table_report, total_rows) = php_export_table(
                cli,
                &run,
                export_cfg,
                table,
                &skip_columns,
                report_on,
                report_changed_only,
            )?;
            if report_on {
                report.extend(table_report);
            }
            total += total_rows;
            continue;
        }
        let (primary_keys, columns, all_columns) = get_columns(cli, table);
        if primary_keys.is_empty() {
            if report_changed_only {
                continue;
            }
            if report_on {
                report.push([
                    Value::String(table.clone().into_bytes()),
                    Value::String(Vec::new()),
                    Value::String(b"skipped".to_vec()),
                    Value::String(Vec::new()),
                ]);
            } else if all_columns.is_empty() {
                cli.warning(&format!("No such table '{table}'."));
            } else {
                cli.warning(&format!("No primary keys for table '{table}'."));
            }
            continue;
        }
        for col in &columns {
            if !include_columns.is_empty() && !include_columns.contains(col) {
                continue;
            }
            if skip_columns.contains(col) {
                continue;
            }
            if run.verbose && run.format != "count" {
                run.started = Instant::now();
                cli.log(format!("Checking: {table}.{col}").as_bytes());
            }
            let serial = !php_only && !regex && has_serialized_rows(cli, table, col)?;
            let kind = if php_only || regex || serial {
                "PHP"
            } else {
                "SQL"
            };
            // wprs storage columns always take the value-aware path.
            let count = if kind == "PHP" || is_stored(cli, table, col) {
                php_handle_col(cli, &run, &primary_keys, table, col, kind)?
            } else {
                sql_handle_col(cli, &run, &primary_keys, table, col)?
            };
            if report_on && (count != 0 || !report_changed_only) {
                report.push([
                    Value::String(table.clone().into_bytes()),
                    Value::String(col.clone().into_bytes()),
                    Value::Int(count),
                    Value::String(kind.as_bytes().to_vec()),
                ]);
            }
            total += count;
        }
    }

    let export_stdout = run.export.as_ref().is_some_and(ExportConfig::is_stdout);
    let export_path = run.export.as_ref().and_then(|e| e.path.clone());
    drop(run.export.take());

    if cli.quiet || export_stdout {
        return Ok(());
    }
    if run.format == "count" {
        cli.line(total.to_string().as_bytes());
        return Ok(());
    }
    if report_on && !report.is_empty() {
        let headers = ["Table", "Column", "Replacements", "Type"];
        let items: Vec<PhpArray> = report
            .into_iter()
            .map(|row| {
                let mut item = PhpArray::new();
                for (header, value) in headers.iter().zip(row) {
                    item.insert(Key::String(header.as_bytes().to_vec()), value);
                }
                item
            })
            .collect();
        let fields: Vec<String> = headers.iter().map(|h| h.to_string()).collect();
        show_table(cli, &items, &fields)?;
    }
    if !run.dry_run {
        let message = if let Some(path) = export_path {
            if total == 1 {
                format!("Made 1 replacement and exported to {path}.")
            } else {
                format!("Made {total} replacements and exported to {path}.")
            }
        } else if total == 1 {
            "Made 1 replacement.".to_string()
        } else {
            format!("Made {total} replacements.")
        };
        cli.success(&message);
    } else if total == 1 {
        cli.success("1 replacement to be made.");
    } else {
        cli.success(&format!("{total} replacements to be made."));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(data: &[u8]) -> Vec<u8> {
        let replacer = Replacer {
            from: b"foo",
            to: b"barbaz",
            recurse_objects: true,
            regex_pattern: None,
            regex_limit: None,
            logging: false,
            log_data: RefCell::new(Vec::new()),
        };
        match replacer.run(Value::String(data.to_vec()), false) {
            Ok(Value::String(bytes)) => bytes,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn serialized_lengths_are_rewritten() {
        assert_eq!(replace(b"a foo b foo"), b"a barbaz b barbaz");
        assert_eq!(
            replace(br#"a:2:{i:0;s:3:"foo";s:3:"foo";s:5:"x foo";}"#),
            br#"a:2:{i:0;s:6:"barbaz";s:3:"foo";s:8:"x barbaz";}"#
        );
        assert_eq!(
            replace(br#"O:8:"stdClass":1:{s:1:"a";s:3:"foo";}"#),
            br#"O:8:"stdClass":1:{s:1:"a";s:6:"barbaz";}"#
        );
        // Double-serialized strings stay double-serialized.
        assert_eq!(
            replace(br#"s:14:"a:1:{i:0;i:1;}";"#),
            br#"s:14:"a:1:{i:0;i:1;}";"#
        );
        assert_eq!(replace(b"b:0;"), b"b:0;");
    }

    #[test]
    fn search_replace_walks_public_wp_error_properties() {
        let serialized = b"O:8:\"WP_Error\":3:{\
            s:6:\"errors\";a:1:{s:3:\"foo\";a:1:{i:0;s:3:\"foo\";}}\
            s:10:\"error_data\";a:1:{s:3:\"foo\";s:3:\"foo\";}\
            s:18:\"\0*\0additional_data\";a:1:{s:3:\"foo\";a:1:{i:0;s:3:\"foo\";}}}";
        let expected = b"O:8:\"WP_Error\":3:{\
            s:6:\"errors\";a:1:{s:3:\"foo\";a:1:{i:0;s:6:\"barbaz\";}}\
            s:10:\"error_data\";a:1:{s:3:\"foo\";s:6:\"barbaz\";}\
            s:18:\"\0*\0additional_data\";a:1:{s:3:\"foo\";a:1:{i:0;s:3:\"foo\";}}}";
        assert_eq!(replace(serialized), expected);

        let stored = wprs_php::decode_stored(
            br#"{"__php_class":"WP_Error","__php_properties":{"errors":{"foo":"foo"},"additional_data":["foo"]}}"#,
        );
        let replacer = Replacer {
            from: b"foo",
            to: b"barbaz",
            recurse_objects: true,
            regex_pattern: None,
            regex_limit: None,
            logging: false,
            log_data: RefCell::new(Vec::new()),
        };
        let actual = replacer.run(stored, false).unwrap();
        assert_eq!(
            actual,
            wprs_php::decode_stored(
                br#"{"__php_class":"WP_Error","__php_properties":{"errors":{"foo":"barbaz"},"additional_data":["foo"]}}"#,
            ),
        );
    }

    #[test]
    fn fnmatch_wildcards() {
        assert!(fnmatch(b"wp_*options", b"wp_options").unwrap());
        assert!(fnmatch(b"wp_post?", b"wp_posts").unwrap());
        assert!(!fnmatch(b"wp_post?", b"wp_postmeta").unwrap());
    }
}
