//! Port of `WP_Text_Diff_Renderer_Table` (`wp-includes/class-wp-text-diff-renderer-table.php`).

use std::collections::BTreeMap;
use wprs_php::Value;

use crate::{HookContext, apply_filters, do_action};

/// Match target in `interleave_changed_lines`: either a line index or `'x'` (no match).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineMatch {
    Index(usize),
    NoMatch,
}

/// Return tuple of `WP_Text_Diff_Renderer_Table::interleave_changed_lines`.
pub type InterleaveResult = (
    BTreeMap<usize, LineMatch>,
    BTreeMap<usize, LineMatch>,
    Vec<i64>,
    Vec<i64>,
);

/// Rust port of `WP_Text_Diff_Renderer_Table`.
#[derive(Debug, Clone)]
pub struct WpTextDiffRendererTable {
    pub leading_context_lines: i64,
    pub trailing_context_lines: i64,
    pub title: Option<String>,
    pub title_left: Option<String>,
    pub title_right: Option<String>,
    pub diff_threshold: f64,
    pub inline_diff_renderer: String,
    pub show_split_view: bool,
    pub show_split_view_set: bool,
    pub inline_diff_renderer_set: bool,
    pub diff_threshold_set: bool,
}

impl Default for WpTextDiffRendererTable {
    fn default() -> Self {
        Self::new(None)
    }
}

impl WpTextDiffRendererTable {
    /// `WP_Text_Diff_Renderer_Table::__construct( $params = array() )`
    pub fn new(show_split_view: Option<bool>) -> Self {
        Self {
            leading_context_lines: 10000,
            trailing_context_lines: 10000,
            title: None,
            title_left: None,
            title_right: None,
            diff_threshold: 0.6,
            inline_diff_renderer: "WP_Text_Diff_Renderer_inline".to_string(),
            show_split_view: show_split_view.unwrap_or(true),
            show_split_view_set: true,
            inline_diff_renderer_set: true,
            diff_threshold_set: true,
        }
    }

    /// `WP_Text_Diff_Renderer_Table::_startBlock( $header )`
    pub fn start_block(&self, _header: &str) -> &'static str {
        ""
    }

    /// `WP_Text_Diff_Renderer_Table::_lines( $lines, $prefix = ' ' )`
    pub fn lines(&self, _lines: &[&str], _prefix: &str) {}

    /// `WP_Text_Diff_Renderer_Table::addedLine( $line )`
    pub fn added_line(&self, line: &str) -> String {
        format!(
            "<td class='diff-addedline'><span aria-hidden='true' class='dashicons dashicons-plus'></span><span class='screen-reader-text'>Added: </span>{line}</td>"
        )
    }

    /// `WP_Text_Diff_Renderer_Table::deletedLine( $line )`
    pub fn deleted_line(&self, line: &str) -> String {
        format!(
            "<td class='diff-deletedline'><span aria-hidden='true' class='dashicons dashicons-minus'></span><span class='screen-reader-text'>Deleted: </span>{line}</td>"
        )
    }

    /// `WP_Text_Diff_Renderer_Table::contextLine( $line )`
    pub fn context_line(&self, line: &str) -> String {
        format!(
            "<td class='diff-context'><span class='screen-reader-text'>Unchanged: </span>{line}</td>"
        )
    }

    /// `WP_Text_Diff_Renderer_Table::emptyLine()`
    pub fn empty_line(&self) -> &'static str {
        "<td>&nbsp;</td>"
    }

    fn htmlspecialchars(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('\'', "&#039;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn filter_line<C: HookContext>(ctx: &mut C, line: &str, encode: bool, context: &str) -> String {
        if !encode {
            return line.to_string();
        }
        let processed = Self::htmlspecialchars(line);
        let v = apply_filters(
            ctx,
            "process_text_diff_html",
            Value::String(processed.into_bytes()),
            &[
                Value::String(line.as_bytes().to_vec()),
                Value::String(context.as_bytes().to_vec()),
            ],
        );
        String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
    }

    /// `WP_Text_Diff_Renderer_Table::_added( $lines, $encode = true )`
    pub fn added<C: HookContext>(&self, ctx: &mut C, lines: &[&str], encode: bool) -> String {
        let mut r = String::new();
        for line in lines {
            let processed = Self::filter_line(ctx, line, encode, "added");
            if self.show_split_view {
                r.push_str("<tr>");
                r.push_str(self.empty_line());
                r.push_str(&self.added_line(&processed));
                r.push_str("</tr>\n");
            } else {
                r.push_str("<tr>");
                r.push_str(&self.added_line(&processed));
                r.push_str("</tr>\n");
            }
        }
        r
    }

    /// `WP_Text_Diff_Renderer_Table::_deleted( $lines, $encode = true )`
    pub fn deleted<C: HookContext>(&self, ctx: &mut C, lines: &[&str], encode: bool) -> String {
        let mut r = String::new();
        for line in lines {
            let processed = Self::filter_line(ctx, line, encode, "deleted");
            if self.show_split_view {
                r.push_str("<tr>");
                r.push_str(&self.deleted_line(&processed));
                r.push_str(self.empty_line());
                r.push_str("</tr>\n");
            } else {
                r.push_str("<tr>");
                r.push_str(&self.deleted_line(&processed));
                r.push_str("</tr>\n");
            }
        }
        r
    }

    /// `WP_Text_Diff_Renderer_Table::_context( $lines, $encode = true )`
    pub fn context<C: HookContext>(&self, ctx: &mut C, lines: &[&str], encode: bool) -> String {
        let mut r = String::new();
        for line in lines {
            let processed = Self::filter_line(ctx, line, encode, "unchanged");
            if self.show_split_view {
                r.push_str("<tr>");
                r.push_str(&self.context_line(&processed));
                r.push_str(&self.context_line(&processed));
                r.push_str("</tr>\n");
            } else {
                r.push_str("<tr>");
                r.push_str(&self.context_line(&processed));
                r.push_str("</tr>\n");
            }
        }
        r
    }

    /// `WP_Text_Diff_Renderer_Table::difference( $a, $b )`
    pub fn difference(a: i64, b: i64) -> i64 {
        (a - b).abs()
    }

    /// `WP_Text_Diff_Renderer_Table::compute_string_distance( $string1, $string2 )`
    pub fn compute_string_distance(&self, string1: &str, string2: &str) -> f64 {
        let mut c1 = [0i64; 256];
        let mut c2 = [0i64; 256];
        for &b in string1.as_bytes() {
            c1[usize::from(b)] += 1;
        }
        for &b in string2.as_bytes() {
            c2[usize::from(b)] += 1;
        }
        let mut diff = 0i64;
        for i in 0..256 {
            diff += Self::difference(c1[i], c2[i]);
        }
        if string1.is_empty() || string1 == "0" {
            return diff as f64;
        }
        (diff as f64) / (string1.len() as f64)
    }

    /// `WP_Text_Diff_Renderer_Table::interleave_changed_lines( $orig, $final )`
    pub fn interleave_changed_lines(
        &self,
        orig: &[&str],
        final_lines: &[&str],
    ) -> InterleaveResult {
        let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
        for (o, &os) in orig.iter().enumerate() {
            for (f, &fs) in final_lines.iter().enumerate() {
                pairs.push((o, f, self.compute_string_distance(os, fs)));
            }
        }
        pairs.sort_by(|a, b| a.2.total_cmp(&b.2));

        let mut orig_matches: BTreeMap<usize, LineMatch> = BTreeMap::new();
        let mut final_matches: BTreeMap<usize, LineMatch> = BTreeMap::new();

        for (o, f, _) in pairs {
            match (
                orig_matches.contains_key(&o),
                final_matches.contains_key(&f),
            ) {
                (true, true) => continue,
                (false, false) => {
                    orig_matches.insert(o, LineMatch::Index(f));
                    final_matches.insert(f, LineMatch::Index(o));
                }
                (true, false) => {
                    final_matches.insert(f, LineMatch::NoMatch);
                }
                (false, true) => {
                    orig_matches.insert(o, LineMatch::NoMatch);
                }
            }
        }

        let mut orig_rows: Vec<i64> = orig_matches.keys().map(|&k| k as i64).collect();
        let orig_rows_copy = orig_rows.clone();
        let mut final_rows: Vec<i64> = final_matches.keys().map(|&k| k as i64).collect();

        for orig_row in orig_rows_copy {
            let final_pos = match orig_matches.get(&(orig_row as usize)) {
                Some(LineMatch::Index(fi)) => final_rows.iter().position(|&v| v == *fi as i64),
                _ => None,
            };
            let orig_pos = orig_rows.iter().position(|&v| v == orig_row).unwrap_or(0);

            match final_pos {
                None => {
                    final_rows.insert(orig_pos, -1);
                }
                Some(fp) if fp < orig_pos => {
                    let count = orig_pos - fp;
                    let pad: Vec<i64> = (1..=count as i64).map(|k| -k).collect();
                    final_rows.splice(orig_pos..orig_pos, pad);
                }
                Some(fp) if fp > orig_pos => {
                    let count = fp - orig_pos;
                    let pad: Vec<i64> = (1..=count as i64).map(|k| -k).collect();
                    orig_rows.splice(orig_pos..orig_pos, pad);
                }
                Some(_) => {}
            }
        }

        let mut diff_count = orig_rows.len() as i64 - final_rows.len() as i64;
        if diff_count < 0 {
            while diff_count < 0 {
                orig_rows.push(diff_count);
                diff_count += 1;
            }
        } else if diff_count > 0 {
            diff_count = -diff_count;
            while diff_count < 0 {
                final_rows.push(diff_count);
                diff_count += 1;
            }
        }

        (orig_matches, final_matches, orig_rows, final_rows)
    }

    /// `WP_Text_Diff_Renderer_Table::__get( $name )`
    pub fn magic_get<C: HookContext>(&self, ctx: &mut C, name: &str) -> Value {
        match name {
            "_show_split_view" => Value::Bool(self.show_split_view),
            "inline_diff_renderer" => Value::String(self.inline_diff_renderer.as_bytes().to_vec()),
            "_diff_threshold" => Value::Float(self.diff_threshold),
            _ => {
                do_action(
                    ctx,
                    "wp_trigger_error_always_run",
                    &[
                        Value::String(b"WP_Text_Diff_Renderer_Table::__get".to_vec()),
                        Value::String(
                            format!("The property `{name}` is not declared. Getting a dynamic property is deprecated since version 6.4.0! Instead, declare the property on the class.")
                                .into_bytes(),
                        ),
                        Value::Int(16384),
                    ],
                );
                Value::Null
            }
        }
    }

    /// `WP_Text_Diff_Renderer_Table::__set( $name, $value )`
    pub fn magic_set<C: HookContext>(&mut self, ctx: &mut C, name: &str, value: Value) {
        match name {
            "_show_split_view" => {
                self.show_split_view = value.to_bool();
                self.show_split_view_set = true;
            }
            "inline_diff_renderer" => {
                self.inline_diff_renderer =
                    String::from_utf8_lossy(&value.to_string_bytes()).into_owned();
                self.inline_diff_renderer_set = true;
            }
            "_diff_threshold" => {
                self.diff_threshold = value.to_float();
                self.diff_threshold_set = true;
            }
            _ => {
                do_action(
                    ctx,
                    "wp_trigger_error_always_run",
                    &[
                        Value::String(b"WP_Text_Diff_Renderer_Table::__set".to_vec()),
                        Value::String(
                            format!("The property `{name}` is not declared. Setting a dynamic property is deprecated since version 6.4.0! Instead, declare the property on the class.")
                                .into_bytes(),
                        ),
                        Value::Int(16384),
                    ],
                );
            }
        }
    }

    /// `WP_Text_Diff_Renderer_Table::__isset( $name )`
    pub fn magic_isset<C: HookContext>(&self, ctx: &mut C, name: &str) -> bool {
        match name {
            "_show_split_view" => self.show_split_view_set,
            "inline_diff_renderer" => self.inline_diff_renderer_set,
            "_diff_threshold" => self.diff_threshold_set,
            _ => {
                do_action(
                    ctx,
                    "wp_trigger_error_always_run",
                    &[
                        Value::String(b"WP_Text_Diff_Renderer_Table::__isset".to_vec()),
                        Value::String(
                            format!("The property `{name}` is not declared. Checking `isset()` on a dynamic property is deprecated since version 6.4.0! Instead, declare the property on the class.")
                                .into_bytes(),
                        ),
                        Value::Int(16384),
                    ],
                );
                false
            }
        }
    }

    /// `WP_Text_Diff_Renderer_Table::__unset( $name )`
    pub fn magic_unset<C: HookContext>(&mut self, ctx: &mut C, name: &str) {
        match name {
            "_show_split_view" => self.show_split_view_set = false,
            "inline_diff_renderer" => self.inline_diff_renderer_set = false,
            "_diff_threshold" => self.diff_threshold_set = false,
            _ => {
                do_action(
                    ctx,
                    "wp_trigger_error_always_run",
                    &[
                        Value::String(b"WP_Text_Diff_Renderer_Table::__unset".to_vec()),
                        Value::String(
                            format!("A property `{name}` is not declared. Unsetting a dynamic property is deprecated since version 6.4.0! Instead, declare the property on the class.")
                                .into_bytes(),
                        ),
                        Value::Int(16384),
                    ],
                );
            }
        }
    }
}
