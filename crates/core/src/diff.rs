use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

use crate::render::MAX_RENDER_BYTES;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Equal,
    Insert,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
    /// Contiguous hunk index for `Insert`/`Delete` runs so `n`/`p` jump between changes.
    pub hunk_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentDiff {
    pub lines: Vec<DiffLine>,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub hunk_count: usize,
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

/// Computes a line-oriented diff with 1-based line numbers and contiguous change hunk indices.
/// Returns `None` if either snapshot exceeds `MAX_RENDER_BYTES`.
pub fn compute_diff(old_bytes: &[u8], new_bytes: &[u8]) -> Option<DocumentDiff> {
    if old_bytes.len() > MAX_RENDER_BYTES || new_bytes.len() > MAX_RENDER_BYTES {
        return None;
    }

    let old_text = String::from_utf8_lossy(old_bytes);
    let new_text = String::from_utf8_lossy(new_bytes);
    let diff = TextDiff::from_lines(old_text.as_ref(), new_text.as_ref());

    let mut lines = Vec::new();
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut hunk_count = 0usize;
    let mut in_hunk = false;

    for change in diff.iter_all_changes() {
        let kind = match change.tag() {
            ChangeTag::Equal => DiffLineKind::Equal,
            ChangeTag::Insert => DiffLineKind::Insert,
            ChangeTag::Delete => DiffLineKind::Delete,
        };

        let hunk_index = match kind {
            DiffLineKind::Equal => {
                in_hunk = false;
                None
            }
            DiffLineKind::Insert | DiffLineKind::Delete => {
                if !in_hunk {
                    hunk_count += 1;
                    in_hunk = true;
                }
                match kind {
                    DiffLineKind::Insert => added_lines += 1,
                    DiffLineKind::Delete => removed_lines += 1,
                    DiffLineKind::Equal => {}
                }
                Some(hunk_count - 1)
            }
        };

        let text = change.value().trim_end_matches(['\n', '\r']).to_string();

        lines.push(DiffLine {
            kind,
            old_line: change.old_index().map(|i| i + 1),
            new_line: change.new_index().map(|i| i + 1),
            text,
            hunk_index,
        });
    }

    Some(DocumentDiff {
        lines,
        added_lines,
        removed_lines,
        hunk_count,
    })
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
