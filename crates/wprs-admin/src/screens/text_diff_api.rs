//! Port of WordPress `wp-includes/Text/` diff classes:
//! - `Exception.php` (`Text_Exception`)
//! - `Diff.php` (`Text_Diff`, `Text_MappedDiff`, `Text_Diff_Op`, `Text_Diff_Op_copy`,
//!   `Text_Diff_Op_delete`, `Text_Diff_Op_add`, `Text_Diff_Op_change`)
//! - `Diff/Engine/native.php` (`Text_Diff_Engine_native`)
//! - `Diff/Engine/shell.php` (`Text_Diff_Engine_shell`)
//! - `Diff/Engine/string.php` (`Text_Diff_Engine_string`)
//! - `Diff/Engine/xdiff.php` (`Text_Diff_Engine_xdiff`)
//! - `Diff/Renderer.php` (`Text_Diff_Renderer`)
//! - `Diff/Renderer/inline.php` (`Text_Diff_Renderer_inline`)

#![allow(dead_code)]

use super::text_diff::{self, Op as CoreOp};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// wp-includes/Text/Exception.php — Text_Exception
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextException {
    pub message: String,
}

impl TextException {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for TextException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TextException {}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff.php — Text_Diff_Op & subclasses
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextDiffOp {
    Copy {
        orig: Vec<String>,
        final_: Vec<String>,
    },
    Delete {
        orig: Vec<String>,
    },
    Add {
        final_: Vec<String>,
    },
    Change {
        orig: Vec<String>,
        final_: Vec<String>,
    },
}

impl TextDiffOp {
    pub fn copy(orig: Vec<String>, final_: Option<Vec<String>>) -> Self {
        let f = final_.unwrap_or_else(|| orig.clone());
        Self::Copy { orig, final_: f }
    }

    pub fn copy_deprecated(orig: Vec<String>, final_: Option<Vec<String>>) -> Self {
        Self::copy(orig, final_)
    }

    pub fn delete(lines: Vec<String>) -> Self {
        Self::Delete { orig: lines }
    }

    pub fn delete_deprecated(lines: Vec<String>) -> Self {
        Self::delete(lines)
    }

    pub fn add(lines: Vec<String>) -> Self {
        Self::Add { final_: lines }
    }

    pub fn add_deprecated(lines: Vec<String>) -> Self {
        Self::add(lines)
    }

    pub fn change(orig: Vec<String>, final_: Vec<String>) -> Self {
        Self::Change { orig, final_ }
    }

    pub fn change_deprecated(orig: Vec<String>, final_: Vec<String>) -> Self {
        Self::change(orig, final_)
    }

    pub fn orig(&self) -> Option<&[String]> {
        match self {
            Self::Copy { orig, .. } | Self::Delete { orig } | Self::Change { orig, .. } => {
                Some(orig)
            }
            Self::Add { .. } => None,
        }
    }

    pub fn final_lines(&self) -> Option<&[String]> {
        match self {
            Self::Copy { final_, .. } | Self::Add { final_ } | Self::Change { final_, .. } => {
                Some(final_)
            }
            Self::Delete { .. } => None,
        }
    }

    /// Port of `Text_Diff_Op::norig`.
    pub fn norig(&self) -> usize {
        self.orig().map_or(0, |v| v.len())
    }

    /// Port of `Text_Diff_Op::nfinal`.
    pub fn nfinal(&self) -> usize {
        self.final_lines().map_or(0, |v| v.len())
    }

    /// Port of `Text_Diff_Op*::reverse`.
    pub fn reverse(&self) -> Self {
        match self {
            Self::Copy { orig, final_ } => Self::Copy {
                orig: final_.clone(),
                final_: orig.clone(),
            },
            Self::Delete { orig } => Self::Add {
                final_: orig.clone(),
            },
            Self::Add { final_ } => Self::Delete {
                orig: final_.clone(),
            },
            Self::Change { orig, final_ } => Self::Change {
                orig: final_.clone(),
                final_: orig.clone(),
            },
        }
    }

    fn kind_tag(&self) -> u8 {
        match self {
            Self::Copy { .. } => 0,
            Self::Delete { .. } => 1,
            Self::Add { .. } => 2,
            Self::Change { .. } => 3,
        }
    }
}

fn from_core_op(op: CoreOp) -> TextDiffOp {
    let to_strs = |lines: Vec<Vec<u8>>| -> Vec<String> {
        lines
            .into_iter()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .collect()
    };
    match op {
        CoreOp::Copy(lines) => {
            let s = to_strs(lines);
            TextDiffOp::copy(s, None)
        }
        CoreOp::Delete(lines) => TextDiffOp::delete(to_strs(lines)),
        CoreOp::Add(lines) => TextDiffOp::add(to_strs(lines)),
        CoreOp::Change(orig, fin) => TextDiffOp::change(to_strs(orig), to_strs(fin)),
    }
}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff/Engine/native.php — Text_Diff_Engine_native
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct TextDiffEngineNative;

impl TextDiffEngineNative {
    /// Port of `Text_Diff_Engine_native::diff` (uses `text_diff::text_diff` which implements
    /// `_diag`, `_lcsPos`, `_compareseq`, and `_shiftBoundaries`).
    pub fn diff(&self, from_lines: &[String], to_lines: &[String]) -> Vec<TextDiffOp> {
        let from_bytes: Vec<Vec<u8>> = from_lines.iter().map(|s| s.as_bytes().to_vec()).collect();
        let to_bytes: Vec<Vec<u8>> = to_lines.iter().map(|s| s.as_bytes().to_vec()).collect();
        text_diff::text_diff(&from_bytes, &to_bytes)
            .into_iter()
            .map(from_core_op)
            .collect()
    }
}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff/Engine/shell.php — Text_Diff_Engine_shell
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TextDiffEngineShell {
    pub diff_command: String,
}

impl Default for TextDiffEngineShell {
    fn default() -> Self {
        Self {
            diff_command: "diff".to_string(),
        }
    }
}

impl TextDiffEngineShell {
    /// Port of `Text_Diff_Engine_shell::_getLines`.
    pub fn get_lines(
        text_lines: &mut Vec<String>,
        line_no: &mut usize,
        end: Option<usize>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(end_line) = end
            && end_line > 0
        {
            while *line_no <= end_line && !text_lines.is_empty() {
                lines.push(text_lines.remove(0));
                *line_no += 1;
            }
        } else if !text_lines.is_empty() {
            lines.push(text_lines.remove(0));
            *line_no += 1;
        }
        lines
    }

    /// Port of `Text_Diff_Engine_shell::diff`.
    pub fn diff(&self, from_lines: &[String], to_lines: &[String]) -> Vec<TextDiffOp> {
        let from_trimmed: Vec<String> = from_lines
            .iter()
            .map(|l| TextDiff::trim_newlines(l))
            .collect();
        let to_trimmed: Vec<String> = to_lines
            .iter()
            .map(|l| TextDiff::trim_newlines(l))
            .collect();
        // Run system `diff` on temp files if available, falling back to native engine.
        let tmp = std::env::temp_dir();
        let pid = std::process::id();
        let f1 = tmp.join(format!("wprs_td_from_{pid}"));
        let f2 = tmp.join(format!("wprs_td_to_{pid}"));
        let ok = std::fs::write(&f1, from_trimmed.join("\n")).is_ok()
            && std::fs::write(&f2, to_trimmed.join("\n")).is_ok();
        if !ok {
            let _ = std::fs::remove_file(&f1);
            let _ = std::fs::remove_file(&f2);
            return TextDiffEngineNative.diff(&from_trimmed, &to_trimmed);
        }
        let output = std::process::Command::new(&self.diff_command)
            .arg(&f1)
            .arg(&f2)
            .output();
        let _ = std::fs::remove_file(&f1);
        let _ = std::fs::remove_file(&f2);
        let Ok(out) = output else {
            return TextDiffEngineNative.diff(&from_trimmed, &to_trimmed);
        };
        let diff_str = String::from_utf8_lossy(&out.stdout);
        if diff_str.is_empty() {
            return vec![TextDiffOp::copy(from_trimmed, None)];
        }
        let mut from_rem = from_trimmed;
        let mut to_rem = to_trimmed;
        let mut from_line_no: usize = 1;
        let mut to_line_no: usize = 1;
        let mut edits = Vec::new();

        for line in diff_str.lines() {
            if let Some((a1, a2, cmd, b1, b2)) = parse_normal_diff_header(line) {
                if cmd == 'a' {
                    from_line_no = from_line_no.saturating_sub(1);
                }
                if cmd == 'd' {
                    to_line_no = to_line_no.saturating_sub(1);
                }
                if from_line_no < a1 || to_line_no < b1 {
                    let c_from = Self::get_lines(&mut from_rem, &mut from_line_no, Some(a1 - 1));
                    let c_to = Self::get_lines(&mut to_rem, &mut to_line_no, Some(b1 - 1));
                    edits.push(TextDiffOp::copy(c_from, Some(c_to)));
                }
                match cmd {
                    'd' => {
                        let del = Self::get_lines(&mut from_rem, &mut from_line_no, a2);
                        edits.push(TextDiffOp::delete(del));
                        to_line_no += 1;
                    }
                    'c' => {
                        let del = Self::get_lines(&mut from_rem, &mut from_line_no, a2);
                        let add = Self::get_lines(&mut to_rem, &mut to_line_no, b2);
                        edits.push(TextDiffOp::change(del, add));
                    }
                    'a' => {
                        let add = Self::get_lines(&mut to_rem, &mut to_line_no, b2);
                        edits.push(TextDiffOp::add(add));
                        from_line_no += 1;
                    }
                    _ => {}
                }
            }
        }
        if !from_rem.is_empty() {
            let end_f = from_line_no + from_rem.len() - 1;
            let end_t = to_line_no + to_rem.len().saturating_sub(1);
            let c_from = Self::get_lines(&mut from_rem, &mut from_line_no, Some(end_f));
            let c_to = Self::get_lines(&mut to_rem, &mut to_line_no, Some(end_t));
            edits.push(TextDiffOp::copy(c_from, Some(c_to)));
        }
        edits
    }
}

type NormalDiffHeader = (usize, Option<usize>, char, usize, Option<usize>);

fn parse_normal_diff_header(line: &str) -> Option<NormalDiffHeader> {
    let cmd_pos = line.find(['a', 'd', 'c'])?;
    let cmd = line.as_bytes()[cmd_pos] as char;
    let lhs = &line[..cmd_pos];
    let rhs = &line[cmd_pos + 1..];
    let parse_range = |s: &str| -> Option<(usize, Option<usize>)> {
        if let Some((a, b)) = s.split_once(',') {
            Some((a.parse().ok()?, Some(b.parse().ok()?)))
        } else {
            Some((s.parse().ok()?, None))
        }
    };
    let (a1, a2) = parse_range(lhs)?;
    let (b1, b2) = parse_range(rhs)?;
    Some((a1, a2, cmd, b1, b2))
}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff/Engine/string.php — Text_Diff_Engine_string
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct TextDiffEngineString;

impl TextDiffEngineString {
    /// Port of `Text_Diff_Engine_string::diff`.
    pub fn diff(&self, diff: &str, mode: &str) -> Result<Vec<TextDiffOp>, TextException> {
        let lnbr = if diff.contains("\r\n") {
            "\r\n"
        } else if diff.contains('\r') {
            "\r"
        } else {
            "\n"
        };
        let mut owned = diff.to_string();
        if !owned.ends_with(lnbr) {
            owned.push_str(lnbr);
        }
        if mode != "autodetect" && mode != "context" && mode != "unified" {
            return Err(TextException::new("Type of diff is unsupported"));
        }
        let resolved_mode = if mode == "autodetect" {
            let ctx = owned.find("***");
            let uni = owned.find("---");
            match (ctx, uni) {
                (None, None) => {
                    return Err(TextException::new("Type of diff could not be detected"));
                }
                (Some(_), None) => "context",
                (None, Some(_)) => "unified",
                (Some(c), Some(u)) => {
                    if c < u {
                        "context"
                    } else {
                        "unified"
                    }
                }
            }
        } else {
            mode
        };

        let mut lines: Vec<String> = owned.split(lnbr).map(String::from).collect();
        if (resolved_mode == "context" && lines.first().is_some_and(|l| l.starts_with("***")))
            || (resolved_mode == "unified" && lines.first().is_some_and(|l| l.starts_with("---")))
        {
            if !lines.is_empty() {
                lines.remove(0);
            }
            if !lines.is_empty() {
                lines.remove(0);
            }
        }

        if resolved_mode == "context" {
            Ok(self.parse_context_diff(&lines))
        } else {
            Ok(self.parse_unified_diff(&lines))
        }
    }

    /// Port of `Text_Diff_Engine_string::parseUnifiedDiff`.
    pub fn parse_unified_diff(&self, diff: &[String]) -> Vec<TextDiffOp> {
        let mut edits = Vec::new();
        let end = diff.len().saturating_sub(1);
        let mut i = 0;
        while i < end {
            let first = diff[i].as_bytes().first().copied();
            match first {
                Some(b' ') => {
                    let mut d1 = Vec::new();
                    while i < end && diff[i].starts_with(' ') {
                        d1.push(diff[i][1..].to_string());
                        i += 1;
                    }
                    edits.push(TextDiffOp::copy(d1, None));
                }
                Some(b'+') => {
                    let mut d1 = Vec::new();
                    while i < end && diff[i].starts_with('+') {
                        d1.push(diff[i][1..].to_string());
                        i += 1;
                    }
                    edits.push(TextDiffOp::add(d1));
                }
                Some(b'-') => {
                    let mut d1 = Vec::new();
                    let mut d2 = Vec::new();
                    while i < end && diff[i].starts_with('-') {
                        d1.push(diff[i][1..].to_string());
                        i += 1;
                    }
                    while i < end && diff[i].starts_with('+') {
                        d2.push(diff[i][1..].to_string());
                        i += 1;
                    }
                    if d2.is_empty() {
                        edits.push(TextDiffOp::delete(d1));
                    } else {
                        edits.push(TextDiffOp::change(d1, d2));
                    }
                }
                _ => i += 1,
            }
        }
        edits
    }

    /// Port of `Text_Diff_Engine_string::parseContextDiff`.
    pub fn parse_context_diff(&self, diff: &[String]) -> Vec<TextDiffOp> {
        let mut edits = Vec::new();
        let (mut i, mut max_i, mut j, mut max_j) = (0usize, 0usize, 0usize, 0usize);
        let end = diff.len().saturating_sub(1);
        while i < end && j < end {
            while i >= max_i && j >= max_j {
                i = j;
                while i < end && diff[i].starts_with("***") {
                    i += 1;
                }
                max_i = i;
                while max_i < end && !diff[max_i].starts_with("---") {
                    max_i += 1;
                }
                j = max_i;
                while j < end && diff[j].starts_with("---") {
                    j += 1;
                }
                max_j = j;
                while max_j < end && !diff[max_j].starts_with("***") {
                    max_j += 1;
                }
                if i >= end || j >= end {
                    break;
                }
            }
            if i >= end || j >= end {
                break;
            }
            let slice_from_2 = |s: &str| -> String { s.get(2..).unwrap_or("").to_string() };
            let mut arr = Vec::new();
            while i < max_i && j < max_j && diff[i] == diff[j] {
                arr.push(slice_from_2(&diff[i]));
                i += 1;
                j += 1;
            }
            while i < max_i && max_j.saturating_sub(j) <= 1 {
                if !diff[i].is_empty() && !diff[i].starts_with(' ') {
                    break;
                }
                arr.push(slice_from_2(&diff[i]));
                i += 1;
            }
            while j < max_j && max_i.saturating_sub(i) <= 1 {
                if !diff[j].is_empty() && !diff[j].starts_with(' ') {
                    break;
                }
                arr.push(slice_from_2(&diff[j]));
                j += 1;
            }
            if !arr.is_empty() {
                edits.push(TextDiffOp::copy(arr, None));
            }
            if i < max_i {
                match diff[i].as_bytes().first().copied() {
                    Some(b'!') => {
                        let mut d1 = Vec::new();
                        let mut d2 = Vec::new();
                        while i < max_i && diff[i].starts_with('!') {
                            d1.push(slice_from_2(&diff[i]));
                            if j < max_j && diff[j].starts_with('!') {
                                d2.push(slice_from_2(&diff[j]));
                                j += 1;
                            }
                            i += 1;
                        }
                        edits.push(TextDiffOp::change(d1, d2));
                    }
                    Some(b'+') => {
                        let mut d1 = Vec::new();
                        while i < max_i && diff[i].starts_with('+') {
                            d1.push(slice_from_2(&diff[i]));
                            i += 1;
                        }
                        edits.push(TextDiffOp::add(d1));
                    }
                    Some(b'-') => {
                        let mut d1 = Vec::new();
                        while i < max_i && diff[i].starts_with('-') {
                            d1.push(slice_from_2(&diff[i]));
                            i += 1;
                        }
                        edits.push(TextDiffOp::delete(d1));
                    }
                    _ => {}
                }
            }
            if j < max_j {
                match diff[j].as_bytes().first().copied() {
                    Some(b'+') => {
                        let mut d2 = Vec::new();
                        while j < max_j && diff[j].starts_with('+') {
                            d2.push(slice_from_2(&diff[j]));
                            j += 1;
                        }
                        edits.push(TextDiffOp::add(d2));
                    }
                    Some(b'-') => {
                        let mut d2 = Vec::new();
                        while j < max_j && diff[j].starts_with('-') {
                            d2.push(slice_from_2(&diff[j]));
                            j += 1;
                        }
                        edits.push(TextDiffOp::delete(d2));
                    }
                    _ => {}
                }
            }
        }
        edits
    }
}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff/Engine/xdiff.php — Text_Diff_Engine_xdiff
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct TextDiffEngineXdiff;

impl TextDiffEngineXdiff {
    /// Port of `Text_Diff_Engine_xdiff::diff`.
    pub fn diff(&self, from_lines: &[String], to_lines: &[String]) -> Vec<TextDiffOp> {
        let native = TextDiffEngineNative.diff(from_lines, to_lines);
        let mut edits = Vec::new();
        for op in native {
            match op {
                TextDiffOp::Copy { orig, .. } => {
                    for l in orig {
                        edits.push(TextDiffOp::copy(vec![l], None));
                    }
                }
                TextDiffOp::Delete { orig } => {
                    for l in orig {
                        edits.push(TextDiffOp::delete(vec![l]));
                    }
                }
                TextDiffOp::Add { final_ } => {
                    for l in final_ {
                        edits.push(TextDiffOp::add(vec![l]));
                    }
                }
                TextDiffOp::Change { orig, final_ } => {
                    for l in orig {
                        edits.push(TextDiffOp::delete(vec![l]));
                    }
                    for l in final_ {
                        edits.push(TextDiffOp::add(vec![l]));
                    }
                }
            }
        }
        edits
    }
}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff.php — Text_Diff & Text_MappedDiff
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TextDiff {
    pub edits: Vec<TextDiffOp>,
}

impl TextDiff {
    /// Port of `Text_Diff::__construct`.
    pub fn new(engine: &str, from_lines: &[String], to_lines: &[String]) -> Self {
        let edits = match engine {
            "shell" => TextDiffEngineShell::default().diff(from_lines, to_lines),
            "xdiff" => TextDiffEngineXdiff.diff(from_lines, to_lines),
            _ => TextDiffEngineNative.diff(from_lines, to_lines),
        };
        Self { edits }
    }

    /// Port of `Text_Diff::__construct('string', [$diff, $mode])`.
    pub fn from_string(diff: &str, mode: &str) -> Result<Self, TextException> {
        let edits = TextDiffEngineString.diff(diff, mode)?;
        Ok(Self { edits })
    }

    /// Port of deprecated PHP4 constructor `Text_Diff::Text_Diff`.
    pub fn text_diff_deprecated(engine: &str, from_lines: &[String], to_lines: &[String]) -> Self {
        Self::new(engine, from_lines, to_lines)
    }

    /// Port of `Text_Diff::getDiff`.
    pub fn get_diff(&self) -> &[TextDiffOp] {
        &self.edits
    }

    /// Port of `Text_Diff::countAddedLines`.
    pub fn count_added_lines(&self) -> usize {
        self.edits
            .iter()
            .filter(|e| matches!(e, TextDiffOp::Add { .. } | TextDiffOp::Change { .. }))
            .map(TextDiffOp::nfinal)
            .sum()
    }

    /// Port of `Text_Diff::countDeletedLines`.
    pub fn count_deleted_lines(&self) -> usize {
        self.edits
            .iter()
            .filter(|e| matches!(e, TextDiffOp::Delete { .. } | TextDiffOp::Change { .. }))
            .map(TextDiffOp::norig)
            .sum()
    }

    /// Port of `Text_Diff::reverse`.
    pub fn reverse(&self) -> Self {
        Self {
            edits: self.edits.iter().map(TextDiffOp::reverse).collect(),
        }
    }

    /// Port of `Text_Diff::isEmpty`.
    pub fn is_empty(&self) -> bool {
        self.edits
            .iter()
            .all(|e| matches!(e, TextDiffOp::Copy { .. }))
    }

    /// Port of `Text_Diff::lcs`.
    pub fn lcs(&self) -> usize {
        self.edits
            .iter()
            .filter_map(|e| match e {
                TextDiffOp::Copy { orig, .. } => Some(orig.len()),
                _ => None,
            })
            .sum()
    }

    /// Port of `Text_Diff::getOriginal`.
    pub fn get_original(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for e in &self.edits {
            if let Some(orig) = e.orig() {
                lines.extend(orig.iter().cloned());
            }
        }
        lines
    }

    /// Port of `Text_Diff::getFinal`.
    pub fn get_final(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for e in &self.edits {
            if let Some(fin) = e.final_lines() {
                lines.extend(fin.iter().cloned());
            }
        }
        lines
    }

    /// Port of `Text_Diff::trimNewlines`.
    pub fn trim_newlines(line: &str) -> String {
        line.replace(['\n', '\r'], "")
    }

    /// Port of `Text_Diff::_getTempDir`.
    pub fn get_temp_dir() -> String {
        let mut s = std::env::temp_dir().to_string_lossy().into_owned();
        if !s.ends_with('/') {
            s.push('/');
        }
        s
    }

    /// Port of `Text_Diff::_check`.
    pub fn check(&self, from_lines: &[String], to_lines: &[String]) -> Result<bool, TextException> {
        if from_lines != self.get_original().as_slice() {
            return Err(TextException::new("Reconstructed original does not match"));
        }
        if to_lines != self.get_final().as_slice() {
            return Err(TextException::new("Reconstructed final does not match"));
        }
        let rev = self.reverse();
        if to_lines != rev.get_original().as_slice() {
            return Err(TextException::new("Reversed original does not match"));
        }
        if from_lines != rev.get_final().as_slice() {
            return Err(TextException::new("Reversed final does not match"));
        }
        let mut prev: Option<u8> = None;
        for e in &self.edits {
            let tag = e.kind_tag();
            if prev == Some(tag) {
                return Err(TextException::new("Edit sequence is non-optimal"));
            }
            prev = Some(tag);
        }
        Ok(true)
    }
}

#[derive(Debug, Clone)]
pub struct TextMappedDiff {
    pub diff: TextDiff,
}

impl TextMappedDiff {
    /// Port of `Text_MappedDiff::__construct`.
    pub fn new(
        from_lines: &[String],
        to_lines: &[String],
        mapped_from_lines: &[String],
        mapped_to_lines: &[String],
    ) -> Self {
        let mut base = TextDiff::new("auto", mapped_from_lines, mapped_to_lines);
        let (mut xi, mut yi) = (0usize, 0usize);
        for edit in &mut base.edits {
            match edit {
                TextDiffOp::Copy { orig, final_ } => {
                    let n_o = orig.len();
                    let n_f = final_.len();
                    *orig = from_lines[xi..xi + n_o].to_vec();
                    xi += n_o;
                    *final_ = to_lines[yi..yi + n_f].to_vec();
                    yi += n_f;
                }
                TextDiffOp::Delete { orig } => {
                    let n_o = orig.len();
                    *orig = from_lines[xi..xi + n_o].to_vec();
                    xi += n_o;
                }
                TextDiffOp::Add { final_ } => {
                    let n_f = final_.len();
                    *final_ = to_lines[yi..yi + n_f].to_vec();
                    yi += n_f;
                }
                TextDiffOp::Change { orig, final_ } => {
                    let n_o = orig.len();
                    let n_f = final_.len();
                    *orig = from_lines[xi..xi + n_o].to_vec();
                    xi += n_o;
                    *final_ = to_lines[yi..yi + n_f].to_vec();
                    yi += n_f;
                }
            }
        }
        Self { diff: base }
    }

    /// Port of deprecated PHP4 constructor `Text_MappedDiff::Text_MappedDiff`.
    pub fn text_mapped_diff_deprecated(
        from_lines: &[String],
        to_lines: &[String],
        mapped_from_lines: &[String],
        mapped_to_lines: &[String],
    ) -> Self {
        Self::new(from_lines, to_lines, mapped_from_lines, mapped_to_lines)
    }
}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff/Renderer.php — Text_Diff_Renderer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TextDiffRenderer {
    pub leading_context_lines: usize,
    pub trailing_context_lines: usize,
}

impl Default for TextDiffRenderer {
    fn default() -> Self {
        Self::new(0, 0)
    }
}

impl TextDiffRenderer {
    /// Port of `Text_Diff_Renderer::__construct`.
    pub fn new(leading_context_lines: usize, trailing_context_lines: usize) -> Self {
        Self {
            leading_context_lines,
            trailing_context_lines,
        }
    }

    /// Port of deprecated PHP4 constructor `Text_Diff_Renderer::Text_Diff_Renderer`.
    pub fn text_diff_renderer_deprecated(
        leading_context_lines: usize,
        trailing_context_lines: usize,
    ) -> Self {
        Self::new(leading_context_lines, trailing_context_lines)
    }

    /// Port of `Text_Diff_Renderer::getParams`.
    pub fn get_params(&self) -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        m.insert(
            "leading_context_lines".to_string(),
            self.leading_context_lines,
        );
        m.insert(
            "trailing_context_lines".to_string(),
            self.trailing_context_lines,
        );
        m
    }

    /// Port of `Text_Diff_Renderer::_startDiff`.
    pub fn start_diff(&self) -> String {
        String::new()
    }

    /// Port of `Text_Diff_Renderer::_endDiff`.
    pub fn end_diff(&self) -> String {
        String::new()
    }

    /// Port of `Text_Diff_Renderer::_blockHeader`.
    pub fn block_header(&self, xbeg: usize, xlen: usize, ybeg: usize, ylen: usize) -> String {
        let x_str = if xlen > 1 {
            format!("{xbeg},{}", xbeg + xlen - 1)
        } else if xlen == 0 {
            format!("{}", xbeg.saturating_sub(1))
        } else {
            format!("{xbeg}")
        };
        let y_str = if ylen > 1 {
            format!("{ybeg},{}", ybeg + ylen - 1)
        } else if xlen > 0 && ylen == 0 {
            format!("{}", ybeg.saturating_sub(1))
        } else {
            format!("{ybeg}")
        };
        let op = if xlen > 0 {
            if ylen > 0 { 'c' } else { 'd' }
        } else {
            'a'
        };
        format!("{x_str}{op}{y_str}")
    }

    /// Port of `Text_Diff_Renderer::_startBlock`.
    pub fn start_block(&self, header: &str) -> String {
        format!("{header}\n")
    }

    /// Port of `Text_Diff_Renderer::_endBlock`.
    pub fn end_block(&self) -> String {
        String::new()
    }

    /// Port of `Text_Diff_Renderer::_lines`.
    pub fn lines(&self, lines: &[String], prefix: &str) -> String {
        format!("{prefix}{}\n", lines.join(&format!("\n{prefix}")))
    }

    /// Port of `Text_Diff_Renderer::_context`.
    pub fn context(&self, lines: &[String]) -> String {
        self.lines(lines, "  ")
    }

    /// Port of `Text_Diff_Renderer::_added`.
    pub fn added(&self, lines: &[String]) -> String {
        self.lines(lines, "> ")
    }

    /// Port of `Text_Diff_Renderer::_deleted`.
    pub fn deleted(&self, lines: &[String]) -> String {
        self.lines(lines, "< ")
    }

    /// Port of `Text_Diff_Renderer::_changed`.
    pub fn changed(&self, orig: &[String], final_: &[String]) -> String {
        format!("{}---\n{}", self.deleted(orig), self.added(final_))
    }

    /// Port of `Text_Diff_Renderer::_block`.
    pub fn block(
        &self,
        xbeg: usize,
        xlen: usize,
        ybeg: usize,
        ylen: usize,
        edits: &[TextDiffOp],
    ) -> String {
        let mut output = self.start_block(&self.block_header(xbeg, xlen, ybeg, ylen));
        for edit in edits {
            match edit {
                TextDiffOp::Copy { orig, .. } => output.push_str(&self.context(orig)),
                TextDiffOp::Add { final_ } => output.push_str(&self.added(final_)),
                TextDiffOp::Delete { orig } => output.push_str(&self.deleted(orig)),
                TextDiffOp::Change { orig, final_ } => output.push_str(&self.changed(orig, final_)),
            }
        }
        output.push_str(&self.end_block());
        output
    }

    /// Port of `Text_Diff_Renderer::render`.
    pub fn render(&self, diff: &TextDiff) -> String {
        let (mut xi, mut yi) = (1usize, 1usize);
        let (mut x0, mut y0) = (1usize, 1usize);
        let mut block: Option<Vec<TextDiffOp>> = None;
        let mut context: Vec<String> = Vec::new();
        let nlead = self.leading_context_lines;
        let ntrail = self.trailing_context_lines;
        let mut output = self.start_diff();
        let diffs = diff.get_diff();

        for (i, edit) in diffs.iter().enumerate() {
            if let TextDiffOp::Copy { orig, .. } = edit {
                if let Some(ref mut blk) = block {
                    let keep = if i == diffs.len() - 1 {
                        ntrail
                    } else {
                        nlead + ntrail
                    };
                    if orig.len() <= keep {
                        blk.push(edit.clone());
                    } else {
                        if ntrail > 0 {
                            let ctx = orig[..ntrail].to_vec();
                            blk.push(TextDiffOp::copy(ctx, None));
                        }
                        output.push_str(&self.block(
                            x0,
                            ntrail + xi - x0,
                            y0,
                            ntrail + yi - y0,
                            blk,
                        ));
                        block = None;
                    }
                }
                context = orig.clone();
            } else {
                if block.is_none() {
                    let start = context.len().saturating_sub(nlead);
                    let ctx = context[start..].to_vec();
                    x0 = xi - ctx.len();
                    y0 = yi - ctx.len();
                    let mut blk = Vec::new();
                    if !ctx.is_empty() {
                        blk.push(TextDiffOp::copy(ctx, None));
                    }
                    block = Some(blk);
                }
                if let Some(ref mut blk) = block {
                    blk.push(edit.clone());
                }
            }
            if let Some(o) = edit.orig() {
                xi += o.len();
            }
            if let Some(f) = edit.final_lines() {
                yi += f.len();
            }
        }
        if let Some(ref blk) = block {
            output.push_str(&self.block(x0, xi - x0, y0, yi - y0, blk));
        }
        output.push_str(&self.end_diff());
        output
    }
}

// ---------------------------------------------------------------------------
// wp-includes/Text/Diff/Renderer/inline.php — Text_Diff_Renderer_inline
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct TextDiffRendererInline {
    pub leading_context_lines: usize,
    pub trailing_context_lines: usize,
    pub ins_prefix: String,
    pub ins_suffix: String,
    pub del_prefix: String,
    pub del_suffix: String,
    pub block_header: String,
    pub split_characters: bool,
    pub split_level: String,
}

impl Default for TextDiffRendererInline {
    fn default() -> Self {
        Self::new()
    }
}

impl TextDiffRendererInline {
    pub fn new() -> Self {
        Self {
            leading_context_lines: 10000,
            trailing_context_lines: 10000,
            ins_prefix: "<ins>".to_string(),
            ins_suffix: "</ins>".to_string(),
            del_prefix: "<del>".to_string(),
            del_suffix: "</del>".to_string(),
            block_header: String::new(),
            split_characters: false,
            split_level: "lines".to_string(),
        }
    }

    /// Port of `Text_Diff_Renderer_inline::_blockHeader`.
    pub fn block_header(&self, _xbeg: usize, _xlen: usize, _ybeg: usize, _ylen: usize) -> String {
        self.block_header.clone()
    }

    /// Port of `Text_Diff_Renderer_inline::_startBlock`.
    pub fn start_block(&self, header: &str) -> String {
        header.to_string()
    }

    /// Port of `Text_Diff_Renderer_inline::_encode`.
    pub fn encode(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    /// Port of `Text_Diff_Renderer_inline::_lines`.
    pub fn lines(&self, lines: &[String], encode: bool) -> String {
        let items: Vec<String> = if encode {
            lines.iter().map(|s| Self::encode(s)).collect()
        } else {
            lines.to_vec()
        };
        if self.split_level == "lines" {
            format!("{}\n", items.join("\n"))
        } else {
            items.join("")
        }
    }

    /// Port of `Text_Diff_Renderer_inline::_added`.
    pub fn added(&self, lines: &[String]) -> String {
        if lines.is_empty() {
            return String::new();
        }
        let mut items: Vec<String> = lines.iter().map(|s| Self::encode(s)).collect();
        items[0] = format!("{}{}", self.ins_prefix, items[0]);
        if let Some(last) = items.last_mut() {
            last.push_str(&self.ins_suffix);
        }
        self.lines(&items, false)
    }

    /// Port of `Text_Diff_Renderer_inline::_deleted`.
    pub fn deleted(&self, lines: &[String]) -> String {
        if lines.is_empty() {
            return String::new();
        }
        let mut items: Vec<String> = lines.iter().map(|s| Self::encode(s)).collect();
        items[0] = format!("{}{}", self.del_prefix, items[0]);
        if let Some(last) = items.last_mut() {
            last.push_str(&self.del_suffix);
        }
        self.lines(&items, false)
    }

    /// Port of `Text_Diff_Renderer_inline::_splitOnWords`.
    pub fn split_on_words(string: &str, newline_escape: &str) -> Vec<String> {
        let clean = string.replace('\0', "");
        let bytes = clean.as_bytes();
        let len = bytes.len();
        let mut pos = 0;
        let mut words = Vec::new();
        while pos < len {
            let mut spaces = 0;
            while pos + spaces < len
                && (bytes[pos + spaces] == b' ' || bytes[pos + spaces] == b'\n')
            {
                spaces += 1;
            }
            let mut nextpos = 0;
            while pos + spaces + nextpos < len
                && bytes[pos + spaces + nextpos] != b' '
                && bytes[pos + spaces + nextpos] != b'\n'
            {
                nextpos += 1;
            }
            let chunk = &clean[pos..pos + spaces + nextpos];
            words.push(chunk.replace('\n', newline_escape));
            pos += spaces + nextpos;
        }
        words
    }

    /// Port of `Text_Diff_Renderer_inline::_changed`.
    pub fn changed(&self, orig: &[String], final_: &[String]) -> String {
        if self.split_level == "characters" {
            return format!("{}{}", self.deleted(orig), self.added(final_));
        }
        if self.split_level == "words" {
            let mut o = orig.to_vec();
            let mut f = final_.to_vec();
            let mut prefix = String::new();
            while !o.is_empty() && !f.is_empty() && o[0].starts_with(' ') && f[0].starts_with(' ') {
                prefix.push(' ');
                o[0] = o[0][1..].to_string();
                f[0] = f[0][1..].to_string();
            }
            return format!("{prefix}{}{}", self.deleted(&o), self.added(&f));
        }
        let text1 = orig.join("\n");
        let text2 = final_.join("\n");
        let nl = "\0";
        let diff = if self.split_characters {
            let c1: Vec<String> = text1.chars().map(|c| c.to_string()).collect();
            let c2: Vec<String> = text2.chars().map(|c| c.to_string()).collect();
            TextDiff::new("native", &c1, &c2)
        } else {
            let w1 = Self::split_on_words(&text1, nl);
            let w2 = Self::split_on_words(&text2, nl);
            TextDiff::new("native", &w1, &w2)
        };
        let mut sub = self.clone();
        sub.split_level = if self.split_characters {
            "characters".to_string()
        } else {
            "words".to_string()
        };
        format!("{}\n", sub.render(&diff).replace(nl, "\n"))
    }

    /// Port of `Text_Diff_Renderer_inline::render`.
    pub fn render(&self, diff: &TextDiff) -> String {
        let mut output = String::new();
        let mut has_change = false;
        for edit in diff.get_diff() {
            if !matches!(edit, TextDiffOp::Copy { .. }) {
                has_change = true;
                break;
            }
        }
        if !has_change {
            return output;
        }
        output.push_str(&self.start_block(&self.block_header(1, 0, 1, 0)));
        for edit in diff.get_diff() {
            match edit {
                TextDiffOp::Copy { orig, .. } => output.push_str(&self.lines(orig, true)),
                TextDiffOp::Add { final_ } => output.push_str(&self.added(final_)),
                TextDiffOp::Delete { orig } => output.push_str(&self.deleted(orig)),
                TextDiffOp::Change { orig, final_ } => output.push_str(&self.changed(orig, final_)),
            }
        }
        output
    }
}
