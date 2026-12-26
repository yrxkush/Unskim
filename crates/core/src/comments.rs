use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CommentStatus {
    Open,
    Outdated,
    Resolved,
}

impl CommentStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            CommentStatus::Open => "open",
            CommentStatus::Outdated => "outdated",
            CommentStatus::Resolved => "resolved",
        }
    }

    pub fn parse(raw: &str) -> Self {
        Self::parse_strict(raw).unwrap_or(CommentStatus::Open)
    }

    pub fn parse_strict(raw: &str) -> Option<Self> {
        match raw {
            "open" => Some(CommentStatus::Open),
            "outdated" => Some(CommentStatus::Outdated),
            "resolved" => Some(CommentStatus::Resolved),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommentRow {
    pub id: i64,
    pub file_id: i64,
    pub quote: String,
    pub heading: Option<String>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub body: String,
    pub status: CommentStatus,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteAnchor {
    pub line_start: usize,
    pub line_end: usize,
    pub heading: Option<String>,
}

struct TokenSpan {
    start: usize,
    end: usize,
    line_no: usize,
}

/// Locates `quote` inside `source` (1-based inclusive line numbers) and captures the nearest
/// preceding Markdown heading outside fenced code blocks. Falls back to an O(N) single-pass
/// normalized-whitespace scan when inline formatting/breaks differ slightly from raw Markdown.
pub fn find_quote_anchor(source: &str, quote: &str) -> Option<QuoteAnchor> {
    let trimmed = quote.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lines: Vec<&str> = source.lines().collect();
    if lines.is_empty() {
        return None;
    }

    // 1. Exact byte substring search in source.
    if let Some(pos) = source.find(trimmed) {
        let line_start = source[..pos].bytes().filter(|&b| b == b'\n').count() + 1;
        let span_newlines = trimmed.bytes().filter(|&b| b == b'\n').count();
        let line_end = (line_start + span_newlines).min(lines.len());
        let heading = nearest_heading(&lines, line_start);
        return Some(QuoteAnchor {
            line_start,
            line_end,
            heading,
        });
    }

    // 2. Single-pass normalized-whitespace match (O(source.len()) time and memory).
    let norm_quote = normalize_ws(trimmed);
    if norm_quote.is_empty() {
        return None;
    }

    let mut norm_source = String::with_capacity(source.len());
    let mut tokens: Vec<TokenSpan> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        for word in line.split_whitespace() {
            if !norm_source.is_empty() {
                norm_source.push(' ');
            }
            let start = norm_source.len();
            norm_source.push_str(word);
            let end = norm_source.len();
            tokens.push(TokenSpan {
                start,
                end,
                line_no,
            });
        }
    }

    let pos = norm_source.find(&norm_quote)?;
    let match_end = pos + norm_quote.len();

    let first_idx = tokens.partition_point(|tok| tok.end <= pos);
    let last_idx = tokens
        .partition_point(|tok| tok.start < match_end)
        .saturating_sub(1);
    if first_idx >= tokens.len() || last_idx < first_idx {
        return None;
    }

    let line_start = tokens[first_idx].line_no;
    let line_end = tokens[last_idx].line_no;
    let heading = nearest_heading(&lines, line_start);
    Some(QuoteAnchor {
        line_start,
        line_end,
        heading,
    })
}

/// Formats open/outdated review comments for pasting directly into a coding agent.
/// Skips `resolved` comments unless none remain open/outdated.
/// Escapes dynamic backtick fences around `file_path` and neutralizes control/newline breaks
/// in untrusted heading metadata.
pub fn format_comments_for_agent(file_path: &str, comments: &[CommentRow]) -> Option<String> {
    let active: Vec<&CommentRow> = comments
        .iter()
        .filter(|c| c.status != CommentStatus::Resolved)
        .collect();
    if active.is_empty() {
        return None;
    }

    let clean_path = sanitize_single_line(file_path);
    let path_fence = backtick_fence(&clean_path);
    let mut out = format!("Review comments for {path_fence}{clean_path}{path_fence}:\n");
    for (idx, comment) in active.iter().enumerate() {
        out.push('\n');
        let mut meta_parts = Vec::new();
        match (comment.line_start, comment.line_end) {
            (Some(s), Some(e)) if s == e => meta_parts.push(format!("Line {s}")),
            (Some(s), Some(e)) => meta_parts.push(format!("Lines {s}-{e}")),
            (Some(s), None) => meta_parts.push(format!("Line {s}")),
            _ => meta_parts.push("Selection".to_string()),
        }
        if let Some(heading) = &comment.heading {
            let safe_heading = sanitize_single_line(heading).replace('"', "\\\"");
            if !safe_heading.is_empty() {
                meta_parts.push(format!("under \"{safe_heading}\""));
            }
        }
        if comment.status == CommentStatus::Outdated {
            meta_parts.push("[outdated]".to_string());
        }
        out.push_str(&format!("{}. {}:\n", idx + 1, meta_parts.join(" ")));
        for line in comment.quote.split('\n') {
            let trimmed_cr = line.trim_end_matches('\r');
            out.push_str(&format!("> {trimmed_cr}\n"));
        }
        out.push_str(&format!("Comment: {}\n", comment.body.trim()));
    }

    Some(out)
}

fn nearest_heading(lines: &[&str], line_start: usize) -> Option<String> {
    let end = line_start.min(lines.len());
    let mut fence: Option<(u8, usize)> = None;
    let mut last_heading: Option<String> = None;

    for line in &lines[..end] {
        let trimmed = line.trim_start();
        if let Some((marker, min_len)) = fence {
            let count = trimmed.bytes().take_while(|&b| b == marker).count();
            if count >= min_len && trimmed[count..].trim().is_empty() {
                fence = None;
            }
            continue;
        }

        let first = trimmed.as_bytes().first().copied();
        if matches!(first, Some(b'`') | Some(b'~')) {
            let marker = first.unwrap_or(b'`');
            let count = trimmed.bytes().take_while(|&b| b == marker).count();
            if count >= 3 {
                fence = Some((marker, count));
                continue;
            }
        }

        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) {
            let rest = &trimmed[hashes..];
            if rest.starts_with(' ') || rest.starts_with('\t') {
                let text = rest.trim();
                if !text.is_empty() {
                    last_heading = Some(text.to_string());
                }
            }
        }
    }
    last_heading
}

fn backtick_fence(text: &str) -> String {
    let mut max_run = 0usize;
    let mut cur = 0usize;
    for b in text.bytes() {
        if b == b'`' {
            cur += 1;
            if cur > max_run {
                max_run = cur;
            }
        } else {
            cur = 0;
        }
    }
    "`".repeat(max_run + 1)
}

fn sanitize_single_line(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn normalize_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_exact_quote_line_range_and_heading() {
        let doc = "# Plan: add login\n\n## Migration\n- add a users table\n- also drop the old users table\n";
        let anchor = find_quote_anchor(doc, "- also drop the old users table").unwrap();
        assert_eq!(anchor.line_start, 5);
        assert_eq!(anchor.line_end, 5);
        assert_eq!(anchor.heading.as_deref(), Some("Migration"));
    }

    #[test]
    fn finds_quote_with_normalized_whitespace() {
        let doc = "# Auth\n\nRotate   refresh\ntokens on every use.\n";
        let anchor = find_quote_anchor(doc, "Rotate refresh tokens").unwrap();
        assert_eq!(anchor.line_start, 3);
        assert_eq!(anchor.line_end, 4);
        assert_eq!(anchor.heading.as_deref(), Some("Auth"));
    }

    #[test]
    fn formats_comments_cleanly_and_skips_resolved() {
        let comments = vec![
            CommentRow {
                id: 1,
                file_id: 1,
                quote: "- also drop the old users table".to_string(),
                heading: Some("Migration".to_string()),
                line_start: Some(5),
                line_end: Some(5),
                body: "Keep the old table for one release.".to_string(),
                status: CommentStatus::Open,
                created_at: 0,
            },
            CommentRow {
                id: 2,
                file_id: 1,
                quote: "old quote".to_string(),
                heading: None,
                line_start: Some(2),
                line_end: Some(2),
                body: "Already fixed.".to_string(),
                status: CommentStatus::Resolved,
                created_at: 0,
            },
            CommentRow {
                id: 3,
                file_id: 1,
                quote: "line a\nline b".to_string(),
                heading: None,
                line_start: Some(7),
                line_end: Some(8),
                body: "Split these steps.".to_string(),
                status: CommentStatus::Outdated,
                created_at: 0,
            },
        ];

        let text = format_comments_for_agent("/repo/plan.md", &comments).unwrap();
        assert!(text.contains("Review comments for `/repo/plan.md`:"));
        assert!(text.contains("1. Line 5 under \"Migration\":"));
        assert!(text.contains("> - also drop the old users table"));
        assert!(text.contains("Comment: Keep the old table for one release."));
        assert!(text.contains("2. Lines 7-8 [outdated]:"));
        assert!(!text.contains("Already fixed."));
    }
}
