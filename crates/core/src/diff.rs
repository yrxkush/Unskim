use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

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
pub struct DocumentDiff {
    pub lines: Vec<DiffLine>,
    #[serde(default)]
    pub split_rows: Vec<SplitDiffRow>,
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
            added_lines: 0,
            removed_lines: 0,
            hunk_count: 0,
            whitespace_only: false,
            notice: Some(message.into()),
        }
    }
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
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut hunk_count = 0usize;

    let mut pending_deletes: Vec<(usize, String, String)> = Vec::new();
    let mut pending_inserts: Vec<(usize, String, String)> = Vec::new();

    let flush_hunk = |pending_deletes: &mut Vec<(usize, String, String)>,
                      pending_inserts: &mut Vec<(usize, String, String)>,
                      lines: &mut Vec<DiffLine>,
                      split_rows: &mut Vec<SplitDiffRow>,
                      added_lines: &mut usize,
                      removed_lines: &mut usize,
                      hunk_count: &mut usize| {
        if pending_deletes.is_empty() && pending_inserts.is_empty() {
            return;
        }
        let hunk_idx = *hunk_count;
        *hunk_count += 1;
        let del_count = pending_deletes.len();
        let ins_count = pending_inserts.len();
        *removed_lines += del_count;
        *added_lines += ins_count;

        let pair_count = del_count.max(ins_count);
        let mut del_spans_list: Vec<Vec<InlineSpan>> = vec![Vec::new(); del_count];
        let mut ins_spans_list: Vec<Vec<InlineSpan>> = vec![Vec::new(); ins_count];

        let mut del_display: Vec<String> =
            pending_deletes.iter().map(|(_, t, _)| t.clone()).collect();
        let mut ins_display: Vec<String> =
            pending_inserts.iter().map(|(_, t, _)| t.clone()).collect();

        for k in 0..del_count.min(ins_count) {
            // If stripped text matches but raw differs, only spacing or line endings changed.
            let old_raw = &pending_deletes[k].2;
            let new_raw = &pending_inserts[k].2;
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
                    compute_word_spans(&pending_deletes[k].1, &pending_inserts[k].1);
                del_spans_list[k] = left_spans;
                ins_spans_list[k] = right_spans;
            }
        }

        for (i, (old_no, _, _)) in pending_deletes.iter().enumerate() {
            lines.push(DiffLine {
                kind: DiffLineKind::Delete,
                old_line: Some(*old_no),
                new_line: None,
                text: del_display[i].clone(),
                spans: del_spans_list[i].clone(),
                hunk_index: Some(hunk_idx),
            });
        }
        for (i, (new_no, _, _)) in pending_inserts.iter().enumerate() {
            lines.push(DiffLine {
                kind: DiffLineKind::Insert,
                old_line: None,
                new_line: Some(*new_no),
                text: ins_display[i].clone(),
                spans: ins_spans_list[i].clone(),
                hunk_index: Some(hunk_idx),
            });
        }

        for k in 0..pair_count {
            let left = pending_deletes.get(k).map(|(old_no, _, _)| SplitDiffCell {
                line_no: Some(*old_no),
                kind: DiffLineKind::Delete,
                text: del_display[k].clone(),
                spans: del_spans_list[k].clone(),
                hunk_index: Some(hunk_idx),
            });
            let right = pending_inserts.get(k).map(|(new_no, _, _)| SplitDiffCell {
                line_no: Some(*new_no),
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

        pending_deletes.clear();
        pending_inserts.clear();
    };

    for change in diff.iter_all_changes() {
        let raw_val = change.value().to_string();
        let text = change.value().trim_end_matches(['\n', '\r']).to_string();
        match change.tag() {
            ChangeTag::Delete => {
                pending_deletes.push((
                    change.old_index().map(|i| i + 1).unwrap_or(0),
                    text,
                    raw_val,
                ));
            }
            ChangeTag::Insert => {
                pending_inserts.push((
                    change.new_index().map(|i| i + 1).unwrap_or(0),
                    text,
                    raw_val,
                ));
            }
            ChangeTag::Equal => {
                flush_hunk(
                    &mut pending_deletes,
                    &mut pending_inserts,
                    &mut lines,
                    &mut split_rows,
                    &mut added_lines,
                    &mut removed_lines,
                    &mut hunk_count,
                );
                let old_no = change.old_index().map(|i| i + 1);
                let new_no = change.new_index().map(|i| i + 1);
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
        }
    }

    flush_hunk(
        &mut pending_deletes,
        &mut pending_inserts,
        &mut lines,
        &mut split_rows,
        &mut added_lines,
        &mut removed_lines,
        &mut hunk_count,
    );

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
        added_lines,
        removed_lines,
        hunk_count,
        whitespace_only,
        notice,
    })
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
}
