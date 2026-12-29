use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

use crate::error::CoreError;
use crate::render::MAX_RENDER_BYTES;

/// Skip inline word-level diffing on very long lines so minified files stay fast.
const MAX_WORD_DIFF_CHARS: usize = 2000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Equal,
    Insert,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InlineSpan {
    pub text: String,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
    #[serde(default)]
    pub spans: Vec<InlineSpan>,
    /// Contiguous hunk index for `Insert`/`Delete` runs so `n`/`p` jump between changes.
    pub hunk_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SplitDiffCell {
    pub line_no: Option<usize>,
    pub kind: DiffLineKind,
    pub text: String,
    pub spans: Vec<InlineSpan>,
    pub hunk_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SplitDiffRow {
    pub left: Option<SplitDiffCell>,
    pub right: Option<SplitDiffCell>,
    pub hunk_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HunkPatch {
    pub hunk_index: usize,
    /// 0-based line index in old text.
    pub old_start: usize,
    pub old_len: usize,
    /// 0-based line index in new text.
    pub new_start: usize,
    pub new_len: usize,
    /// Raw lines without trailing line-ending chars, used strictly for display/inspection.
    pub old_lines: Vec<String>,
    pub added_lines: usize,
    pub removed_lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentDiff {
    pub lines: Vec<DiffLine>,
    #[serde(default)]
    pub split_rows: Vec<SplitDiffRow>,
    #[serde(default)]
    pub hunks: Vec<HunkPatch>,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub hunk_count: usize,
    #[serde(default)]
    pub whitespace_only: bool,
    #[serde(default)]
    pub notice: Option<String>,
}

impl DocumentDiff {
    pub fn notice_only(message: impl Into<String>) -> Self {
        Self {
            lines: Vec::new(),
            split_rows: Vec::new(),
            hunks: Vec::new(),
            added_lines: 0,
            removed_lines: 0,
            hunk_count: 0,
            whitespace_only: false,
            notice: Some(message.into()),
        }
    }
}

struct RawHunk<'a> {
    hunk_index: usize,
    old_start: usize,
    old_len: usize,
    new_start: usize,
    new_len: usize,
    old_raw: Vec<&'a str>,
    new_raw: Vec<&'a str>,
}

fn strip_eol(s: &str) -> &str {
    if let Some(stripped) = s.strip_suffix("\r\n") {
        stripped
    } else if let Some(stripped) = s.strip_suffix('\n') {
        stripped
    } else if let Some(stripped) = s.strip_suffix('\r') {
        stripped
    } else {
        s
    }
}

fn detect_line_ending(bytes: &[u8]) -> Result<&'static str, CoreError> {
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let mut cr = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    crlf += 1;
                    i += 2;
                } else {
                    cr += 1;
                    i += 1;
                }
            }
            b'\n' => {
                lf += 1;
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    if cr > 0 {
        return Err(CoreError::History(
            "mixed or bare CR line endings cannot be reverted safely".to_string(),
        ));
    }
    if crlf > 0 && lf > 0 {
        return Err(CoreError::History(
            "mixed CRLF and LF line endings cannot be reverted safely".to_string(),
        ));
    }
    if crlf > 0 { Ok("\r\n") } else { Ok("\n") }
}

enum DiffSegment<'a> {
    Hunk(RawHunk<'a>),
    Equal {
        old_index: usize,
        new_index: usize,
        raw: &'a str,
    },
}

fn flush_raw_hunk<'a>(
    old_raw: &mut Vec<&'a str>,
    new_raw: &mut Vec<&'a str>,
    old_pos: usize,
    new_pos: usize,
    hunk_index: &mut usize,
    on_segment: &mut impl FnMut(DiffSegment<'a>),
) {
    if old_raw.is_empty() && new_raw.is_empty() {
        return;
    }
    let old_len = old_raw.len();
    let new_len = new_raw.len();
    let hunk = RawHunk {
        hunk_index: *hunk_index,
        old_start: old_pos - old_len,
        old_len,
        new_start: new_pos - new_len,
        new_len,
        old_raw: std::mem::take(old_raw),
        new_raw: std::mem::take(new_raw),
    };
    *hunk_index += 1;
    on_segment(DiffSegment::Hunk(hunk));
}

/// Groups contiguous non-`Equal` changes into 0-based hunks so `compute_diff` and
/// `apply_hunk_revert` share identical hunk numbering.
fn for_each_diff_segment<'a>(
    diff: &'a TextDiff<'a, 'a, str>,
    mut on_segment: impl FnMut(DiffSegment<'a>),
) {
    let mut old_pos = 0usize;
    let mut new_pos = 0usize;
    let mut hunk_index = 0usize;
    let mut old_raw: Vec<&'a str> = Vec::new();
    let mut new_raw: Vec<&'a str> = Vec::new();

    for change in diff.iter_all_changes() {
        let raw = change.value();
        match change.tag() {
            ChangeTag::Delete => {
                old_raw.push(raw);
                old_pos += 1;
            }
            ChangeTag::Insert => {
                new_raw.push(raw);
                new_pos += 1;
            }
            ChangeTag::Equal => {
                flush_raw_hunk(
                    &mut old_raw,
                    &mut new_raw,
                    old_pos,
                    new_pos,
                    &mut hunk_index,
                    &mut on_segment,
                );
                let old_index = change.old_index().unwrap_or(old_pos);
                let new_index = change.new_index().unwrap_or(new_pos);
                on_segment(DiffSegment::Equal {
                    old_index,
                    new_index,
                    raw,
                });
                old_pos += 1;
                new_pos += 1;
            }
        }
    }

    flush_raw_hunk(
        &mut old_raw,
        &mut new_raw,
        old_pos,
        new_pos,
        &mut hunk_index,
        &mut on_segment,
    );
}

fn visualize_whitespace_chars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    let has_lf = raw.ends_with('\n');
    let has_crlf = raw.ends_with("\r\n");
    let body = if has_crlf {
        &raw[..raw.len() - 2]
    } else if has_lf {
        &raw[..raw.len() - 1]
    } else {
        raw
    };
    for ch in body.chars() {
        match ch {
            ' ' => out.push('·'),
            '\t' => out.push('→'),
            '\r' => out.push('␍'),
            _ => out.push(ch),
        }
    }
    if has_crlf {
        out.push_str("␍↵");
    } else if has_lf {
        out.push('↵');
    } else {
        out.push('∅');
    }
    out
}

fn strip_whitespace_and_eol(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '\r' | '\n'))
        .collect()
}

/// Counts `(added_lines, removed_lines)` between two snapshots, returning `(0, 0)` when either
/// exceeds `MAX_RENDER_BYTES` or contents are identical.
pub fn diff_stats(old_bytes: &[u8], new_bytes: &[u8]) -> (usize, usize) {
    if old_bytes == new_bytes
        || old_bytes.len() > MAX_RENDER_BYTES
        || new_bytes.len() > MAX_RENDER_BYTES
    {
        return (0, 0);
    }

    let old_text = String::from_utf8_lossy(old_bytes);
    let new_text = String::from_utf8_lossy(new_bytes);
    let diff = TextDiff::from_lines(old_text.as_ref(), new_text.as_ref());

    let mut added = 0usize;
    let mut removed = 0usize;
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => added += 1,
            ChangeTag::Delete => removed += 1,
            ChangeTag::Equal => {}
        }
    }
    (added, removed)
}

/// Computes both unified and side-by-side line diffs with 1-based line numbers, contiguous
/// change hunk indices, and word-level inline highlights on paired edited lines.
/// Returns `None` if either snapshot exceeds `MAX_RENDER_BYTES`.
pub fn compute_diff(old_bytes: &[u8], new_bytes: &[u8]) -> Option<DocumentDiff> {
    if old_bytes.len() > MAX_RENDER_BYTES || new_bytes.len() > MAX_RENDER_BYTES {
        return None;
    }

    let old_text = String::from_utf8_lossy(old_bytes);
    let new_text = String::from_utf8_lossy(new_bytes);
    let diff = TextDiff::from_lines(old_text.as_ref(), new_text.as_ref());

    let mut lines: Vec<DiffLine> = Vec::new();
    let mut split_rows: Vec<SplitDiffRow> = Vec::new();
    let mut hunks: Vec<HunkPatch> = Vec::new();
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut hunk_count = 0usize;

    for_each_diff_segment(&diff, |segment| match segment {
        DiffSegment::Hunk(hunk) => {
            let hunk_idx = hunk.hunk_index;
            hunk_count += 1;
            let del_count = hunk.old_len;
            let ins_count = hunk.new_len;
            removed_lines += del_count;
            added_lines += ins_count;

            let pair_count = del_count.max(ins_count);
            let mut del_spans_list: Vec<Vec<InlineSpan>> = vec![Vec::new(); del_count];
            let mut ins_spans_list: Vec<Vec<InlineSpan>> = vec![Vec::new(); ins_count];

            let del_stripped: Vec<String> = hunk
                .old_raw
                .iter()
                .map(|raw| raw.trim_end_matches(['\n', '\r']).to_string())
                .collect();
            let ins_stripped: Vec<String> = hunk
                .new_raw
                .iter()
                .map(|raw| raw.trim_end_matches(['\n', '\r']).to_string())
                .collect();
            let mut del_display = del_stripped.clone();
            let mut ins_display = ins_stripped.clone();

            for k in 0..del_count.min(ins_count) {
                // If stripped text matches but raw differs, only spacing or line endings changed.
                let old_raw = hunk.old_raw[k];
                let new_raw = hunk.new_raw[k];
                if old_raw != new_raw
                    && strip_whitespace_and_eol(old_raw) == strip_whitespace_and_eol(new_raw)
                {
                    let old_vis = visualize_whitespace_chars(old_raw);
                    let new_vis = visualize_whitespace_chars(new_raw);
                    let (left_spans, right_spans) = compute_word_spans(&old_vis, &new_vis);
                    del_display[k] = old_vis;
                    ins_display[k] = new_vis;
                    del_spans_list[k] = left_spans;
                    ins_spans_list[k] = right_spans;
                } else {
                    let (left_spans, right_spans) =
                        compute_word_spans(&del_stripped[k], &ins_stripped[k]);
                    del_spans_list[k] = left_spans;
                    ins_spans_list[k] = right_spans;
                }
            }

            for i in 0..del_count {
                lines.push(DiffLine {
                    kind: DiffLineKind::Delete,
                    old_line: Some(hunk.old_start + i + 1),
                    new_line: None,
                    text: del_display[i].clone(),
                    spans: del_spans_list[i].clone(),
                    hunk_index: Some(hunk_idx),
                });
            }
            for i in 0..ins_count {
                lines.push(DiffLine {
                    kind: DiffLineKind::Insert,
                    old_line: None,
                    new_line: Some(hunk.new_start + i + 1),
                    text: ins_display[i].clone(),
                    spans: ins_spans_list[i].clone(),
                    hunk_index: Some(hunk_idx),
                });
            }

            for k in 0..pair_count {
                let left = (k < del_count).then(|| SplitDiffCell {
                    line_no: Some(hunk.old_start + k + 1),
                    kind: DiffLineKind::Delete,
                    text: del_display[k].clone(),
                    spans: del_spans_list[k].clone(),
                    hunk_index: Some(hunk_idx),
                });
                let right = (k < ins_count).then(|| SplitDiffCell {
                    line_no: Some(hunk.new_start + k + 1),
                    kind: DiffLineKind::Insert,
                    text: ins_display[k].clone(),
                    spans: ins_spans_list[k].clone(),
                    hunk_index: Some(hunk_idx),
                });
                split_rows.push(SplitDiffRow {
                    left,
                    right,
                    hunk_index: Some(hunk_idx),
                });
            }

            hunks.push(HunkPatch {
                hunk_index: hunk_idx,
                old_start: hunk.old_start,
                old_len: del_count,
                new_start: hunk.new_start,
                new_len: ins_count,
                old_lines: hunk
                    .old_raw
                    .iter()
                    .map(|raw| strip_eol(raw).to_string())
                    .collect(),
                added_lines: ins_count,
                removed_lines: del_count,
            });
        }
        DiffSegment::Equal {
            old_index,
            new_index,
            raw,
        } => {
            let text = raw.trim_end_matches(['\n', '\r']).to_string();
            let old_no = Some(old_index + 1);
            let new_no = Some(new_index + 1);
            lines.push(DiffLine {
                kind: DiffLineKind::Equal,
                old_line: old_no,
                new_line: new_no,
                text: text.clone(),
                spans: Vec::new(),
                hunk_index: None,
            });
            split_rows.push(SplitDiffRow {
                left: Some(SplitDiffCell {
                    line_no: old_no,
                    kind: DiffLineKind::Equal,
                    text: text.clone(),
                    spans: Vec::new(),
                    hunk_index: None,
                }),
                right: Some(SplitDiffCell {
                    line_no: new_no,
                    kind: DiffLineKind::Equal,
                    text,
                    spans: Vec::new(),
                    hunk_index: None,
                }),
                hunk_index: None,
            });
        }
    });

    let whitespace_only = old_bytes != new_bytes
        && strip_whitespace_and_eol(old_text.as_ref())
            == strip_whitespace_and_eol(new_text.as_ref());
    let notice = if whitespace_only {
        Some("Only spacing or line endings changed".to_string())
    } else {
        None
    };

    Some(DocumentDiff {
        lines,
        split_rows,
        hunks,
        added_lines,
        removed_lines,
        hunk_count,
        whitespace_only,
        notice,
    })
}

/// Reverts a single contiguous change hunk from `current_bytes` back to the corresponding lines in
/// `reviewed_bytes`, recomputing the diff in Rust so callers cannot inject line ranges.
pub fn apply_hunk_revert(
    current_bytes: &[u8],
    reviewed_bytes: &[u8],
    hunk_index: usize,
) -> Result<Vec<u8>, CoreError> {
    if current_bytes.len() > MAX_RENDER_BYTES || reviewed_bytes.len() > MAX_RENDER_BYTES {
        return Err(CoreError::History(
            "file exceeds the maximum size for hunk revert".to_string(),
        ));
    }

    let current_str = std::str::from_utf8(current_bytes)
        .map_err(|_| CoreError::History("current file is not valid UTF-8".to_string()))?;
    let reviewed_str = std::str::from_utf8(reviewed_bytes)
        .map_err(|_| CoreError::History("reviewed snapshot is not valid UTF-8".to_string()))?;

    let eol = detect_line_ending(current_bytes)?;
    let current_trailing_newline = current_bytes.ends_with(b"\n");

    let diff = TextDiff::from_lines(reviewed_str, current_str);
    let mut target: Option<(usize, usize, Vec<String>, bool)> = None;
    let mut result_lines: Vec<String> = Vec::new();
    let mut hunk_count = 0usize;

    for_each_diff_segment(&diff, |segment| match segment {
        DiffSegment::Hunk(hunk) => {
            hunk_count += 1;
            result_lines.extend(hunk.new_raw.iter().map(|raw| strip_eol(raw).to_string()));
            if hunk.hunk_index == hunk_index {
                let old_lines = hunk
                    .old_raw
                    .iter()
                    .map(|raw| strip_eol(raw).to_string())
                    .collect();
                let old_ends_with_nl = hunk
                    .old_raw
                    .last()
                    .is_some_and(|raw| raw.ends_with('\n') || raw.ends_with('\r'));
                target = Some((hunk.new_start, hunk.new_len, old_lines, old_ends_with_nl));
            }
        }
        DiffSegment::Equal { raw, .. } => {
            result_lines.push(strip_eol(raw).to_string());
        }
    });

    let Some((new_start, new_len, old_lines, old_ends_with_nl)) = target else {
        return Err(CoreError::History(format!(
            "hunk index {hunk_index} out of range ({hunk_count} hunks)"
        )));
    };

    let orig_len = result_lines.len();
    let end = new_start
        .checked_add(new_len)
        .filter(|&end| end <= orig_len)
        .ok_or_else(|| CoreError::History("computed hunk range is out of bounds".to_string()))?;

    let replaces_end = end == orig_len;
    let old_was_empty = old_lines.is_empty();
    result_lines.splice(new_start..end, old_lines);

    if result_lines.is_empty() {
        return Ok(Vec::new());
    }

    let trailing_newline = if replaces_end {
        if old_was_empty {
            true
        } else {
            old_ends_with_nl
        }
    } else {
        current_trailing_newline
    };

    let mut out = result_lines.join(eol);
    if trailing_newline {
        out.push_str(eol);
    }
    Ok(out.into_bytes())
}

fn compute_word_spans(old_line: &str, new_line: &str) -> (Vec<InlineSpan>, Vec<InlineSpan>) {
    if old_line.len() > MAX_WORD_DIFF_CHARS || new_line.len() > MAX_WORD_DIFF_CHARS {
        return (Vec::new(), Vec::new());
    }
    let word_diff = TextDiff::from_words(old_line, new_line);
    let mut left: Vec<InlineSpan> = Vec::new();
    let mut right: Vec<InlineSpan> = Vec::new();

    for change in word_diff.iter_all_changes() {
        let text = change.value();
        if text.is_empty() {
            continue;
        }
        match change.tag() {
            ChangeTag::Equal => {
                push_span(&mut left, text, false);
                push_span(&mut right, text, false);
            }
            ChangeTag::Delete => push_span(&mut left, text, true),
            ChangeTag::Insert => push_span(&mut right, text, true),
        }
    }

    (left, right)
}

fn push_span(target: &mut Vec<InlineSpan>, text: &str, changed: bool) {
    if let Some(last) = target.last_mut()
        && last.changed == changed
    {
        last.text.push_str(text);
        return;
    }
    target.push(InlineSpan {
        text: text.to_string(),
        changed,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_append_highlights_last_line_as_single_hunk() {
        let before = b"# Plan: add login\n- add a users table\n";
        let after = b"# Plan: add login\n- add a users table\n- also drop the old users table\n";

        assert_eq!(diff_stats(before, after), (1, 0));
        let d = compute_diff(before, after).unwrap();
        assert_eq!(d.added_lines, 1);
        assert_eq!(d.removed_lines, 0);
        assert_eq!(d.hunk_count, 1);
        assert_eq!(d.lines.len(), 3);
        assert_eq!(d.lines[2].kind, DiffLineKind::Insert);
        assert_eq!(d.lines[2].new_line, Some(3));
        assert_eq!(d.lines[2].hunk_index, Some(0));
        assert_eq!(d.lines[2].text, "- also drop the old users table");
        assert_eq!(d.split_rows.len(), 3);
        assert!(d.split_rows[2].left.is_none());
        assert_eq!(
            d.split_rows[2].right.as_ref().unwrap().text,
            "- also drop the old users table"
        );
    }

    #[test]
    fn deletes_lines_only_on_left_side() {
        let before = b"keep\nremove me\nend\n";
        let after = b"keep\nend\n";

        assert_eq!(diff_stats(before, after), (0, 1));
        let d = compute_diff(before, after).unwrap();
        assert_eq!(d.hunk_count, 1);
        assert_eq!(d.removed_lines, 1);
        assert_eq!(d.added_lines, 0);
        assert_eq!(d.split_rows.len(), 3);
        let row = &d.split_rows[1];
        assert_eq!(row.left.as_ref().unwrap().kind, DiffLineKind::Delete);
        assert_eq!(row.left.as_ref().unwrap().text, "remove me");
        assert!(row.right.is_none());
    }

    #[test]
    fn edited_lines_pair_side_by_side_with_word_spans() {
        let before = b"Use sqlite cache for fast startup.\n";
        let after = b"Use postgres pool for fast startup.\n";

        let d = compute_diff(before, after).unwrap();
        assert_eq!(d.hunk_count, 1);
        assert_eq!(d.split_rows.len(), 1);
        let left = d.split_rows[0].left.as_ref().unwrap();
        let right = d.split_rows[0].right.as_ref().unwrap();
        assert_eq!(left.kind, DiffLineKind::Delete);
        assert_eq!(right.kind, DiffLineKind::Insert);
        assert!(
            left.spans
                .iter()
                .any(|s| s.changed && s.text.contains("sqlite"))
        );
        assert!(
            right
                .spans
                .iter()
                .any(|s| s.changed && s.text.contains("postgres"))
        );
        assert!(
            left.spans
                .iter()
                .any(|s| !s.changed && s.text.contains("fast startup"))
        );
    }

    #[test]
    fn handles_empty_files_cleanly() {
        let empty = b"";
        let some = b"hello\nworld\n";

        let eq = compute_diff(empty, empty).unwrap();
        assert_eq!(eq.hunk_count, 0);
        assert!(eq.lines.is_empty());
        assert!(eq.split_rows.is_empty());

        let added = compute_diff(empty, some).unwrap();
        assert_eq!(added.added_lines, 2);
        assert_eq!(added.removed_lines, 0);
        assert_eq!(added.hunk_count, 1);

        let removed = compute_diff(some, empty).unwrap();
        assert_eq!(removed.added_lines, 0);
        assert_eq!(removed.removed_lines, 2);
        assert_eq!(removed.hunk_count, 1);
    }

    #[test]
    fn groups_separate_edits_into_distinct_hunks() {
        let before = b"a\nb\nc\nd\ne\n";
        let after = b"a\nB\nc\nd\ne\nf\ng\n";

        let d = compute_diff(before, after).unwrap();
        assert_eq!(d.added_lines, 3);
        assert_eq!(d.removed_lines, 1);
        assert_eq!(d.hunk_count, 2);

        let hunk0 = d.lines.iter().filter(|l| l.hunk_index == Some(0)).count();
        let hunk1 = d.lines.iter().filter(|l| l.hunk_index == Some(1)).count();
        assert_eq!(hunk0, 2); // delete b + insert B
        assert_eq!(hunk1, 2); // insert f + insert g
    }

    #[test]
    fn skips_diff_over_max_render_bytes() {
        let big = vec![b'a'; MAX_RENDER_BYTES + 1];
        assert_eq!(diff_stats(&big, b"a"), (0, 0));
        assert!(compute_diff(&big, b"a").is_none());
    }

    #[test]
    fn hunks_metadata_matches_totals_and_diff_lines() {
        let before = b"a\nb\nc\nd\ne\nf\n";
        let after = b"A\nb\nc\ne\nf\ng\nh\n";

        let d = compute_diff(before, after).unwrap();
        assert_eq!(d.hunks.len(), d.hunk_count);
        assert_eq!(d.hunk_count, 3);
        assert_eq!(
            d.hunks.iter().map(|h| h.added_lines).sum::<usize>(),
            d.added_lines
        );
        assert_eq!(
            d.hunks.iter().map(|h| h.removed_lines).sum::<usize>(),
            d.removed_lines
        );

        assert_eq!(
            d.hunks[0],
            HunkPatch {
                hunk_index: 0,
                old_start: 0,
                old_len: 1,
                new_start: 0,
                new_len: 1,
                old_lines: vec!["a".to_string()],
                added_lines: 1,
                removed_lines: 1,
            }
        );
        assert_eq!(
            d.hunks[1],
            HunkPatch {
                hunk_index: 1,
                old_start: 3,
                old_len: 1,
                new_start: 3,
                new_len: 0,
                old_lines: vec!["d".to_string()],
                added_lines: 0,
                removed_lines: 1,
            }
        );
        assert_eq!(
            d.hunks[2],
            HunkPatch {
                hunk_index: 2,
                old_start: 6,
                old_len: 0,
                new_start: 5,
                new_len: 2,
                old_lines: Vec::new(),
                added_lines: 2,
                removed_lines: 0,
            }
        );

        for h in &d.hunks {
            let line_count = d
                .lines
                .iter()
                .filter(|l| l.hunk_index == Some(h.hunk_index))
                .count();
            assert_eq!(line_count, h.added_lines + h.removed_lines);
        }
    }

    #[test]
    fn revert_middle_hunk_leaves_other_hunks_untouched() {
        let reviewed = b"h0-old\nkeep1\nh1-old\nkeep2\nh2-old\n";
        let current = b"h0-new\nkeep1\nh1-new\nkeep2\nh2-new\n";

        let reverted = apply_hunk_revert(current, reviewed, 1).unwrap();
        assert_eq!(reverted, b"h0-new\nkeep1\nh1-old\nkeep2\nh2-new\n");
    }

    #[test]
    fn revert_insert_only_hunk_removes_only_inserted_lines() {
        let reviewed = b"first\nlast\n";
        let current = b"first\nadded1\nadded2\nlast\n";

        let reverted = apply_hunk_revert(current, reviewed, 0).unwrap();
        assert_eq!(reverted, reviewed);

        let cleared = apply_hunk_revert(b"only\n", b"", 0).unwrap();
        assert!(cleared.is_empty());
    }

    #[test]
    fn revert_delete_only_hunk_restores_deleted_lines_at_exact_position() {
        let reviewed = b"top\nremoved1\nremoved2\nbottom\n";
        let current = b"top\nbottom\n";

        let reverted = apply_hunk_revert(current, reviewed, 0).unwrap();
        assert_eq!(reverted, reviewed);

        let reviewed_tail = b"top\nremoved-tail\n";
        let current_tail = b"top\n";
        assert_eq!(
            apply_hunk_revert(current_tail, reviewed_tail, 0).unwrap(),
            reviewed_tail
        );
    }

    #[test]
    fn revert_preserves_crlf_line_endings() {
        let reviewed = b"a\r\nb\r\nc\r\n";
        let current = b"a\r\nB\r\nc\r\n";

        let reverted = apply_hunk_revert(current, reviewed, 0).unwrap();
        assert_eq!(reverted, b"a\r\nb\r\nc\r\n");

        // Also normalizes restored lines from an LF reviewed snapshot to current CRLF style.
        let reverted_from_lf = apply_hunk_revert(current, b"a\nb\nc\n", 0).unwrap();
        assert_eq!(reverted_from_lf, b"a\r\nb\r\nc\r\n");
    }

    #[test]
    fn revert_preserves_missing_trailing_newline() {
        let reviewed = b"h0\nkeep\nh1\nkeep2\nh2";
        let current = b"h0\nkeep\nH1\nkeep2\nH2";

        // Middle hunk keeps current file's missing trailing newline.
        let reverted_mid = apply_hunk_revert(current, reviewed, 0).unwrap();
        assert_eq!(reverted_mid, b"h0\nkeep\nh1\nkeep2\nH2");

        // Trailing hunk preserves missing trailing newline when reviewed also omits it.
        let reverted_tail = apply_hunk_revert(current, reviewed, 1).unwrap();
        assert_eq!(reverted_tail, b"h0\nkeep\nH1\nkeep2\nh2");

        // Delete-only middle hunk on a no-trailing-newline file preserves no trailing newline.
        let reverted_del = apply_hunk_revert(b"a\nc", b"a\nb\nc", 0).unwrap();
        assert_eq!(reverted_del, b"a\nb\nc");

        // Trailing hunk where current added a newline restores reviewed's missing newline.
        let reverted_added_nl = apply_hunk_revert(b"a\nb\nc\n", b"a\nb", 0).unwrap();
        assert_eq!(reverted_added_nl, b"a\nb");
    }

    #[test]
    fn revert_refuses_mixed_line_endings_and_bare_cr() {
        let reviewed = b"a\nb\nc\n";
        let mixed_crlf_lf = b"a\r\nB\nc\n";
        let err = apply_hunk_revert(mixed_crlf_lf, reviewed, 0).unwrap_err();
        assert!(err.to_string().contains("line endings"));

        let bare_cr = b"a\rB\rc\r";
        let err = apply_hunk_revert(bare_cr, reviewed, 0).unwrap_err();
        assert!(err.to_string().contains("line endings"));
    }

    #[test]
    fn revert_rejects_out_of_range_hunk_and_invalid_inputs() {
        let err = apply_hunk_revert(b"a\nB\n", b"a\nb\n", 1).unwrap_err();
        assert!(err.to_string().contains("out of range"));

        let err = apply_hunk_revert(b"a\n", b"a\n", 0).unwrap_err();
        assert!(err.to_string().contains("out of range"));

        let big = vec![b'a'; MAX_RENDER_BYTES + 1];
        let err = apply_hunk_revert(&big, b"a\n", 0).unwrap_err();
        assert!(err.to_string().contains("maximum size"));

        let err = apply_hunk_revert(b"\xff\xfe", b"a\n", 0).unwrap_err();
        assert!(err.to_string().contains("UTF-8"));
    }
}
