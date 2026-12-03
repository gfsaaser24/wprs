//! wp-includes/Text/Diff (the native engine and the inline renderer),
//! WP_Text_Diff_Renderer_Table, WP_Text_Diff_Renderer_inline and
//! wp_text_diff(), as the revisions screen uses them.
//!
//! Lines are byte strings. PHP's loose `==` (numeric strings compare as
//! numbers) is kept where the engine uses it; the hashes use exact keys.
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use std::collections::HashMap;
use wprs_php::Value;

type Line = Vec<u8>;

#[derive(Clone, Debug)]
pub(crate) enum Op {
    Copy(Vec<Line>),
    Delete(Vec<Line>),
    Add(Vec<Line>),
    Change(Vec<Line>, Vec<Line>),
}

/// PHP 8 `$a == $b` for two strings.
fn loose_eq(a: &[u8], b: &[u8]) -> bool {
    if a == b {
        return true;
    }
    let (Some(x), Some(y)) = (
        Value::String(a.to_vec()).numeric_value(),
        Value::String(b.to_vec()).numeric_value(),
    ) else {
        return false;
    };
    match (x, y) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (x, y) => as_f64(&x) == as_f64(&y),
    }
}

fn as_f64(v: &Value) -> f64 {
    match v {
        Value::Int(n) => *n as f64,
        Value::Float(f) => *f,
        _ => 0.0,
    }
}

#[derive(Default)]
struct Engine {
    xchanged: Vec<bool>,
    ychanged: Vec<bool>,
    xv: Vec<Line>,
    yv: Vec<Line>,
    xind: Vec<usize>,
    yind: Vec<usize>,
    seq: Vec<isize>,
    in_seq: HashMap<isize, bool>,
    lcs: usize,
}

impl Engine {
    fn seq_at(&self, i: usize) -> isize {
        self.seq.get(i).copied().unwrap_or(0)
    }
    fn set_seq(&mut self, i: usize, v: isize) {
        if self.seq.len() <= i {
            self.seq.resize(i + 1, 0);
        }
        self.seq[i] = v;
    }

    fn diff(&mut self, from: &[Line], to: &[Line]) -> Vec<Op> {
        // Text_Diff::trimNewlines.
        let trim = |l: &Line| -> Line {
            l.iter()
                .copied()
                .filter(|b| *b != b'\n' && *b != b'\r')
                .collect()
        };
        let from: Vec<Line> = from.iter().map(trim).collect();
        let to: Vec<Line> = to.iter().map(trim).collect();
        let (n_from, n_to) = (from.len(), to.len());
        self.xchanged = vec![false; n_from];
        self.ychanged = vec![false; n_to];
        let mut skip = 0;
        while skip < n_from && skip < n_to {
            if from[skip] != to[skip] {
                break;
            }
            skip += 1;
        }
        let (mut xi, mut yi) = (n_from as isize, n_to as isize);
        let mut endskip = 0usize;
        loop {
            xi -= 1;
            if xi <= skip as isize {
                break;
            }
            yi -= 1;
            if yi <= skip as isize {
                break;
            }
            if from[xi as usize] != to[yi as usize] {
                break;
            }
            endskip += 1;
        }
        let mut xhash: HashMap<&[u8], ()> = HashMap::new();
        for line in &from[skip..n_from - endskip] {
            xhash.insert(line, ());
        }
        let mut yhash: HashMap<&[u8], ()> = HashMap::new();
        for (yi, line) in to.iter().enumerate().take(n_to - endskip).skip(skip) {
            let changed = !xhash.contains_key(line.as_slice());
            self.ychanged[yi] = changed;
            if changed {
                continue;
            }
            yhash.insert(line, ());
            self.yv.push(line.clone());
            self.yind.push(yi);
        }
        for (xi, line) in from.iter().enumerate().take(n_from - endskip).skip(skip) {
            let changed = !yhash.contains_key(line.as_slice());
            self.xchanged[xi] = changed;
            if changed {
                continue;
            }
            self.xv.push(line.clone());
            self.xind.push(xi);
        }
        let (xl, yl) = (self.xv.len(), self.yv.len());
        self.compareseq(0, xl as isize, 0, yl as isize);
        let mut xchanged = std::mem::take(&mut self.xchanged);
        let ychanged_snapshot = self.ychanged.clone();
        shift_boundaries(&from, &mut xchanged, &ychanged_snapshot);
        let mut ychanged = std::mem::take(&mut self.ychanged);
        shift_boundaries(&to, &mut ychanged, &xchanged);
        let mut edits = Vec::new();
        let (mut xi, mut yi) = (0usize, 0usize);
        while xi < n_from || yi < n_to {
            let mut copy = Vec::new();
            while xi < n_from && yi < n_to && !xchanged[xi] && !ychanged[yi] {
                copy.push(from[xi].clone());
                xi += 1;
                yi += 1;
            }
            let copy_empty = copy.is_empty();
            if !copy_empty {
                edits.push(Op::Copy(copy));
            }
            let mut delete = Vec::new();
            while xi < n_from && xchanged[xi] {
                delete.push(from[xi].clone());
                xi += 1;
            }
            let mut add = Vec::new();
            while yi < n_to && ychanged[yi] {
                add.push(to[yi].clone());
                yi += 1;
            }
            match (delete.is_empty(), add.is_empty()) {
                (false, false) => edits.push(Op::Change(delete, add)),
                (false, true) => edits.push(Op::Delete(delete)),
                (true, false) => edits.push(Op::Add(add)),
                // The PHP loop asserts progress; never spin if it stalls.
                (true, true) if copy_empty => break,
                (true, true) => {}
            }
        }
        edits
    }

    fn diag(
        &mut self,
        xoff: isize,
        xlim: isize,
        yoff: isize,
        ylim: isize,
        nchunks: isize,
    ) -> (usize, Vec<(isize, isize)>) {
        let (mut xoff, mut xlim, mut yoff, mut ylim) = (xoff, xlim, yoff, ylim);
        let flip = xlim - xoff > ylim - yoff;
        if flip {
            std::mem::swap(&mut xoff, &mut yoff);
            std::mem::swap(&mut xlim, &mut ylim);
        }
        let mut ymatches: HashMap<Line, Vec<isize>> = HashMap::new();
        let mut i = ylim - 1;
        while i >= yoff {
            let line = if flip {
                self.xv[i as usize].clone()
            } else {
                self.yv[i as usize].clone()
            };
            ymatches.entry(line).or_default().push(i);
            i -= 1;
        }
        self.lcs = 0;
        self.set_seq(0, yoff - 1);
        self.in_seq = HashMap::new();
        let mut ymids: HashMap<usize, HashMap<isize, isize>> = HashMap::new();
        ymids.insert(0, HashMap::new());
        let numer = xlim - xoff + nchunks - 1;
        let mut x = xoff;
        let mut k: usize = 0;
        for chunk in 0..nchunks {
            if chunk > 0 {
                for i in 0..=self.lcs {
                    let v = self.seq_at(i);
                    ymids.entry(i).or_default().insert(chunk - 1, v);
                }
            }
            let x1 = xoff + (numer + (xlim - xoff) * chunk) / nchunks;
            while x < x1 {
                let line = if flip {
                    &self.yv[x as usize]
                } else {
                    &self.xv[x as usize]
                };
                let Some(matches) = ymatches.get(line).cloned() else {
                    x += 1;
                    continue;
                };
                let mut pos = 0;
                // while ( $y = current( $matches ) ): a 0 index stops it.
                while pos < matches.len() && matches[pos] != 0 {
                    let y = matches[pos];
                    if !self.in_seq.get(&y).copied().unwrap_or(false) {
                        k = self.lcs_pos(y);
                        let prev = ymids.get(&(k - 1)).cloned().unwrap_or_default();
                        ymids.insert(k, prev);
                        break;
                    }
                    pos += 1;
                }
                while pos < matches.len() && matches[pos] != 0 {
                    let y = matches[pos];
                    if y > self.seq_at(k - 1) {
                        let old = self.seq_at(k);
                        self.in_seq.insert(old, false);
                        self.set_seq(k, y);
                        self.in_seq.insert(y, true);
                    } else if !self.in_seq.get(&y).copied().unwrap_or(false) {
                        k = self.lcs_pos(y);
                        let prev = ymids.get(&(k - 1)).cloned().unwrap_or_default();
                        ymids.insert(k, prev);
                    }
                    pos += 1;
                }
                x += 1;
            }
        }
        let mut seps = vec![if flip { (yoff, xoff) } else { (xoff, yoff) }];
        let ymid = ymids.get(&self.lcs).cloned().unwrap_or_default();
        for n in 0..nchunks - 1 {
            let x1 = xoff + (numer + (xlim - xoff) * n) / nchunks;
            let y1 = ymid.get(&n).copied().unwrap_or(0) + 1;
            seps.push(if flip { (y1, x1) } else { (x1, y1) });
        }
        seps.push(if flip { (ylim, xlim) } else { (xlim, ylim) });
        (self.lcs, seps)
    }

    fn lcs_pos(&mut self, ypos: isize) -> usize {
        let end = self.lcs;
        if end == 0 || ypos > self.seq_at(end) {
            self.lcs += 1;
            let l = self.lcs;
            self.set_seq(l, ypos);
            self.in_seq.insert(ypos, true);
            return self.lcs;
        }
        let (mut beg, mut end) = (1usize, end);
        while beg < end {
            let mid = (beg + end) / 2;
            if ypos > self.seq_at(mid) {
                beg = mid + 1;
            } else {
                end = mid;
            }
        }
        let old = self.seq_at(end);
        self.in_seq.insert(old, false);
        self.set_seq(end, ypos);
        self.in_seq.insert(ypos, true);
        end
    }

    fn compareseq(&mut self, xoff: isize, xlim: isize, yoff: isize, ylim: isize) {
        let (mut xoff, mut xlim, mut yoff, mut ylim) = (xoff, xlim, yoff, ylim);
        while xoff < xlim
            && yoff < ylim
            && loose_eq(&self.xv[xoff as usize], &self.yv[yoff as usize])
        {
            xoff += 1;
            yoff += 1;
        }
        while xlim > xoff
            && ylim > yoff
            && loose_eq(&self.xv[(xlim - 1) as usize], &self.yv[(ylim - 1) as usize])
        {
            xlim -= 1;
            ylim -= 1;
        }
        let (lcs, seps) = if xoff == xlim || yoff == ylim {
            (0, Vec::new())
        } else {
            let nchunks = 7.min(xlim - xoff).min(ylim - yoff) + 1;
            self.diag(xoff, xlim, yoff, ylim, nchunks)
        };
        if lcs == 0 {
            while yoff < ylim {
                let i = self.yind[yoff as usize];
                self.ychanged[i] = true;
                yoff += 1;
            }
            while xoff < xlim {
                let i = self.xind[xoff as usize];
                self.xchanged[i] = true;
                xoff += 1;
            }
        } else {
            let mut pt1 = seps[0];
            for pt2 in seps.into_iter().skip(1) {
                self.compareseq(pt1.0, pt2.0, pt1.1, pt2.1);
                pt1 = pt2;
            }
        }
    }
}

/// Text_Diff_Engine_native::_shiftBoundaries().
fn shift_boundaries(lines: &[Line], changed: &mut [bool], other: &[bool]) {
    let (mut i, mut j) = (0usize, 0isize);
    let len = lines.len();
    let other_len = other.len() as isize;
    let other_at = |j: isize| -> bool { j >= 0 && (j as usize) < other.len() && other[j as usize] };
    loop {
        while j < other_len && other_at(j) {
            j += 1;
        }
        while i < len && !changed[i] {
            i += 1;
            j += 1;
            while j < other_len && other_at(j) {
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
            while start > 0 && loose_eq(&lines[start - 1], &lines[i - 1]) {
                start -= 1;
                changed[start] = true;
                i -= 1;
                changed[i] = false;
                while start > 0 && changed[start - 1] {
                    start -= 1;
                }
                loop {
                    j -= 1;
                    if !other_at(j) {
                        break;
                    }
                }
            }
            corresponding = if j < other_len { i } else { len };
            while i < len && loose_eq(&lines[start], &lines[i]) {
                changed[start] = false;
                start += 1;
                changed[i] = true;
                i += 1;
                while i < len && changed[i] {
                    i += 1;
                }
                j += 1;
                if j < other_len && other_at(j) {
                    corresponding = i;
                    while j < other_len && other_at(j) {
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
            loop {
                j -= 1;
                if !other_at(j) {
                    break;
                }
            }
        }
    }
}

/// new Text_Diff( $from, $to ) with the native engine.
pub(crate) fn text_diff(from: &[Line], to: &[Line]) -> Vec<Op> {
    Engine::default().diff(from, to)
}

/// htmlspecialchars() with ENT_QUOTES | ENT_SUBSTITUTE on valid UTF-8.
fn hsc(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for b in s {
        match b {
            b'&' => out.extend(b"&amp;"),
            b'<' => out.extend(b"&lt;"),
            b'>' => out.extend(b"&gt;"),
            b'"' => out.extend(b"&quot;"),
            b'\'' => out.extend(b"&#039;"),
            _ => out.push(*b),
        }
    }
    out
}

/// Text_Diff_Renderer::render() with the 10000-line contexts both renderers
/// use: Some(ops) for the single block, or None for no change.
fn single_block(edits: &[Op]) -> Option<Vec<Op>> {
    let (nlead, ntrail) = (10000usize, 10000usize);
    let mut block: Option<Vec<Op>> = None;
    let mut context: Vec<Line> = Vec::new();
    let mut blocks: Vec<Vec<Op>> = Vec::new();
    let count = edits.len();
    for (i, edit) in edits.iter().enumerate() {
        if let Op::Copy(orig) = edit {
            if let Some(b) = block.as_mut() {
                let keep = if i == count - 1 {
                    ntrail
                } else {
                    nlead + ntrail
                };
                if orig.len() <= keep {
                    b.push(edit.clone());
                } else {
                    b.push(Op::Copy(orig[..ntrail].to_vec()));
                    blocks.push(block.take().unwrap_or_default());
                }
            }
            context = orig.clone();
        } else {
            if block.is_none() {
                let start = context.len().saturating_sub(nlead);
                let ctx_lines = context[start..].to_vec();
                let mut b = Vec::new();
                if !ctx_lines.is_empty() {
                    b.push(Op::Copy(ctx_lines));
                }
                block = Some(b);
            }
            if let Some(b) = block.as_mut() {
                b.push(edit.clone());
            }
        }
    }
    if let Some(b) = block {
        blocks.push(b);
    }
    if blocks.is_empty() {
        return None;
    }
    Some(blocks.into_iter().flatten().collect())
}

/// WP_Text_Diff_Renderer_inline::_splitOnWords(): preg_split( '/([^\w])/u' )
/// with the delimiters kept, "\n" escaped as `nl`.
fn split_on_words(s: &[u8], nl: &[u8]) -> Result<Vec<Line>> {
    let s: Vec<u8> = s.iter().copied().filter(|b| *b != 0).collect();
    let flags = wprs_php::pcre::SplitFlags {
        delim_capture: true,
        ..Default::default()
    };
    let words = wprs_php::pcre::preg_split(b"/([^\\w])/u", &s, flags).map_err(|e| e.to_string())?;
    Ok(words
        .into_iter()
        .map(|w| wprs_formatting::query_arg::replace_all(&w, b"\n", nl))
        .collect())
}

fn wrap(lines: &[Line], prefix: &[u8], suffix: &[u8]) -> Vec<Line> {
    let mut lines: Vec<Line> = lines.iter().map(|l| hsc(l)).collect();
    if let Some(first) = lines.first_mut() {
        let mut v = prefix.to_vec();
        v.extend(first.iter());
        *first = v;
    }
    if let Some(last) = lines.last_mut() {
        last.extend(suffix);
    }
    lines
}

/// The words-level Text_Diff_Renderer_inline over a word diff.
fn render_words(edits: &[Op]) -> Vec<u8> {
    let Some(block) = single_block(edits) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for edit in &block {
        match edit {
            Op::Copy(l) => out.extend(l.iter().flat_map(|w| hsc(w))),
            Op::Add(l) => out.extend(wrap(l, b"<ins>", b"</ins>").concat()),
            Op::Delete(l) => out.extend(wrap(l, b"<del>", b"</del>").concat()),
            Op::Change(o, f) => {
                let (mut o, mut f) = (o.clone(), f.clone());
                let mut prefix = Vec::new();
                while !o.is_empty()
                    && !f.is_empty()
                    && o[0].first() == Some(&b' ')
                    && f[0].first() == Some(&b' ')
                {
                    prefix.push(b' ');
                    o[0].remove(0);
                    f[0].remove(0);
                }
                out.extend(prefix);
                out.extend(wrap(&o, b"<del>", b"</del>").concat());
                out.extend(wrap(&f, b"<ins>", b"</ins>").concat());
            }
        }
    }
    out
}

/// WP_Text_Diff_Renderer_inline::render() of a one-line diff.
fn inline_line_diff(orig: &[u8], fin: &[u8]) -> Result<Vec<u8>> {
    let edits = text_diff(&[orig.to_vec()], &[fin.to_vec()]);
    let Some(block) = single_block(&edits) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for edit in &block {
        match edit {
            Op::Copy(l) => {
                let lines: Vec<Line> = l.iter().map(|x| hsc(x)).collect();
                out.extend(lines.join(&b'\n'));
                out.push(b'\n');
            }
            Op::Add(l) => {
                out.extend(wrap(l, b"<ins>", b"</ins>").join(&b'\n'));
                out.push(b'\n');
            }
            Op::Delete(l) => {
                out.extend(wrap(l, b"<del>", b"</del>").join(&b'\n'));
                out.push(b'\n');
            }
            Op::Change(o, f) => {
                let nl = b"\0";
                let words = text_diff(
                    &split_on_words(&o.join(&b'\n'), nl)?,
                    &split_on_words(&f.join(&b'\n'), nl)?,
                );
                let rendered = render_words(&words);
                out.extend(wprs_formatting::query_arg::replace_all(
                    &rendered, b"\0", b"\n",
                ));
                out.push(b'\n');
            }
        }
    }
    Ok(out)
}

/// preg_match_all( '!(<ins>.*?</ins>|<del>.*?</del>)!', $diff ).
fn tagged_runs(diff: &[u8]) -> Result<Vec<Vec<u8>>> {
    let all = wprs_php::pcre::preg_match_all(b"!(<ins>.*?</ins>|<del>.*?</del>)!", diff)
        .map_err(|e| e.to_string())?;
    Ok(all
        .iter()
        .filter_map(|g| g[0].map(|(s, e)| diff[s..e].to_vec()))
        .collect())
}

/// preg_replace( $pattern, '', $diff ).
fn remove_runs(diff: &[u8], pattern: &[u8]) -> Result<Vec<u8>> {
    Ok(wprs_php::pcre::preg_replace(pattern, b"", diff, None)
        .map_err(|e| e.to_string())?
        .0)
}

fn strip_len(s: &[u8]) -> usize {
    wprs_php::tags::strip_tags(s).len()
}

/// compute_string_distance().
fn distance(a: &[u8], b: &[u8]) -> f64 {
    let mut ca = [0i64; 256];
    let mut cb = [0i64; 256];
    for x in a {
        ca[*x as usize] += 1;
    }
    for x in b {
        cb[*x as usize] += 1;
    }
    let diff: i64 = ca.iter().zip(cb.iter()).map(|(x, y)| (x - y).abs()).sum();
    if a.is_empty() || a == b"0" {
        return diff as f64;
    }
    diff as f64 / a.len() as f64
}

#[derive(Clone, Copy, PartialEq)]
enum Pair {
    To(i64),
    X,
}

/// interleave_changed_lines().
fn interleave(orig: &[Line], fin: &[Line]) -> (Vec<(i64, Pair)>, Vec<i64>, Vec<i64>) {
    let mut matches: Vec<((i64, i64), f64)> = Vec::new();
    for (o, ol) in orig.iter().enumerate() {
        for (f, fl) in fin.iter().enumerate() {
            matches.push(((o as i64, f as i64), distance(ol, fl)));
        }
    }
    matches.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut orig_matches: Vec<(i64, Pair)> = Vec::new();
    let mut final_matches: Vec<(i64, Pair)> = Vec::new();
    let has = |v: &Vec<(i64, Pair)>, k: i64| v.iter().any(|(x, _)| *x == k);
    for ((o, f), _) in matches {
        let (ho, hf) = (has(&orig_matches, o), has(&final_matches, f));
        if ho && hf {
            continue;
        }
        if !ho && !hf {
            orig_matches.push((o, Pair::To(f)));
            final_matches.push((f, Pair::To(o)));
            continue;
        }
        if ho {
            final_matches.push((f, Pair::X));
        } else {
            orig_matches.push((o, Pair::X));
        }
    }
    orig_matches.sort_by_key(|(k, _)| *k);
    final_matches.sort_by_key(|(k, _)| *k);
    let mut orig_rows: Vec<i64> = orig_matches.iter().map(|(k, _)| *k).collect();
    let mut final_rows: Vec<i64> = final_matches.iter().map(|(k, _)| *k).collect();
    for orig_row in orig_rows.clone() {
        let target = orig_matches
            .iter()
            .find(|(k, _)| *k == orig_row)
            .map(|(_, p)| *p);
        let final_pos = match target {
            Some(Pair::To(f)) => final_rows.iter().position(|x| *x == f),
            _ => None,
        };
        let orig_pos = orig_rows.iter().position(|x| *x == orig_row).unwrap_or(0);
        match final_pos {
            None => {
                final_rows.insert(orig_pos.min(final_rows.len()), -1);
            }
            Some(fp) if fp < orig_pos => {
                // range( -1, $final_pos - $orig_pos ).
                let pad = blanks(orig_pos - fp);
                let at = orig_pos.min(final_rows.len());
                final_rows.splice(at..at, pad);
            }
            Some(fp) if fp > orig_pos => {
                let pad = blanks(fp - orig_pos);
                let at = orig_pos.min(orig_rows.len());
                orig_rows.splice(at..at, pad);
            }
            _ => {}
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
    (orig_matches, orig_rows, final_rows)
}

/// range( -1, -$n ) for $n >= 1.
fn blanks(n: usize) -> Vec<i64> {
    (1..=n as i64).map(|k| -k).collect()
}

const ADDED: &str = "<td class='diff-addedline'><span aria-hidden='true' class='dashicons dashicons-plus'></span><span class='screen-reader-text'>Added: </span>";
const DELETED: &str = "<td class='diff-deletedline'><span aria-hidden='true' class='dashicons dashicons-minus'></span><span class='screen-reader-text'>Deleted: </span>";
const CONTEXT: &str =
    "<td class='diff-context'><span class='screen-reader-text'>Unchanged: </span>";
const EMPTY: &str = "<td>&nbsp;</td>";

fn cell(kind: &str, line: &[u8], out: &mut Vec<u8>) {
    out.extend(kind.as_bytes());
    out.extend(line);
    out.extend(b"</td>");
}

/// WP_Text_Diff_Renderer_Table::_changed() (split view).
fn table_changed(orig: &[Line], fin: &[Line], out: &mut Vec<u8>) -> Result<()> {
    let (orig_matches, orig_rows, final_rows) = interleave(orig, fin);
    let mut orig_diffs: HashMap<i64, Vec<u8>> = HashMap::new();
    let mut final_diffs: HashMap<i64, Vec<u8>> = HashMap::new();
    for (o, pair) in &orig_matches {
        let Pair::To(f) = pair else { continue };
        let diff = inline_line_diff(&orig[*o as usize], &fin[*f as usize])?;
        let runs = tagged_runs(&diff)?;
        if !runs.is_empty() {
            let stripped_matches = strip_len(&runs.join(&b' ')) as f64;
            let stripped_diff = strip_len(&diff) as f64 * 2.0 - stripped_matches;
            if stripped_diff == 0.0 {
                return unsupported("revision diffs dividing by zero");
            }
            if stripped_matches / stripped_diff > 0.6 {
                continue;
            }
        }
        orig_diffs.insert(*o, remove_runs(&diff, b"|<ins>.*?</ins>|")?);
        final_diffs.insert(*f, remove_runs(&diff, b"|<del>.*?</del>|")?);
    }
    for (row, &or) in orig_rows.iter().enumerate() {
        let fr = final_rows.get(row).copied().unwrap_or(-1);
        if or < 0 && fr < 0 {
            continue;
        }
        let orig_line = match orig_diffs.get(&or) {
            Some(d) => d.clone(),
            None if or >= 0 && (or as usize) < orig.len() => hsc(&orig[or as usize]),
            None => Vec::new(),
        };
        let final_line = match final_diffs.get(&fr) {
            Some(d) => d.clone(),
            None if fr >= 0 && (fr as usize) < fin.len() => hsc(&fin[fr as usize]),
            None => Vec::new(),
        };
        out.extend(b"<tr>");
        if or < 0 {
            out.extend(EMPTY.as_bytes());
            cell(ADDED, &final_line, out);
        } else if fr < 0 {
            cell(DELETED, &orig_line, out);
            out.extend(EMPTY.as_bytes());
        } else {
            cell(DELETED, &orig_line, out);
            cell(ADDED, &final_line, out);
        }
        out.extend(b"</tr>\n");
    }
    Ok(())
}

/// normalize_whitespace().
fn normalize_whitespace(s: &[u8]) -> Vec<u8> {
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
    let start = s.iter().position(|b| !ws(b)).unwrap_or(s.len());
    let end = s.iter().rposition(|b| !ws(b)).map_or(start, |e| e + 1);
    let s: Vec<u8> = s[start..end]
        .iter()
        .map(|b| if *b == b'\r' { b'\n' } else { *b })
        .collect();
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'\n' => {
                out.push(b'\n');
                while i < s.len() && s[i] == b'\n' {
                    i += 1;
                }
                // '/[ \t]+/' runs after '/\n+/'.
                continue;
            }
            b' ' | b'\t' => {
                out.push(b' ');
                while i < s.len() && matches!(s[i], b' ' | b'\t') {
                    i += 1;
                }
                continue;
            }
            b => out.push(b),
        }
        i += 1;
    }
    out
}

/// wp_text_diff( $left, $right, array( 'show_split_view' => true,
/// 'title_left' => 'Removed', 'title_right' => 'Added' ) ).
pub(crate) fn wp_text_diff(ctx: &mut Ctx, left: &[u8], right: &[u8]) -> Result<Vec<u8>> {
    require_unhooked(ctx, "process_text_diff_html")?;
    split_table(left, right)
}

fn split_table(left: &[u8], right: &[u8]) -> Result<Vec<u8>> {
    for s in [left, right] {
        if std::str::from_utf8(s).is_err() {
            return unsupported("diffs of invalid UTF-8");
        }
    }
    let split = |s: &[u8]| -> Vec<Line> { s.split(|b| *b == b'\n').map(<[u8]>::to_vec).collect() };
    let edits = text_diff(
        &split(&normalize_whitespace(left)),
        &split(&normalize_whitespace(right)),
    );
    let Some(block) = single_block(&edits) else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    for edit in &block {
        match edit {
            Op::Copy(l) => {
                for line in l {
                    let line = hsc(line);
                    rows.extend(b"<tr>");
                    cell(CONTEXT, &line, &mut rows);
                    cell(CONTEXT, &line, &mut rows);
                    rows.extend(b"</tr>\n");
                }
            }
            Op::Add(l) => {
                for line in l {
                    rows.extend(b"<tr>");
                    rows.extend(EMPTY.as_bytes());
                    cell(ADDED, &hsc(line), &mut rows);
                    rows.extend(b"</tr>\n");
                }
            }
            Op::Delete(l) => {
                for line in l {
                    rows.extend(b"<tr>");
                    cell(DELETED, &hsc(line), &mut rows);
                    rows.extend(EMPTY.as_bytes());
                    rows.extend(b"</tr>\n");
                }
            }
            Op::Change(o, f) => table_changed(o, f, &mut rows)?,
        }
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = b"<table class='diff is-split-view'>\n<thead><tr class='diff-sub-title'>\n\t<th>Removed</th>\n\t<th>Added</th>\n</tr>\n</thead>\n<tbody>\n".to_vec();
    out.extend(rows);
    out.extend(b"\n</tbody>\n</table>");
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// wp_text_diff() outputs recorded from PHP for (left, right) pairs.
    #[test]
    fn matches_php() {
        let cases: Vec<(String, String, String)> =
            serde_json::from_str(include_str!("text_diff_cases.json")).unwrap();
        for (left, right, expected) in cases {
            let out = super::split_table(left.as_bytes(), right.as_bytes()).unwrap();
            assert_eq!(
                String::from_utf8(out).unwrap(),
                expected,
                "{left:?} -> {right:?}"
            );
        }
    }
}
