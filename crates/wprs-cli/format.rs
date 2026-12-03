//! WP-CLI 2.11.0 output: `WP_CLI\Formatter` (display_items), the
//! php-cli-tools table renderers and `Mustangostang\Spyc::YAMLDump`.

use super::{Arg, Assoc, Cli, Halt, unsupported};
use std::io::Write;
use wprs_php::{Key, PhpArray, Value};

/// PHP's string conversion of an assoc argument (`--flag` is true, so "1";
/// `--no-flag` is false, so "").
pub(crate) fn arg_string(arg: &Arg) -> String {
    match arg {
        Arg::Str(s) => s.clone(),
        Arg::Bool(true) => "1".into(),
        Arg::Bool(false) => String::new(),
    }
}

/// PHP truthiness of a string.
pub(crate) fn truthy(s: &str) -> bool {
    !s.is_empty() && s != "0"
}

/// PHP's (string) conversion of a scalar.
pub(crate) fn scalar_string(value: &Value) -> Result<Vec<u8>, Halt> {
    Ok(match value {
        Value::Null | Value::Bool(false) => Vec::new(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(f) => wprs_php::storage::php_float_string(*f).into_bytes(),
        Value::String(s) => s.clone(),
        Value::Array(_) | Value::Object { .. } => {
            return Err(unsupported("string conversion of an array"));
        }
    })
}

/// json_encode( $value ) with no flags.
pub(crate) fn json_encode(value: &Value) -> Result<Vec<u8>, Halt> {
    if contains_object(value) {
        return Err(unsupported("JSON output of objects"));
    }
    wprs_rest::json::encode(value)
        .map_err(|e| unsupported(format_args!("this JSON output ({e:?})")))
}

fn contains_object(value: &Value) -> bool {
    match value {
        // stdClass properties are all public: json_encode() writes them.
        Value::Object { class, properties } => {
            !class.eq_ignore_ascii_case("stdClass")
                || properties.iter().any(|(_, v)| contains_object(v))
        }
        Value::Array(array) => array.iter().any(|(_, v)| contains_object(v)),
        _ => false,
    }
}

pub(super) fn out(bytes: &[u8]) {
    let _ = std::io::stdout().lock().write_all(bytes);
}

/// `new Formatter( $assoc_args, $fields )`.
pub(crate) struct Formatter {
    format: String,
    fields: Vec<String>,
    field: Option<String>,
    prefix: String,
}

impl Formatter {
    pub fn new(assoc: &Assoc, fields: &[&str]) -> Self {
        let format = assoc.get("format").map_or("table".into(), arg_string);
        let fields = match assoc.get("fields") {
            Some(arg) => arg_string(arg)
                .split(',')
                .map(|f| php_trim(f.as_bytes()))
                .map(|f| String::from_utf8_lossy(f).into_owned())
                .collect(),
            None => fields.iter().map(|f| f.to_string()).collect(),
        };
        let field = assoc.get("field").map(arg_string);
        Self {
            format,
            fields,
            field,
            prefix: String::new(),
        }
    }

    /// The `$prefix` argument (`false`, the default, concatenates as "").
    pub fn prefix(mut self, prefix: &str) -> Self {
        self.prefix = prefix.to_string();
        self
    }

    /// Formatter::find_item_key: `$field`, then `$prefix . '_' . $field`.
    fn find_item_key(&self, item: &PhpArray, field: &str) -> Result<Key, Halt> {
        for candidate in [field.to_string(), format!("{}_{field}", self.prefix)] {
            let key = Key::from_bytes(candidate.into_bytes());
            if item.get(&key).is_some() {
                return Ok(key);
            }
        }
        Err(super::error(&format!("Invalid field: {field}.")))
    }

    /// Formatter::display_items for an array of items.
    /// The `format` argument.
    pub fn format(&self) -> &str {
        &self.format
    }

    /// Whether `--field` was given.
    pub fn has_field(&self) -> bool {
        self.field.is_some()
    }

    pub fn display_items(&mut self, cli: &mut Cli, items: Vec<PhpArray>) -> Result<(), Halt> {
        if let Some(field) = self.field.clone().filter(|f| truthy(f)) {
            return self.show_single_field(&items, &field);
        }
        let mut items = items;
        if matches!(self.format.as_str(), "csv" | "json" | "table")
            && let Some(first) = items.first()
            && !self.fields.is_empty()
        {
            let mut keys = Vec::new();
            for field in &self.fields {
                keys.push(key_string(&self.find_item_key(first, field)?));
            }
            self.fields = keys;
        }
        if matches!(self.format.as_str(), "table" | "csv") {
            for item in &mut items {
                for field in &self.fields {
                    let key = self.find_item_key(item, field)?;
                    let value = item.get(&key).cloned().unwrap_or(Value::Null);
                    if matches!(value, Value::Array(_) | Value::Object { .. }) {
                        let json = json_encode(&value)?;
                        item.insert(key, Value::String(json));
                    }
                }
            }
        }
        self.format_items(cli, &items)
    }

    /// Formatter::display_item for one array item.
    pub fn display_item(&mut self, cli: &mut Cli, item: PhpArray) -> Result<(), Halt> {
        if let Some(field) = self.field.clone() {
            let key = self.find_item_key(&item, &field)?;
            let mut value = item.get(&key).cloned().unwrap_or(Value::Null);
            if matches!(self.format.as_str(), "table" | "csv")
                && matches!(value, Value::Array(_) | Value::Object { .. })
            {
                value = Value::String(json_encode(&value)?);
            }
            return print_value(&value, &self.format);
        }
        self.show_multiple_fields(cli, item)
    }

    /// Formatter::show_multiple_fields: the item's own order is kept.
    fn show_multiple_fields(&self, cli: &mut Cli, item: PhpArray) -> Result<(), Halt> {
        let mut true_fields = Vec::new();
        for field in &self.fields {
            true_fields.push(self.find_item_key(&item, field)?);
        }
        let mut data = PhpArray::new();
        for (key, value) in item.iter() {
            // A protected property ("\0*\0name") is not visited by the
            // foreach that unsets fields, and only Spyc's YAML dump of the
            // object shows it.
            let protected = matches!(key, Key::String(k) if k.starts_with(b"\0*\0"));
            if true_fields.contains(key) || (protected && self.format == "yaml") {
                data.insert(key.clone(), value.clone());
            }
        }
        match self.format.as_str() {
            "table" | "csv" => {
                // assoc_array_to_rows: non-strings are json_encode()d.
                let mut rows = Vec::new();
                for (key, value) in data.iter() {
                    let value = match value {
                        Value::String(_) => value.clone(),
                        other => Value::String(json_encode(other)?),
                    };
                    let mut row = PhpArray::new();
                    row.insert(
                        Key::from_bytes(b"Field".to_vec()),
                        Value::String(key_string(key).into_bytes()),
                    );
                    row.insert(Key::from_bytes(b"Value".to_vec()), value);
                    rows.push(row);
                }
                let rows_formatter = Self {
                    format: self.format.clone(),
                    fields: vec!["Field".into(), "Value".into()],
                    field: None,
                    prefix: String::new(),
                };
                rows_formatter.format_items(cli, &rows)
            }
            "yaml" | "json" => print_value(&Value::Array(data), &self.format),
            other => Err(super::error(&format!("Invalid format: {other}"))),
        }
    }

    fn format_items(&self, cli: &mut Cli, items: &[PhpArray]) -> Result<(), Halt> {
        let fields = &self.fields;
        match self.format.as_str() {
            "count" => out(items.len().to_string().as_bytes()),
            "ids" => return Err(unsupported("--format=ids of non-scalar items")),
            "table" => show_table(cli, items, fields)?,
            "csv" => {
                let mut buffer = Vec::new();
                write_csv_row(&mut buffer, fields.iter().map(|f| f.as_bytes().to_vec()));
                for item in items {
                    let row = pick_fields(item, fields);
                    let mut cells = Vec::new();
                    for (_, value) in row.iter() {
                        cells.push(scalar_string(value)?);
                    }
                    write_csv_row(&mut buffer, cells.into_iter());
                }
                out(&buffer);
            }
            "json" | "yaml" => {
                let mut list = PhpArray::new();
                for (i, item) in items.iter().enumerate() {
                    list.insert(Key::Int(i as i64), Value::Array(pick_fields(item, fields)));
                }
                let list = Value::Array(list);
                if self.format == "json" {
                    out(&json_encode(&list)?);
                } else {
                    out(&yaml_dump(&list));
                }
            }
            other => return Err(super::error(&format!("Invalid format: {other}"))),
        }
        Ok(())
    }

    fn show_single_field(&self, items: &[PhpArray], field: &str) -> Result<(), Halt> {
        let mut key = None;
        let mut values = PhpArray::new();
        for (i, item) in items.iter().enumerate() {
            let key = match &key {
                Some(key) => key,
                None => key.insert(self.find_item_key(item, field)?),
            };
            let value = item.get(key).cloned().unwrap_or(Value::Null);
            if self.format == "json" {
                values.insert(Key::Int(i as i64), value);
            } else {
                print_value(&value, &self.format)?;
            }
        }
        if self.format == "json" {
            out(&json_encode(&Value::Array(values))?);
        }
        Ok(())
    }
}

fn key_string(key: &Key) -> String {
    match key {
        Key::Int(n) => n.to_string(),
        Key::String(s) => String::from_utf8_lossy(s).into_owned(),
    }
}

/// Utils\pick_fields: `isset()`, so a null value is null too.
fn pick_fields(item: &PhpArray, fields: &[String]) -> PhpArray {
    let mut values = PhpArray::new();
    for field in fields {
        let key = Key::from_bytes(field.clone().into_bytes());
        values.insert(key.clone(), item.get(&key).cloned().unwrap_or(Value::Null));
    }
    values
}

/// PHP 8.3 fputcsv( $fd, $fields ) (',' '"' '\\' "\n").
fn write_csv_row(buffer: &mut Vec<u8>, cells: impl Iterator<Item = Vec<u8>>) {
    for (i, cell) in cells.enumerate() {
        if i > 0 {
            buffer.push(b',');
        }
        if cell
            .iter()
            .any(|b| matches!(b, b',' | b'"' | b'\\' | b'\n' | b'\r' | b'\t' | b' '))
        {
            buffer.push(b'"');
            let mut escaped = false;
            for &b in &cell {
                if b == b'\\' {
                    escaped = true;
                } else if !escaped && b == b'"' {
                    buffer.push(b'"');
                } else {
                    escaped = false;
                }
                buffer.push(b);
            }
            buffer.push(b'"');
        } else {
            buffer.extend_from_slice(&cell);
        }
    }
    buffer.push(b'\n');
}

/// cli\Shell::isPiped.
fn is_piped() -> bool {
    use std::io::IsTerminal;
    match std::env::var("SHELL_PIPE") {
        // filter_var( FILTER_VALIDATE_BOOLEAN ).
        Ok(value) => matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        ),
        Err(_) => !std::io::stdout().is_terminal(),
    }
}

/// Formatter::show_table: cli\Table with the Tabular renderer when stdout
/// is piped, the Ascii renderer otherwise.
pub(super) fn show_table(cli: &mut Cli, items: &[PhpArray], fields: &[String]) -> Result<(), Halt> {
    let mut rows: Vec<Vec<Vec<u8>>> = Vec::new();
    for item in items {
        let mut row = Vec::new();
        for (_, value) in pick_fields(item, fields).iter() {
            row.push(scalar_string(value)?);
        }
        rows.push(row);
    }
    let headers: Vec<Vec<u8>> = fields.iter().map(|f| f.as_bytes().to_vec()).collect();
    if is_piped() {
        for row in std::iter::once(&headers).chain(rows.iter()) {
            cli.line(&row.join(&b'\t'));
        }
        return Ok(());
    }
    // Ascii: column widths with php-cli-tools wrapping and UTF-8 display width.
    let all = std::iter::once(&headers).chain(rows.iter());
    let mut widths = vec![0usize; headers.len()];
    for row in all {
        for (i, cell) in row.iter().enumerate() {
            let text = String::from_utf8_lossy(cell)
                .replace("\r\n", " ")
                .replace('\n', " ");
            widths[i] = widths[i].max(display_width(&text));
        }
    }
    constrain_widths(&mut widths, shell_columns());
    let mut border = b"+".to_vec();
    for width in &widths {
        border.extend(std::iter::repeat_n(b'-', width + 2));
        border.push(b'+');
    }
    cli.line(&border);
    for line in render_ascii_row(&headers, &widths) {
        cli.line(&line);
    }
    cli.line(&border);
    for row in &rows {
        for line in render_ascii_row(row, &widths) {
            cli.line(&line);
        }
    }
    cli.line(&border);
    Ok(())
}

/// Terminal column width of a Unicode scalar value (combining marks = 0,
/// East Asian Wide / Fullwidth = 2, others = 1).
fn char_display_width(c: char) -> usize {
    let cp = c as u32;
    if matches!(
        cp,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    ) {
        return 0;
    }
    if matches!(
        cp,
        0x1100..=0x115F
            | 0x2329..=0x232A
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F9FF
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    ) {
        return 2;
    }
    1
}

fn display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

/// Split `s` into a prefix whose display width fits `max_w` and the remainder.
fn take_width(s: &str, max_w: usize) -> (&str, &str) {
    let mut width = 0usize;
    let mut split = 0usize;
    for (idx, ch) in s.char_indices() {
        let cw = char_display_width(ch);
        if width + cw > max_w {
            if split == 0 {
                // Always advance at least one character to guarantee termination.
                split = idx + ch.len_utf8();
            }
            break;
        }
        width += cw;
        split = idx + ch.len_utf8();
    }
    (&s[..split], &s[split..])
}

/// php-cli-tools `cli\table\Ascii::setWidths`.
fn constrain_widths(widths: &mut [usize], columns: i64) {
    let col_count = widths.len();
    if col_count == 0 {
        return;
    }
    let col_borders = col_count - 1;
    let table_borders = 2;
    let col_padding = col_count * 2;
    let max_width = columns - (col_borders + table_borders + col_padding) as i64;
    let total: usize = widths.iter().sum();
    if max_width > 0 && total as i64 > max_width {
        let max_w = max_width as usize;
        let avg = max_w / col_count;
        let mut resize_widths = Vec::new();
        let mut extra_width = 0usize;
        for &w in widths.iter() {
            if w > avg {
                resize_widths.push(w);
            } else {
                extra_width += avg - w;
            }
        }
        if !resize_widths.is_empty() && extra_width > 0 {
            let avg_extra = extra_width / resize_widths.len();
            for i in 0..widths.len() {
                if resize_widths.contains(&widths[i]) {
                    widths[i] = avg + avg_extra;
                    resize_widths.remove(0);
                    if resize_widths.is_empty() {
                        widths[i] = 0;
                        let sum_others: usize = widths.iter().sum();
                        widths[i] = max_w.saturating_sub(sum_others);
                    }
                }
            }
        }
    }
}

/// php-cli-tools `cli\table\Ascii::row`: wrap cells exceeding column widths
/// into continuation lines and pad each cell to its column width.
fn render_ascii_row(row: &[Vec<u8>], widths: &[usize]) -> Vec<Vec<u8>> {
    let mut first = Vec::with_capacity(row.len());
    let mut extra: Vec<Vec<String>> = vec![Vec::new(); row.len()];
    let mut extra_count = 0usize;
    for (col, cell) in row.iter().enumerate() {
        let text = String::from_utf8_lossy(cell)
            .replace("\r\n", " ")
            .replace('\n', " ");
        let col_w = widths[col];
        if col_w > 0 && display_width(&text) > col_w {
            let (head, mut rest) = take_width(&text, col_w);
            first.push(head.to_string());
            let mut i = 0usize;
            while !rest.is_empty() {
                let (chunk, next) = take_width(rest, col_w);
                if display_width(chunk) > 0 {
                    extra[col].push(chunk.to_string());
                    rest = next;
                    i += 1;
                    extra_count = extra_count.max(i);
                } else {
                    break;
                }
            }
        } else {
            first.push(text);
        }
    }
    let pad_line = |cells: &[String]| -> Vec<u8> {
        let mut line = b"|".to_vec();
        for (i, cell) in cells.iter().enumerate() {
            line.push(b' ');
            line.extend_from_slice(cell.as_bytes());
            let pad = widths[i].saturating_sub(display_width(cell));
            line.extend(std::iter::repeat_n(b' ', pad));
            line.extend_from_slice(b" |");
        }
        line
    };
    let mut lines = vec![pad_line(&first)];
    for row_idx in 0..extra_count {
        let cells: Vec<String> = (0..row.len())
            .map(|col| extra[col].get(row_idx).cloned().unwrap_or_default())
            .collect();
        lines.push(pad_line(&cells));
    }
    lines
}

/// cli\Shell::columns on a non-Windows system.
fn shell_columns() -> i64 {
    if let Some(columns) = std::env::var("COLUMNS")
        .ok()
        .and_then(|c| c.trim().parse::<i64>().ok())
        .filter(|c| *c != 0)
    {
        return columns;
    }
    let run = |args: &[&str]| {
        std::process::Command::new("/usr/bin/env")
            .args(args)
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    if let Some(size) = run(&["stty", "size"])
        && let Some(cols) = size.split_whitespace().nth(1)
        && let Ok(cols) = cols.parse::<i64>()
        && cols != 0
    {
        return cols;
    }
    if std::env::var_os("TERM").is_some()
        && let Some(cols) = run(&["tput", "cols"]).and_then(|c| c.parse::<i64>().ok())
        && cols != 0
    {
        return cols;
    }
    80
}

/// WP_CLI::print_value( $value, [ 'format' => $format ] ).
pub(crate) fn print_value(value: &Value, format: &str) -> Result<(), Halt> {
    let mut bytes = match format {
        "json" => json_encode(value)?,
        "yaml" => yaml_dump(value),
        _ if matches!(value, Value::Array(_) | Value::Object { .. }) => {
            let mut bytes = Vec::new();
            super::var_export(value, 1, &mut bytes)?;
            bytes
        }
        _ => scalar_string(value)?,
    };
    bytes.push(b'\n');
    out(&bytes);
    Ok(())
}

// ---------------------------------------------------------------------
// Spyc::YAMLDump( $value, 2, 0 ): indent 2, no word wrapping.

const INDENT: usize = 2;

pub(super) fn php_trim(s: &[u8]) -> &[u8] {
    let ws = |b: &u8| b" \t\n\r\0\x0b".contains(b);
    let start = s.iter().position(|b| !ws(b)).unwrap_or(s.len());
    let end = s.iter().rposition(|b| !ws(b)).map_or(start, |i| i + 1);
    &s[start..end]
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn is_numeric(s: &[u8]) -> bool {
    Value::String(s.to_vec()).numeric_value().is_some()
}

/// Spyc::isTranslationWord (ucfirst, upper and lower case forms).
fn is_translation_word(s: &[u8]) -> bool {
    [
        "true", "on", "yes", "y", "false", "off", "no", "n", "null", "~",
    ]
    .iter()
    .any(|word| {
        let mut first = word.as_bytes().to_vec();
        first[0] = first[0].to_ascii_uppercase();
        s == first.as_slice() || s == word.to_ascii_uppercase().as_bytes() || s == word.as_bytes()
    })
}

/// The array a value dumps as: `(array) $value`.
fn as_array(value: &Value) -> PhpArray {
    match value {
        Value::Array(array) => array.clone(),
        Value::Object { properties, .. } => properties.clone(),
        scalar => {
            let mut array = PhpArray::new();
            array.insert(Key::Int(0), scalar.clone());
            array
        }
    }
}

fn is_sequence(array: &PhpArray) -> bool {
    array
        .iter()
        .enumerate()
        .all(|(i, (key, _))| *key == Key::Int(i as i64))
}

/// Spyc::dump.
pub(crate) fn yaml_dump(value: &Value) -> Vec<u8> {
    let mut out = b"---\n".to_vec();
    if value.to_bool() {
        yamlize_array(&as_array(value), 0, &mut out);
    }
    out
}

fn yamlize_array(array: &PhpArray, indent: usize, out: &mut Vec<u8>) {
    let sequence = is_sequence(array);
    for (key, value) in array.iter() {
        match value {
            Value::Array(_) | Value::Object { .. } => {
                let children = as_array(value);
                if children.is_empty() {
                    dump_node(key, Node::EmptyArray, indent, sequence, out);
                } else {
                    dump_node(key, Node::Parent, indent, sequence, out);
                    yamlize_array(&children, indent + INDENT, out);
                }
            }
            scalar => dump_node(key, Node::Scalar(scalar), indent, sequence, out),
        }
    }
}

enum Node<'a> {
    EmptyArray,
    /// Spyc::REMPTY: the line that opens a nested array.
    Parent,
    Scalar(&'a Value),
}

/// Spyc::_dumpNode.
fn dump_node(key: &Key, node: Node, indent: usize, sequence: bool, out: &mut Vec<u8>) {
    let value: Vec<u8> = match node {
        Node::Parent => Vec::new(),
        Node::EmptyArray => b"[ ]".to_vec(),
        Node::Scalar(Value::Null) => b"null".to_vec(),
        Node::Scalar(Value::Bool(b)) => if *b { "true" } else { "false" }.into(),
        Node::Scalar(Value::String(s)) => yaml_string(s, indent),
        // Ints and floats print as PHP strings; the loose `trim() !=`
        // comparison holds for them.
        Node::Scalar(other) => scalar_string(other).unwrap_or_default(),
    };
    let spaces = vec![b' '; indent];
    if sequence {
        out.extend_from_slice(&spaces);
        out.extend_from_slice(b"- ");
        out.extend_from_slice(&value);
        out.push(b'\n');
    } else {
        let mut key = match key {
            Key::Int(n) => n.to_string().into_bytes(),
            Key::String(s) => s.clone(),
        };
        if key.contains(&b':') || key.contains(&b'#') {
            key = [b"\"".as_slice(), &key, b"\""].concat();
        }
        let mut line = spaces;
        line.extend_from_slice(&key);
        line.extend_from_slice(b": ");
        line.extend_from_slice(&value);
        let end = line
            .iter()
            .rposition(|b| !b" \t\n\r\0\x0b".contains(b))
            .map_or(0, |i| i + 1);
        out.extend_from_slice(&line[..end]);
        out.push(b'\n');
    }
}

/// The string branch of Spyc::_dumpNode.
fn yaml_string(s: &[u8], indent: usize) -> Vec<u8> {
    let literal = [
        "\n", ": ", "- ", "*", "#", "<", ">", "%", "  ", "[", "]", "{", "}", "&", "'",
    ]
    .iter()
    .any(|needle| contains(s, needle.as_bytes()))
        || s.first() == Some(&b'!')
        || s.last() == Some(&b':');
    let mut value = if literal {
        literal_block(s, indent)
    } else if is_numeric(s) {
        [b"\"".as_slice(), s, b"\""].concat()
    } else {
        s.to_vec()
    };
    if value.is_empty() {
        value = b"\"\"".to_vec();
    }
    if is_translation_word(&value) {
        value = literal_block(&value, indent);
    }
    // `trim( $value ) != $value`: both are strings here, and a numeric
    // string was quoted above, so this is a byte comparison.
    if php_trim(&value) != value.as_slice() {
        value = literal_block(&value, indent);
    }
    value
}

/// Spyc::_doLiteralBlock.
fn literal_block(s: &[u8], indent: usize) -> Vec<u8> {
    if s == b"\n" {
        return b"\\n".to_vec();
    }
    if !s.contains(&b'\n') && !s.contains(&b'\'') {
        return [b"'".as_slice(), s, b"'"].concat();
    }
    if !s.contains(&b'\n') && !s.contains(&b'"') {
        return [b"\"".as_slice(), s, b"\""].concat();
    }
    let mut lines: Vec<&[u8]> = s.split(|b| *b == b'\n').collect();
    let mut value = b"|".to_vec();
    if matches!(lines[0], b"|" | b"|-" | b">") {
        value = lines.remove(0).to_vec();
    }
    let spaces = vec![b' '; indent + INDENT];
    for line in lines {
        let mut line = php_trim(line);
        let quoted = |q: u8| line.first() == Some(&q) && line.last() == Some(&q);
        if quoted(b'"') || quoted(b'\'') {
            line = if line.len() >= 2 {
                &line[1..line.len() - 1]
            } else {
                b""
            };
        }
        value.push(b'\n');
        value.extend_from_slice(&spaces);
        value.extend_from_slice(line);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yaml(json: serde_json::Value) -> String {
        String::from_utf8(yaml_dump(&Value::from_json(json))).unwrap()
    }

    #[test]
    fn spyc_dump() {
        assert_eq!(yaml(serde_json::json!("x")), "---\n- x\n");
        assert_eq!(yaml(serde_json::json!("")), "---\n");
        assert_eq!(yaml(serde_json::json!([])), "---\n");
        let rows = serde_json::json!([
            {"option_name": "blogname", "option_value": "My Site", "autoload": "yes", "size_bytes": "7"},
            {"option_name": "x", "option_value": "", "autoload": "on", "size_bytes": "0"}
        ]);
        assert_eq!(
            yaml(rows),
            "---\n- \n  option_name: blogname\n  option_value: My Site\n  autoload: 'yes'\n  size_bytes: \"7\"\n- \n  option_name: x\n  option_value: \"\"\n  autoload: 'on'\n  size_bytes: \"0\"\n"
        );
        let nested = serde_json::json!({"a:b": {"c": [], "d": [1, true, null]}, "e": "it's\nhere ", "f": "x: y"});
        assert_eq!(
            yaml(nested),
            "---\n\"a:b\":\n  c: [ ]\n  d:\n    - 1\n    - true\n    - null\ne: |\n  it's\n  here\nf: 'x: y'\n"
        );
    }

    #[test]
    fn csv_rows() {
        let mut buffer = Vec::new();
        write_csv_row(
            &mut buffer,
            [
                b"a".to_vec(),
                b"b c".to_vec(),
                b"q\"x".to_vec(),
                b"e\\\"y".to_vec(),
                Vec::new(),
            ]
            .into_iter(),
        );
        assert_eq!(buffer, b"a,\"b c\",\"q\"\"x\",\"e\\\"y\",\n");
    }

    #[test]
    fn ascii_table_wrap_and_unicode() {
        assert_eq!(display_width("café"), 4);
        assert_eq!(display_width("中文"), 4);
        let mut widths = vec![4, 20];
        // 2 cols: borders = 1 + 2 = 3, padding = 4, total overhead = 7;
        // columns = 20 => max_width = 13 => col0 stays 4, col1 shrinks to 9.
        constrain_widths(&mut widths, 20);
        assert_eq!(widths, vec![4, 9]);
        let row = vec![b"ID".to_vec(), b"abcdefghijkl".to_vec()];
        let lines: Vec<String> = render_ascii_row(&row, &widths)
            .into_iter()
            .map(|l| String::from_utf8(l).unwrap())
            .collect();
        assert_eq!(lines, vec!["| ID   | abcdefghi |", "|      | jkl       |"]);
        let cjk_row = vec![b"1".to_vec(), "中文a".as_bytes().to_vec()];
        let cjk_lines: Vec<String> = render_ascii_row(&cjk_row, &[2, 6])
            .into_iter()
            .map(|l| String::from_utf8(l).unwrap())
            .collect();
        assert_eq!(cjk_lines, vec!["| 1  | 中文a  |"]);
    }
}
