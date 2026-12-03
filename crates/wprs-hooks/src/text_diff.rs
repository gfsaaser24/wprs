//! Port of `wp-includes/Text/` (`Text_Diff`, `Text_MappedDiff`, `Text_Diff_Op*`,
//! `Text_Diff_Engine_{native,string,shell,xdiff}`, `Text_Diff_Renderer`,
//! `Text_Diff_Renderer_inline`, `Text_Exception`).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::process::Command;

/// Rust port of `Text_Exception` (`wp-includes/Text/Exception.php`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextException(pub String);

impl fmt::Display for TextException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TextException {}

/// Rust port of `Text_Diff_Op` and its four concrete subclasses
/// (`Text_Diff_Op_copy`, `Text_Diff_Op_delete`, `Text_Diff_Op_add`, `Text_Diff_Op_change`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextDiffOp {
    Copy {
        orig: Vec<String>,
        final_lines: Vec<String>,
    },
    Delete {
        orig: Vec<String>,
    },
    Add {
        final_lines: Vec<String>,
    },
    Change {
        orig: Vec<String>,
        final_lines: Vec<String>,
    },
}

impl TextDiffOp {
    /// `Text_Diff_Op_copy::__construct( $orig, $final = false )`
    pub fn copy(orig: Vec<String>, final_lines: Option<Vec<String>>) -> Self {
        let final_lines = final_lines.unwrap_or_else(|| orig.clone());
        Self::Copy { orig, final_lines }
    }

    /// `Text_Diff_Op_delete::__construct( $lines )`
    pub fn delete(lines: Vec<String>) -> Self {
        Self::Delete { orig: lines }
    }

    /// `Text_Diff_Op_add::__construct( $lines )`
    pub fn add(lines: Vec<String>) -> Self {
        Self::Add { final_lines: lines }
    }

    /// `Text_Diff_Op_change::__construct( $orig, $final )`
    pub fn change(orig: Vec<String>, final_lines: Vec<String>) -> Self {
        Self::Change { orig, final_lines }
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
            Self::Copy { final_lines, .. }
            | Self::Add { final_lines }
            | Self::Change { final_lines, .. } => Some(final_lines),
            Self::Delete { .. } => None,
        }
    }

    /// `Text_Diff_Op::norig()`
    pub fn norig(&self) -> usize {
        self.orig().map_or(0, <[String]>::len)
    }

    /// `Text_Diff_Op::nfinal()`
    pub fn nfinal(&self) -> usize {
        self.final_lines().map_or(0, <[String]>::len)
    }

    /// `Text_Diff_Op::reverse()`
    pub fn reverse(&self) -> Self {
        match self {
            Self::Copy { orig, final_lines } => Self::Copy {
                orig: final_lines.clone(),
                final_lines: orig.clone(),
            },
            Self::Delete { orig } => Self::Add {
                final_lines: orig.clone(),
            },
            Self::Add { final_lines } => Self::Delete {
                orig: final_lines.clone(),
            },
            Self::Change { orig, final_lines } => Self::Change {
                orig: final_lines.clone(),
                final_lines: orig.clone(),
            },
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Copy { .. } => "copy",
            Self::Delete { .. } => "delete",
            Self::Add { .. } => "add",
            Self::Change { .. } => "change",
        }
    }
}

/// Rust port of `Text_Diff` (`wp-includes/Text/Diff.php`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDiff {
    pub edits: Vec<TextDiffOp>,
}

impl TextDiff {
    /// `Text_Diff::__construct( $engine, $params )`
    pub fn new(
        engine: &str,
        from_lines: &[String],
        to_lines: &[String],
    ) -> Result<Self, TextException> {
        let engine_name = if engine == "auto" {
            "native"
        } else {
            engine.rsplit('/').next().unwrap_or(engine)
        };
        let edits = match engine_name {
            "native" => TextDiffEngineNative::default().diff(from_lines, to_lines),
            "shell" => TextDiffEngineShell::default().diff(from_lines, to_lines)?,
            "xdiff" => TextDiffEngineXdiff.diff(from_lines, to_lines)?,
            other => {
                return Err(TextException(format!("Unknown diff engine: {other}")));
            }
        };
        Ok(Self { edits })
    }

    /// `new Text_Diff( 'string', array( $diff, $mode ) )`
    pub fn from_string_diff(diff: &str, mode: &str) -> Result<Self, TextException> {
        let edits = TextDiffEngineString.diff(diff, mode)?;
        Ok(Self { edits })
    }

    pub fn from_edits(edits: Vec<TextDiffOp>) -> Self {
        Self { edits }
    }

    /// `Text_Diff::getDiff()`
    pub fn get_diff(&self) -> &[TextDiffOp] {
        &self.edits
    }

    /// `Text_Diff::countAddedLines()`
    pub fn count_added_lines(&self) -> usize {
        self.edits
            .iter()
            .filter(|e| matches!(e, TextDiffOp::Add { .. } | TextDiffOp::Change { .. }))
            .map(TextDiffOp::nfinal)
            .sum()
    }

    /// `Text_Diff::countDeletedLines()`
    pub fn count_deleted_lines(&self) -> usize {
        self.edits
            .iter()
            .filter(|e| matches!(e, TextDiffOp::Delete { .. } | TextDiffOp::Change { .. }))
            .map(TextDiffOp::norig)
            .sum()
    }

    /// `Text_Diff::reverse()`
    pub fn reverse(&self) -> Self {
        Self {
            edits: self.edits.iter().map(TextDiffOp::reverse).collect(),
        }
    }

    /// `Text_Diff::isEmpty()`
    pub fn is_empty(&self) -> bool {
        self.edits
            .iter()
            .all(|e| matches!(e, TextDiffOp::Copy { .. }))
    }

    /// `Text_Diff::lcs()`
    pub fn lcs(&self) -> usize {
        self.edits
            .iter()
            .filter_map(|e| match e {
                TextDiffOp::Copy { orig, .. } => Some(orig.len()),
                _ => None,
            })
            .sum()
    }

    /// `Text_Diff::getOriginal()`
    pub fn get_original(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for edit in &self.edits {
            if let Some(orig) = edit.orig()
                && !orig.is_empty()
            {
                lines.extend(orig.iter().cloned());
            }
        }
        lines
    }

    /// `Text_Diff::getFinal()`
    pub fn get_final(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for edit in &self.edits {
            if let Some(fin) = edit.final_lines()
                && !fin.is_empty()
            {
                lines.extend(fin.iter().cloned());
            }
        }
        lines
    }

    /// `Text_Diff::trimNewlines( &$line, $key )`
    pub fn trim_newlines(line: &mut String) {
        line.retain(|c| c != '\n' && c != '\r');
    }

    /// `Text_Diff::_getTempDir()`
    pub fn get_temp_dir() -> String {
        let mut s = std::env::temp_dir().to_string_lossy().into_owned();
        if !s.ends_with('/') {
            s.push('/');
        }
        s
    }

    /// `Text_Diff::_check( $from_lines, $to_lines )`
    pub fn check(&self, from_lines: &[String], to_lines: &[String]) -> Result<bool, TextException> {
        if from_lines != self.get_original().as_slice() {
            return Err(TextException(
                "Reconstructed original does not match".to_string(),
            ));
        }
        if to_lines != self.get_final().as_slice() {
            return Err(TextException(
                "Reconstructed final does not match".to_string(),
            ));
        }
        let rev = self.reverse();
        if to_lines != rev.get_original().as_slice() {
            return Err(TextException(
                "Reversed original does not match".to_string(),
            ));
        }
        if from_lines != rev.get_final().as_slice() {
            return Err(TextException("Reversed final does not match".to_string()));
        }
        let mut prev_kind: Option<&'static str> = None;
        for edit in &self.edits {
            let k = edit.kind();
            if prev_kind == Some(k) {
                return Err(TextException("Edit sequence is non-optimal".to_string()));
            }
            prev_kind = Some(k);
        }
        Ok(true)
    }
}

/// Rust port of `Text_MappedDiff` (`wp-includes/Text/Diff.php`).
pub struct TextMappedDiff;

impl TextMappedDiff {
    /// `Text_MappedDiff::__construct( $from_lines, $to_lines, $mapped_from_lines, $mapped_to_lines )`
    #[allow(clippy::new_ret_no_self)]
    pub fn new(
        from_lines: &[String],
        to_lines: &[String],
        mapped_from_lines: &[String],
        mapped_to_lines: &[String],
    ) -> Result<TextDiff, TextException> {
        assert_eq!(from_lines.len(), mapped_from_lines.len());
        assert_eq!(to_lines.len(), mapped_to_lines.len());

        let mut diff = TextDiff::new("auto", mapped_from_lines, mapped_to_lines)?;
        let mut xi = 0usize;
        let mut yi = 0usize;
        for edit in &mut diff.edits {
            match edit {
                TextDiffOp::Copy { orig, final_lines }
                | TextDiffOp::Change { orig, final_lines } => {
                    let olen = orig.len();
                    *orig = from_lines[xi..xi + olen].to_vec();
                    xi += olen;
                    let flen = final_lines.len();
                    *final_lines = to_lines[yi..yi + flen].to_vec();
                    yi += flen;
                }
                TextDiffOp::Delete { orig } => {
                    let olen = orig.len();
                    *orig = from_lines[xi..xi + olen].to_vec();
                    xi += olen;
                }
                TextDiffOp::Add { final_lines } => {
                    let flen = final_lines.len();
                    *final_lines = to_lines[yi..yi + flen].to_vec();
                    yi += flen;
                }
            }
        }
        Ok(diff)
    }
}

/// Rust port of `Text_Diff_Engine_native` (`wp-includes/Text/Diff/Engine/native.php`).
#[derive(Debug, Default)]
pub struct TextDiffEngineNative {
    pub xchanged: Vec<bool>,
    pub ychanged: Vec<bool>,
    pub xv: Vec<String>,
    pub yv: Vec<String>,
    pub xind: Vec<usize>,
    pub yind: Vec<usize>,
    pub seq: Vec<isize>,
    pub in_seq: HashMap<isize, bool>,
    pub lcs: usize,
}

impl TextDiffEngineNative {
    fn seq_at(&self, i: usize) -> isize {
        self.seq.get(i).copied().unwrap_or(0)
    }

    fn set_seq(&mut self, i: usize, val: isize) {
        if self.seq.len() <= i {
            self.seq.resize(i + 1, 0);
        }
        self.seq[i] = val;
    }

    /// `Text_Diff_Engine_native::diff( $from_lines, $to_lines )`
    pub fn diff(&mut self, from_lines: &[String], to_lines: &[String]) -> Vec<TextDiffOp> {
        let from_lines: Vec<String> = from_lines
            .iter()
            .map(|s| {
                let mut t = s.clone();
                TextDiff::trim_newlines(&mut t);
                t
            })
            .collect();
        let to_lines: Vec<String> = to_lines
            .iter()
            .map(|s| {
                let mut t = s.clone();
                TextDiff::trim_newlines(&mut t);
                t
            })
            .collect();

        let n_from = from_lines.len();
        let n_to = to_lines.len();

        self.xchanged = vec![false; n_from];
        self.ychanged = vec![false; n_to];
        self.xv.clear();
        self.yv.clear();
        self.xind.clear();
        self.yind.clear();
        self.seq.clear();
        self.in_seq.clear();
        self.lcs = 0;

        // Skip leading common lines.
        let mut skip = 0usize;
        while skip < n_from && skip < n_to {
            if from_lines[skip] != to_lines[skip] {
                break;
            }
            self.xchanged[skip] = false;
            self.ychanged[skip] = false;
            skip += 1;
        }

        // Skip trailing common lines.
        let mut xi_s = n_from as isize;
        let mut yi_s = n_to as isize;
        let mut endskip = 0usize;
        loop {
            xi_s -= 1;
            yi_s -= 1;
            if xi_s <= skip as isize || yi_s <= skip as isize {
                break;
            }
            if from_lines[xi_s as usize] != to_lines[yi_s as usize] {
                break;
            }
            self.xchanged[xi_s as usize] = false;
            self.ychanged[yi_s as usize] = false;
            endskip += 1;
        }

        // Ignore lines which do not exist in both files.
        let mut xhash: HashMap<&str, bool> = HashMap::new();
        for line in &from_lines[skip..n_from - endskip] {
            xhash.insert(line.as_str(), true);
        }
        let mut yhash: HashMap<&str, bool> = HashMap::new();
        for (yi, line) in to_lines.iter().enumerate().take(n_to - endskip).skip(skip) {
            if !xhash.contains_key(line.as_str()) {
                self.ychanged[yi] = true;
                continue;
            }
            self.ychanged[yi] = false;
            yhash.insert(line.as_str(), true);
            self.yv.push(line.clone());
            self.yind.push(yi);
        }
        for (xi, line) in from_lines
            .iter()
            .enumerate()
            .take(n_from - endskip)
            .skip(skip)
        {
            if !yhash.contains_key(line.as_str()) {
                self.xchanged[xi] = true;
                continue;
            }
            self.xchanged[xi] = false;
            self.xv.push(line.clone());
            self.xind.push(xi);
        }

        // Find the LCS.
        self.compareseq(0, self.xv.len(), 0, self.yv.len());

        // Merge edits when possible.
        let mut xc = std::mem::take(&mut self.xchanged);
        let mut yc = std::mem::take(&mut self.ychanged);
        Self::shift_boundaries(&from_lines, &mut xc, &yc);
        Self::shift_boundaries(&to_lines, &mut yc, &xc);
        self.xchanged = xc;
        self.ychanged = yc;

        // Compute edit operations.
        let mut edits = Vec::new();
        let mut xi = 0usize;
        let mut yi = 0usize;
        while xi < n_from || yi < n_to {
            let mut copy = Vec::new();
            while xi < n_from && yi < n_to && !self.xchanged[xi] && !self.ychanged[yi] {
                copy.push(from_lines[xi].clone());
                xi += 1;
                yi += 1;
            }
            if !copy.is_empty() {
                edits.push(TextDiffOp::copy(copy, None));
            }

            let mut delete = Vec::new();
            while xi < n_from && self.xchanged[xi] {
                delete.push(from_lines[xi].clone());
                xi += 1;
            }
            let mut add = Vec::new();
            while yi < n_to && self.ychanged[yi] {
                add.push(to_lines[yi].clone());
                yi += 1;
            }

            if !delete.is_empty() && !add.is_empty() {
                edits.push(TextDiffOp::change(delete, add));
            } else if !delete.is_empty() {
                edits.push(TextDiffOp::delete(delete));
            } else if !add.is_empty() {
                edits.push(TextDiffOp::add(add));
            }
        }
        edits
    }

    /// `Text_Diff_Engine_native::_diag( $xoff, $xlim, $yoff, $ylim, $nchunks )`
    pub fn diag(
        &mut self,
        mut xoff: usize,
        mut xlim: usize,
        mut yoff: usize,
        mut ylim: usize,
        nchunks: usize,
    ) -> (usize, Vec<(usize, usize)>) {
        let mut flip = false;
        if xlim - xoff > ylim - yoff {
            flip = true;
            std::mem::swap(&mut xoff, &mut yoff);
            std::mem::swap(&mut xlim, &mut ylim);
        }

        let mut ymatches: HashMap<String, Vec<usize>> = HashMap::new();
        if flip {
            for i in (yoff..ylim).rev() {
                ymatches.entry(self.xv[i].clone()).or_default().push(i);
            }
        } else {
            for i in (yoff..ylim).rev() {
                ymatches.entry(self.yv[i].clone()).or_default().push(i);
            }
        }

        self.lcs = 0;
        self.set_seq(0, yoff as isize - 1);
        self.in_seq.clear();
        let mut ymids: Vec<Vec<isize>> = vec![vec![0; nchunks]; 1];

        let numer = xlim - xoff + nchunks - 1;
        let mut x = xoff;
        for chunk in 0..nchunks {
            if chunk > 0 {
                if ymids.len() <= self.lcs {
                    ymids.resize(self.lcs + 1, vec![0; nchunks]);
                }
                for (i, row) in ymids.iter_mut().enumerate().take(self.lcs + 1) {
                    if row.len() < chunk {
                        row.resize(chunk, 0);
                    }
                    row[chunk - 1] = self.seq_at(i);
                }
            }

            let x1 = xoff + (numer + (xlim - xoff) * chunk) / nchunks;
            while x < x1 {
                let line = if flip { &self.yv[x] } else { &self.xv[x] };
                let Some(matches) = ymatches.get(line) else {
                    x += 1;
                    continue;
                };
                let mut idx = 0usize;
                let mut k = 0usize;
                while idx < matches.len() {
                    let y = matches[idx];
                    if y == 0 {
                        // Matches PHP's `while ($y = current($matches))` falsy-zero behavior.
                        break;
                    }
                    if !self.in_seq.get(&(y as isize)).copied().unwrap_or(false) {
                        k = self.lcs_pos(y as isize);
                        if ymids.len() <= k {
                            ymids.resize(k + 1, vec![0; nchunks]);
                        }
                        ymids[k] = ymids[k - 1].clone();
                        break;
                    }
                    idx += 1;
                }
                while idx < matches.len() {
                    let y = matches[idx];
                    if y == 0 {
                        break;
                    }
                    let yi = y as isize;
                    if yi > self.seq_at(k - 1) {
                        let prev = self.seq_at(k);
                        self.in_seq.insert(prev, false);
                        self.set_seq(k, yi);
                        self.in_seq.insert(yi, true);
                    } else if !self.in_seq.get(&yi).copied().unwrap_or(false) {
                        k = self.lcs_pos(yi);
                        if ymids.len() <= k {
                            ymids.resize(k + 1, vec![0; nchunks]);
                        }
                        ymids[k] = ymids[k - 1].clone();
                    }
                    idx += 1;
                }
                x += 1;
            }
        }

        let mut seps = Vec::with_capacity(nchunks + 1);
        seps.push(if flip { (yoff, xoff) } else { (xoff, yoff) });
        let ymid = ymids.get(self.lcs).cloned().unwrap_or_default();
        for n in 0..nchunks.saturating_sub(1) {
            let x1 = xoff + (numer + (xlim - xoff) * n) / nchunks;
            let y1 = (ymid.get(n).copied().unwrap_or(0) + 1) as usize;
            seps.push(if flip { (y1, x1) } else { (x1, y1) });
        }
        seps.push(if flip { (ylim, xlim) } else { (xlim, ylim) });
        (self.lcs, seps)
    }

    /// `Text_Diff_Engine_native::_lcsPos( $ypos )`
    pub fn lcs_pos(&mut self, ypos: isize) -> usize {
        let mut end = self.lcs;
        if end == 0 || ypos > self.seq_at(end) {
            self.lcs += 1;
            let idx = self.lcs;
            self.set_seq(idx, ypos);
            self.in_seq.insert(ypos, true);
            return idx;
        }

        let mut beg = 1usize;
        while beg < end {
            let mid = (beg + end) / 2;
            if ypos > self.seq_at(mid) {
                beg = mid + 1;
            } else {
                end = mid;
            }
        }
        let prev = self.seq_at(end);
        self.in_seq.insert(prev, false);
        self.set_seq(end, ypos);
        self.in_seq.insert(ypos, true);
        end
    }

    /// `Text_Diff_Engine_native::_compareseq( $xoff, $xlim, $yoff, $ylim )`
    pub fn compareseq(
        &mut self,
        mut xoff: usize,
        mut xlim: usize,
        mut yoff: usize,
        mut ylim: usize,
    ) {
        while xoff < xlim && yoff < ylim && self.xv[xoff] == self.yv[yoff] {
            xoff += 1;
            yoff += 1;
        }
        while xlim > xoff && ylim > yoff && self.xv[xlim - 1] == self.yv[ylim - 1] {
            xlim -= 1;
            ylim -= 1;
        }

        let (lcs, seps) = if xoff == xlim || yoff == ylim {
            (0, Vec::new())
        } else {
            let nchunks = (xlim - xoff).min(ylim - yoff).min(7) + 1;
            self.diag(xoff, xlim, yoff, ylim, nchunks)
        };

        if lcs == 0 {
            for y in yoff..ylim {
                self.ychanged[self.yind[y]] = true;
            }
            for x in xoff..xlim {
                self.xchanged[self.xind[x]] = true;
            }
        } else {
            for pair in seps.windows(2) {
                let pt1 = pair[0];
                let pt2 = pair[1];
                self.compareseq(pt1.0, pt2.0, pt1.1, pt2.1);
            }
        }
    }

    /// `Text_Diff_Engine_native::_shiftBoundaries( $lines, &$changed, $other_changed )`
    pub fn shift_boundaries(lines: &[String], changed: &mut [bool], other_changed: &[bool]) {
        let mut i = 0usize;
        let mut j = 0usize;
        let len = lines.len();
        let other_len = other_changed.len();

        loop {
            while j < other_len && other_changed[j] {
                j += 1;
            }
            while i < len && !changed[i] {
                i += 1;
                j += 1;
                while j < other_len && other_changed[j] {
                    j += 1;
                }
            }
            if i == len {
                break;
            }
            let mut start = i;
            i += 1;
            while i < len && changed[i] {
                i += 1;
            }

            let mut corresponding;
            loop {
                let runlength = i - start;

                while start > 0 && lines[start - 1] == lines[i - 1] {
                    start -= 1;
                    changed[start] = true;
                    i -= 1;
                    changed[i] = false;
                    while start > 0 && changed[start - 1] {
                        start -= 1;
                    }
                    j -= 1;
                    while other_changed[j] {
                        j -= 1;
                    }
                }

                corresponding = if j < other_len { i } else { len };

                while i < len && lines[start] == lines[i] {
                    changed[start] = false;
                    start += 1;
                    changed[i] = true;
                    i += 1;
                    while i < len && changed[i] {
                        i += 1;
                    }
                    j += 1;
                    if j < other_len && other_changed[j] {
                        corresponding = i;
                        while j < other_len && other_changed[j] {
                            j += 1;
                        }
                    }
                }

                if runlength == i - start {
                    break;
                }
            }

            while corresponding < i {
                start -= 1;
                changed[start] = true;
                i -= 1;
                changed[i] = false;
                j -= 1;
                while other_changed[j] {
                    j -= 1;
                }
            }
        }
    }
}

/// Rust port of `Text_Diff_Engine_string` (`wp-includes/Text/Diff/Engine/string.php`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TextDiffEngineString;

impl TextDiffEngineString {
    /// `Text_Diff_Engine_string::diff( $diff, $mode = 'autodetect' )`
    pub fn diff(&self, diff: &str, mode: &str) -> Result<Vec<TextDiffOp>, TextException> {
        let lnbr = if diff.contains("\r\n") {
            "\r\n"
        } else if diff.contains('\r') {
            "\r"
        } else {
            "\n"
        };

        let mut content = diff.to_string();
        if !content.ends_with(lnbr) {
            content.push_str(lnbr);
        }

        if mode != "autodetect" && mode != "context" && mode != "unified" {
            return Err(TextException("Type of diff is unsupported".to_string()));
        }

        let resolved_mode = if mode == "autodetect" {
            let context = content.find("***");
            let unified = content.find("---");
            match (context, unified) {
                (None, None) => {
                    return Err(TextException(
                        "Type of diff could not be detected".to_string(),
                    ));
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

        let mut lines: Vec<String> = content.split(lnbr).map(str::to_string).collect();
        if !lines.is_empty()
            && ((resolved_mode == "context" && lines[0].starts_with("***"))
                || (resolved_mode == "unified" && lines[0].starts_with("---")))
        {
            lines.remove(0);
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

    /// `Text_Diff_Engine_string::parseUnifiedDiff( $diff )`
    pub fn parse_unified_diff(&self, diff: &[String]) -> Vec<TextDiffOp> {
        let mut edits = Vec::new();
        let end = diff.len().saturating_sub(1);
        let mut i = 0usize;
        while i < end {
            let mut diff1 = Vec::new();
            match diff[i].as_bytes().first().copied() {
                Some(b' ') => {
                    loop {
                        diff1.push(diff[i][1..].to_string());
                        i += 1;
                        if i >= end || !diff[i].starts_with(' ') {
                            break;
                        }
                    }
                    edits.push(TextDiffOp::copy(diff1, None));
                }
                Some(b'+') => {
                    loop {
                        diff1.push(diff[i][1..].to_string());
                        i += 1;
                        if i >= end || !diff[i].starts_with('+') {
                            break;
                        }
                    }
                    edits.push(TextDiffOp::add(diff1));
                }
                Some(b'-') => {
                    let mut diff2 = Vec::new();
                    loop {
                        diff1.push(diff[i][1..].to_string());
                        i += 1;
                        if i >= end || !diff[i].starts_with('-') {
                            break;
                        }
                    }
                    while i < end && diff[i].starts_with('+') {
                        diff2.push(diff[i][1..].to_string());
                        i += 1;
                    }
                    if diff2.is_empty() {
                        edits.push(TextDiffOp::delete(diff1));
                    } else {
                        edits.push(TextDiffOp::change(diff1, diff2));
                    }
                }
                _ => {
                    i += 1;
                }
            }
        }
        edits
    }

    /// `Text_Diff_Engine_string::parseContextDiff( &$diff )`
    pub fn parse_context_diff(&self, diff: &[String]) -> Vec<TextDiffOp> {
        let mut edits = Vec::new();
        let mut i = 0usize;
        let mut max_i = 0usize;
        let mut j = 0usize;
        let mut max_j = 0usize;
        let end = diff.len().saturating_sub(1);

        let sub2 = |s: &str| -> String {
            if s.len() >= 2 {
                s[2..].to_string()
            } else {
                String::new()
            }
        };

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
                if i >= end && j >= end {
                    break;
                }
            }

            let mut arr = Vec::new();
            while i < max_i && j < max_j && diff[i] == diff[j] {
                arr.push(sub2(&diff[i]));
                i += 1;
                j += 1;
            }
            while i < max_i && max_j.saturating_sub(j) <= 1 {
                if !diff[i].is_empty() && !diff[i].starts_with(' ') {
                    break;
                }
                arr.push(sub2(&diff[i]));
                i += 1;
            }
            while j < max_j && max_i.saturating_sub(i) <= 1 {
                if !diff[j].is_empty() && !diff[j].starts_with(' ') {
                    break;
                }
                arr.push(sub2(&diff[j]));
                j += 1;
            }
            if !arr.is_empty() {
                edits.push(TextDiffOp::copy(arr, None));
            }

            if i < max_i {
                let mut diff1 = Vec::new();
                match diff[i].as_bytes().first().copied() {
                    Some(b'!') => {
                        let mut diff2 = Vec::new();
                        loop {
                            diff1.push(sub2(&diff[i]));
                            if j < max_j && diff[j].starts_with('!') {
                                diff2.push(sub2(&diff[j]));
                                j += 1;
                            }
                            i += 1;
                            if i >= max_i || !diff[i].starts_with('!') {
                                break;
                            }
                        }
                        edits.push(TextDiffOp::change(diff1, diff2));
                    }
                    Some(b'+') => {
                        loop {
                            diff1.push(sub2(&diff[i]));
                            i += 1;
                            if i >= max_i || !diff[i].starts_with('+') {
                                break;
                            }
                        }
                        edits.push(TextDiffOp::add(diff1));
                    }
                    Some(b'-') => {
                        loop {
                            diff1.push(sub2(&diff[i]));
                            i += 1;
                            if i >= max_i || !diff[i].starts_with('-') {
                                break;
                            }
                        }
                        edits.push(TextDiffOp::delete(diff1));
                    }
                    _ => {}
                }
            }

            if j < max_j {
                let mut diff2 = Vec::new();
                match diff[j].as_bytes().first().copied() {
                    Some(b'+') => {
                        loop {
                            diff2.push(sub2(&diff[j]));
                            j += 1;
                            if j >= max_j || !diff[j].starts_with('+') {
                                break;
                            }
                        }
                        edits.push(TextDiffOp::add(diff2));
                    }
                    Some(b'-') => {
                        loop {
                            diff2.push(sub2(&diff[j]));
                            j += 1;
                            if j >= max_j || !diff[j].starts_with('-') {
                                break;
                            }
                        }
                        edits.push(TextDiffOp::delete(diff2));
                    }
                    _ => {}
                }
            }
        }
        edits
    }
}

/// Rust port of `Text_Diff_Engine_shell` (`wp-includes/Text/Diff/Engine/shell.php`).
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
    /// `Text_Diff_Engine_shell::diff( $from_lines, $to_lines )`
    pub fn diff(
        &self,
        from_lines: &[String],
        to_lines: &[String],
    ) -> Result<Vec<TextDiffOp>, TextException> {
        let mut from_q: VecDeque<String> = from_lines
            .iter()
            .map(|s| {
                let mut t = s.clone();
                TextDiff::trim_newlines(&mut t);
                t
            })
            .collect();
        let mut to_q: VecDeque<String> = to_lines
            .iter()
            .map(|s| {
                let mut t = s.clone();
                TextDiff::trim_newlines(&mut t);
                t
            })
            .collect();

        let tmp = TextDiff::get_temp_dir();
        let pid = std::process::id();
        let from_path = format!("{tmp}wprs_td_from_{pid}");
        let to_path = format!("{tmp}wprs_td_to_{pid}");
        let from_body = from_q.iter().cloned().collect::<Vec<_>>().join("\n");
        let to_body = to_q.iter().cloned().collect::<Vec<_>>().join("\n");
        std::fs::write(&from_path, &from_body).map_err(|e| TextException(e.to_string()))?;
        std::fs::write(&to_path, &to_body).map_err(|e| TextException(e.to_string()))?;

        let output = Command::new(&self.diff_command)
            .arg(&from_path)
            .arg(&to_path)
            .output();
        let _ = std::fs::remove_file(&from_path);
        let _ = std::fs::remove_file(&to_path);

        let out = output.map_err(|e| TextException(e.to_string()))?;
        let diff_str = String::from_utf8_lossy(&out.stdout);
        if diff_str.is_empty() {
            return Ok(vec![TextDiffOp::copy(from_q.into_iter().collect(), None)]);
        }

        let mut from_line_no = 1usize;
        let mut to_line_no = 1usize;
        let mut edits = Vec::new();

        for line in diff_str.lines() {
            let Some((m1, m2, op, m4, m5)) = parse_shell_diff_header(line) else {
                continue;
            };
            if op == 'a' {
                from_line_no = from_line_no.saturating_sub(1);
            }
            if op == 'd' {
                to_line_no = to_line_no.saturating_sub(1);
            }

            if from_line_no < m1 || to_line_no < m4 {
                let copied_from =
                    Self::get_lines(&mut from_q, &mut from_line_no, m1.checked_sub(1));
                let copied_to = Self::get_lines(&mut to_q, &mut to_line_no, m4.checked_sub(1));
                edits.push(TextDiffOp::copy(copied_from, Some(copied_to)));
            }

            match op {
                'd' => {
                    let del = Self::get_lines(&mut from_q, &mut from_line_no, m2);
                    edits.push(TextDiffOp::delete(del));
                    to_line_no += 1;
                }
                'c' => {
                    let del = Self::get_lines(&mut from_q, &mut from_line_no, m2);
                    let add = Self::get_lines(&mut to_q, &mut to_line_no, m5);
                    edits.push(TextDiffOp::change(del, add));
                }
                'a' => {
                    let add = Self::get_lines(&mut to_q, &mut to_line_no, m5);
                    edits.push(TextDiffOp::add(add));
                    from_line_no += 1;
                }
                _ => {}
            }
        }

        if !from_q.is_empty() {
            let fend = from_line_no + from_q.len() - 1;
            let tend = to_line_no + to_q.len() - 1;
            let copied_from = Self::get_lines(&mut from_q, &mut from_line_no, Some(fend));
            let copied_to = Self::get_lines(&mut to_q, &mut to_line_no, Some(tend));
            edits.push(TextDiffOp::copy(copied_from, Some(copied_to)));
        }

        Ok(edits)
    }

    /// `Text_Diff_Engine_shell::_getLines( &$text_lines, &$line_no, $end = false )`
    pub fn get_lines(
        text_lines: &mut VecDeque<String>,
        line_no: &mut usize,
        end: Option<usize>,
    ) -> Vec<String> {
        if let Some(end_no) = end.filter(|&e| e > 0) {
            let mut lines = Vec::new();
            while *line_no <= end_no {
                if let Some(l) = text_lines.pop_front() {
                    lines.push(l);
                }
                *line_no += 1;
            }
            lines
        } else {
            let l = text_lines.pop_front().unwrap_or_default();
            *line_no += 1;
            vec![l]
        }
    }
}

type ShellDiffHeader = (usize, Option<usize>, char, usize, Option<usize>);

fn parse_shell_diff_header(line: &str) -> Option<ShellDiffHeader> {
    let bytes = line.as_bytes();
    let op_idx = bytes
        .iter()
        .position(|&b| b == b'a' || b == b'd' || b == b'c')?;
    let left = &line[..op_idx];
    let op = bytes[op_idx] as char;
    let right = &line[op_idx + 1..];
    let parse_range = |s: &str| -> Option<(usize, Option<usize>)> {
        if let Some((a, b)) = s.split_once(',') {
            Some((a.parse().ok()?, Some(b.parse().ok()?)))
        } else {
            Some((s.parse().ok()?, None))
        }
    };
    let (m1, m2) = parse_range(left)?;
    let (m4, m5) = parse_range(right)?;
    Some((m1, m2, op, m4, m5))
}

/// Rust port of `Text_Diff_Engine_xdiff` (`wp-includes/Text/Diff/Engine/xdiff.php`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TextDiffEngineXdiff;

impl TextDiffEngineXdiff {
    /// `Text_Diff_Engine_xdiff::diff( $from_lines, $to_lines )`
    ///
    /// Computes single-line unified ops matching `Text_Diff_Engine_xdiff::diff()`.
    pub fn diff(
        &self,
        from_lines: &[String],
        to_lines: &[String],
    ) -> Result<Vec<TextDiffOp>, TextException> {
        let edits = TextDiffEngineNative::default().diff(from_lines, to_lines);
        let mut unified = String::new();
        for op in edits {
            match op {
                TextDiffOp::Copy { orig, .. } => {
                    for l in orig {
                        unified.push(' ');
                        unified.push_str(&l);
                        unified.push('\n');
                    }
                }
                TextDiffOp::Delete { orig } => {
                    for l in orig {
                        unified.push('-');
                        unified.push_str(&l);
                        unified.push('\n');
                    }
                }
                TextDiffOp::Add { final_lines } => {
                    for l in final_lines {
                        unified.push('+');
                        unified.push_str(&l);
                        unified.push('\n');
                    }
                }
                TextDiffOp::Change { orig, final_lines } => {
                    for l in orig {
                        unified.push('-');
                        unified.push_str(&l);
                        unified.push('\n');
                    }
                    for l in final_lines {
                        unified.push('+');
                        unified.push_str(&l);
                        unified.push('\n');
                    }
                }
            }
        }
        Ok(Self::parse_unified_lines(&unified))
    }

    /// Parses unified diff output into single-line `TextDiffOp` entries (mirrors `xdiff.php` lines 41-61).
    pub fn parse_unified_lines(diff_str: &str) -> Vec<TextDiffOp> {
        let mut edits = Vec::new();
        for line in diff_str.split('\n') {
            if line.is_empty() {
                continue;
            }
            match line.as_bytes()[0] {
                b' ' => edits.push(TextDiffOp::copy(vec![line[1..].to_string()], None)),
                b'+' => edits.push(TextDiffOp::add(vec![line[1..].to_string()])),
                b'-' => edits.push(TextDiffOp::delete(vec![line[1..].to_string()])),
                _ => {}
            }
        }
        edits
    }
}

/// Rust port of `Text_Diff_Renderer` (`wp-includes/Text/Diff/Renderer.php`).
#[derive(Debug, Clone, Default)]
pub struct TextDiffRenderer {
    pub leading_context_lines: usize,
    pub trailing_context_lines: usize,
}

impl TextDiffRenderer {
    /// `Text_Diff_Renderer::__construct( $params = array() )`
    pub fn new(leading_context_lines: usize, trailing_context_lines: usize) -> Self {
        Self {
            leading_context_lines,
            trailing_context_lines,
        }
    }

    /// `Text_Diff_Renderer::getParams()`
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

    /// `Text_Diff_Renderer::render( $diff )`
    pub fn render(&self, diff: &TextDiff) -> String {
        let mut xi = 1usize;
        let mut yi = 1usize;
        let mut block: Option<Vec<TextDiffOp>> = None;
        let mut context: Vec<String> = Vec::new();
        let mut x0 = 1usize;
        let mut y0 = 1usize;

        let nlead = self.leading_context_lines;
        let ntrail = self.trailing_context_lines;

        let mut output = self.start_diff();
        let diffs = diff.get_diff();
        for (i, edit) in diffs.iter().enumerate() {
            if let TextDiffOp::Copy { orig, .. } = edit {
                if let Some(mut blk) = block.take() {
                    let keep = if i == diffs.len() - 1 {
                        ntrail
                    } else {
                        nlead + ntrail
                    };
                    if orig.len() <= keep {
                        blk.push(edit.clone());
                        block = Some(blk);
                    } else {
                        if ntrail > 0 {
                            let c = orig[..ntrail.min(orig.len())].to_vec();
                            blk.push(TextDiffOp::copy(c, None));
                        }
                        output.push_str(&self.block(
                            x0,
                            ntrail + xi - x0,
                            y0,
                            ntrail + yi - y0,
                            &blk,
                        ));
                    }
                }
                context = orig.clone();
            } else {
                if block.is_none() {
                    let start = context.len().saturating_sub(nlead);
                    let lead = context[start..].to_vec();
                    x0 = xi - lead.len();
                    y0 = yi - lead.len();
                    let mut blk = Vec::new();
                    if !lead.is_empty() {
                        blk.push(TextDiffOp::copy(lead, None));
                    }
                    block = Some(blk);
                }
                if let Some(blk) = block.as_mut() {
                    blk.push(edit.clone());
                }
            }

            if let Some(orig) = edit.orig() {
                xi += orig.len();
            }
            if let Some(fin) = edit.final_lines() {
                yi += fin.len();
            }
        }

        if let Some(blk) = block {
            output.push_str(&self.block(x0, xi - x0, y0, yi - y0, &blk));
        }

        output.push_str(&self.end_diff());
        output
    }

    /// `Text_Diff_Renderer::_block( $xbeg, $xlen, $ybeg, $ylen, &$edits )`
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
                TextDiffOp::Add { final_lines } => output.push_str(&self.added(final_lines)),
                TextDiffOp::Delete { orig } => output.push_str(&self.deleted(orig)),
                TextDiffOp::Change { orig, final_lines } => {
                    output.push_str(&self.changed(orig, final_lines));
                }
            }
        }
        output.push_str(&self.end_block());
        output
    }

    /// `Text_Diff_Renderer::_startDiff()`
    pub fn start_diff(&self) -> String {
        String::new()
    }

    /// `Text_Diff_Renderer::_endDiff()`
    pub fn end_diff(&self) -> String {
        String::new()
    }

    /// `Text_Diff_Renderer::_blockHeader( $xbeg, $xlen, $ybeg, $ylen )`
    pub fn block_header(&self, xbeg: usize, xlen: usize, ybeg: usize, ylen: usize) -> String {
        let mut xstr = if xlen > 1 {
            format!("{xbeg},{}", xbeg + xlen - 1)
        } else {
            xbeg.to_string()
        };
        let mut ystr = if ylen > 1 {
            format!("{ybeg},{}", ybeg + ylen - 1)
        } else {
            ybeg.to_string()
        };
        if xlen > 0 && ylen == 0 {
            ystr = (ybeg as isize - 1).to_string();
        } else if xlen == 0 {
            xstr = (xbeg as isize - 1).to_string();
        }
        let op = if xlen > 0 {
            if ylen > 0 { 'c' } else { 'd' }
        } else {
            'a'
        };
        format!("{xstr}{op}{ystr}")
    }

    /// `Text_Diff_Renderer::_startBlock( $header )`
    pub fn start_block(&self, header: &str) -> String {
        format!("{header}\n")
    }

    /// `Text_Diff_Renderer::_endBlock()`
    pub fn end_block(&self) -> String {
        String::new()
    }

    /// `Text_Diff_Renderer::_lines( $lines, $prefix = ' ' )`
    pub fn lines(&self, lines: &[String], prefix: &str) -> String {
        let sep = format!("\n{prefix}");
        format!("{prefix}{}\n", lines.join(&sep))
    }

    /// `Text_Diff_Renderer::_context( $lines )`
    pub fn context(&self, lines: &[String]) -> String {
        self.lines(lines, "  ")
    }

    /// `Text_Diff_Renderer::_added( $lines )`
    pub fn added(&self, lines: &[String]) -> String {
        self.lines(lines, "> ")
    }

    /// `Text_Diff_Renderer::_deleted( $lines )`
    pub fn deleted(&self, lines: &[String]) -> String {
        self.lines(lines, "< ")
    }

    /// `Text_Diff_Renderer::_changed( $orig, $final )`
    pub fn changed(&self, orig: &[String], final_lines: &[String]) -> String {
        format!("{}---\n{}", self.deleted(orig), self.added(final_lines))
    }
}

/// Rust port of `Text_Diff_Renderer_inline` (`wp-includes/Text/Diff/Renderer/inline.php`).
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
}

impl TextDiffRendererInline {
    /// `Text_Diff_Renderer_inline::_blockHeader()`
    pub fn block_header(&self, _xbeg: usize, _xlen: usize, _ybeg: usize, _ylen: usize) -> String {
        self.block_header.clone()
    }

    /// `Text_Diff_Renderer_inline::_startBlock( $header )`
    pub fn start_block(&self, header: &str) -> String {
        header.to_string()
    }

    /// `Text_Diff_Renderer_inline::_lines( $lines, $prefix = ' ', $encode = true )`
    pub fn lines(&self, lines: &[String], encode: bool) -> String {
        let mut out: Vec<String> = lines.to_vec();
        if encode {
            for s in &mut out {
                Self::encode(s);
            }
        }
        if self.split_level == "lines" {
            format!("{}\n", out.join("\n"))
        } else {
            out.join("")
        }
    }

    /// `Text_Diff_Renderer_inline::_added( $lines )`
    pub fn added(&self, lines: &[String]) -> String {
        let mut out: Vec<String> = lines.to_vec();
        for s in &mut out {
            Self::encode(s);
        }
        if let Some(first) = out.first_mut() {
            *first = format!("{}{first}", self.ins_prefix);
        }
        if let Some(last) = out.last_mut() {
            last.push_str(&self.ins_suffix);
        }
        self.lines(&out, false)
    }

    /// `Text_Diff_Renderer_inline::_deleted( $lines, $words = false )`
    pub fn deleted(&self, lines: &[String]) -> String {
        let mut out: Vec<String> = lines.to_vec();
        for s in &mut out {
            Self::encode(s);
        }
        if let Some(first) = out.first_mut() {
            *first = format!("{}{first}", self.del_prefix);
        }
        if let Some(last) = out.last_mut() {
            last.push_str(&self.del_suffix);
        }
        self.lines(&out, false)
    }

    /// `Text_Diff_Renderer_inline::_changed( $orig, $final )`
    pub fn changed(&self, orig: &[String], final_lines: &[String]) -> String {
        if self.split_level == "characters" {
            return format!("{}{}", self.deleted(orig), self.added(final_lines));
        }

        if self.split_level == "words" {
            let mut orig_v = orig.to_vec();
            let mut final_v = final_lines.to_vec();
            let mut prefix = String::new();
            while !orig_v.is_empty()
                && !final_v.is_empty()
                && orig_v[0].starts_with(' ')
                && final_v[0].starts_with(' ')
            {
                prefix.push(' ');
                orig_v[0] = orig_v[0][1..].to_string();
                final_v[0] = final_v[0][1..].to_string();
            }
            return format!("{prefix}{}{}", self.deleted(&orig_v), self.added(&final_v));
        }

        let text1 = orig.join("\n");
        let text2 = final_lines.join("\n");
        let nl = "\0";

        let diff = if self.split_characters {
            let split_bytes = |s: &str| -> Vec<String> {
                let mut v = Vec::with_capacity(s.len() + 2);
                v.push(String::new());
                for b in s.as_bytes() {
                    v.push((*b as char).to_string());
                }
                v.push(String::new());
                v
            };
            TextDiff::new("native", &split_bytes(&text1), &split_bytes(&text2))
                .unwrap_or_else(|_| TextDiff::from_edits(Vec::new()))
        } else {
            let w1 = Self::split_on_words(&text1, nl);
            let w2 = Self::split_on_words(&text2, nl);
            TextDiff::new("native", &w1, &w2).unwrap_or_else(|_| TextDiff::from_edits(Vec::new()))
        };

        let mut sub = self.clone();
        sub.split_level = if self.split_characters {
            "characters".to_string()
        } else {
            "words".to_string()
        };
        format!("{}\n", sub.render(&diff).replace(nl, "\n"))
    }

    /// `Text_Diff_Renderer_inline::_splitOnWords( $string, $newlineEscape = "\n" )`
    pub fn split_on_words(string: &str, newline_escape: &str) -> Vec<String> {
        let cleaned = string.replace('\0', "");
        let bytes = cleaned.as_bytes();
        let len = bytes.len();
        let mut words = Vec::new();
        let mut pos = 0usize;
        while pos < len {
            let mut spaces = 0usize;
            while pos + spaces < len
                && (bytes[pos + spaces] == b' ' || bytes[pos + spaces] == b'\n')
            {
                spaces += 1;
            }
            let mut nextpos = 0usize;
            while pos + spaces + nextpos < len
                && bytes[pos + spaces + nextpos] != b' '
                && bytes[pos + spaces + nextpos] != b'\n'
            {
                nextpos += 1;
            }
            let chunk = &cleaned[pos..pos + spaces + nextpos];
            words.push(chunk.replace('\n', newline_escape));
            pos += spaces + nextpos;
        }
        words
    }

    /// `Text_Diff_Renderer_inline::_encode( &$string )`
    ///
    /// Matches PHP 8.1+ `htmlspecialchars($string)` (`ENT_QUOTES | ENT_SUBSTITUTE | ENT_HTML401`).
    pub fn encode(string: &mut String) {
        let mut out = String::with_capacity(string.len());
        for ch in string.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#039;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                other => out.push(other),
            }
        }
        *string = out;
    }

    /// Inherited `Text_Diff_Renderer::render()` dispatching to `TextDiffRendererInline` overrides.
    pub fn render(&self, diff: &TextDiff) -> String {
        let mut xi = 1usize;
        let mut yi = 1usize;
        let mut block: Option<Vec<TextDiffOp>> = None;
        let mut context: Vec<String> = Vec::new();
        let mut x0 = 1usize;
        let mut y0 = 1usize;

        let nlead = self.leading_context_lines;
        let ntrail = self.trailing_context_lines;

        let mut output = String::new();
        let diffs = diff.get_diff();
        for (i, edit) in diffs.iter().enumerate() {
            if let TextDiffOp::Copy { orig, .. } = edit {
                if let Some(mut blk) = block.take() {
                    let keep = if i == diffs.len() - 1 {
                        ntrail
                    } else {
                        nlead + ntrail
                    };
                    if orig.len() <= keep {
                        blk.push(edit.clone());
                        block = Some(blk);
                    } else {
                        if ntrail > 0 {
                            let c = orig[..ntrail.min(orig.len())].to_vec();
                            blk.push(TextDiffOp::copy(c, None));
                        }
                        output.push_str(&self.render_block(
                            x0,
                            ntrail + xi - x0,
                            y0,
                            ntrail + yi - y0,
                            &blk,
                        ));
                    }
                }
                context = orig.clone();
            } else {
                if block.is_none() {
                    let start = context.len().saturating_sub(nlead);
                    let lead = context[start..].to_vec();
                    x0 = xi - lead.len();
                    y0 = yi - lead.len();
                    let mut blk = Vec::new();
                    if !lead.is_empty() {
                        blk.push(TextDiffOp::copy(lead, None));
                    }
                    block = Some(blk);
                }
                if let Some(blk) = block.as_mut() {
                    blk.push(edit.clone());
                }
            }

            if let Some(orig) = edit.orig() {
                xi += orig.len();
            }
            if let Some(fin) = edit.final_lines() {
                yi += fin.len();
            }
        }

        if let Some(blk) = block {
            output.push_str(&self.render_block(x0, xi - x0, y0, yi - y0, &blk));
        }

        output
    }

    fn render_block(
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
                TextDiffOp::Copy { orig, .. } => output.push_str(&self.lines(orig, true)),
                TextDiffOp::Add { final_lines } => output.push_str(&self.added(final_lines)),
                TextDiffOp::Delete { orig } => output.push_str(&self.deleted(orig)),
                TextDiffOp::Change { orig, final_lines } => {
                    output.push_str(&self.changed(orig, final_lines));
                }
            }
        }
        output
    }
}
