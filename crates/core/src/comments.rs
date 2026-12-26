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
        match raw {
            "outdated" => CommentStatus::Outdated,
            "resolved" => CommentStatus::Resolved,
            _ => CommentStatus::Open,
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

/// Locates `quote` inside `source` (1-based inclusive line numbers) and captures the nearest
/// preceding Markdown heading. Falls back to normalized-whitespace matching when the quote
/// came from rendered HTML where inline formatting/breaks differ slightly from raw Markdown.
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

    // 2. Line-by-line normalized-whitespace window match (handles rendered selection spacing).
    let norm_quote = normalize_ws(trimmed);
    if norm_quote.is_empty() {
        return None;
    }
    let quote_line_count = trimmed.lines().count().max(1);
    let max_window = (quote_line_count + 2).min(lines.len());
    for window in 1..=max_window {
        for start_idx in 0..=lines.len() - window {
            let candidate = lines[start_idx..start_idx + window].join(" ");
            if normalize_ws(&candidate).contains(&norm_quote) {
                let line_start = start_idx + 1;
                let line_end = start_idx + window;
                let heading = nearest_heading(&lines, line_start);
                return Some(QuoteAnchor {
                    line_start,
                    line_end,
                    heading,
                });
            }
        }
    }

    None
}

/// Formats open/outdated review comments for pasting directly into a coding agent.
/// Skips `resolved` comments unless none remain open/outdated.
pub fn format_comments_for_agent(file_path: &str, comments: &[CommentRow]) -> Option<String> {
    let active: Vec<&CommentRow> = comments
        .iter()
        .filter(|c| c.status != CommentStatus::Resolved)
        .collect();
    if active.is_empty() {
        return None;
    }

    let mut out = format!("Review comments for `{file_path}`:\n");
    for (idx, comment) in active.iter().enumerate() {
        out.push('\n');
        let mut meta_parts = Vec::new();
        match (comment.line_start, comment.line_end) {
            (Some(s), Some(e)) if s == e => meta_parts.push(format!("Line {s}")),
            (Some(s), Some(e)) => meta_parts.push(format!("Lines {s}-{e}")),
            (Some(s), None) => meta_parts.push(format!("Line {s}")),
            _ => meta_parts.push("Selection".to_string()),
        }
        if let Some(heading) = &comment.heading
            && !heading.is_empty()
        {
            meta_parts.push(format!("under \"{heading}\""));
        }
        if comment.status == CommentStatus::Outdated {
            meta_parts.push("[outdated]".to_string());
        }
        out.push_str(&format!("{}. {}:\n", idx + 1, meta_parts.join(" ")));
        for line in comment.quote.lines() {
            out.push_str(&format!("> {line}\n"));
        }
        out.push_str(&format!("Comment: {}\n", comment.body.trim()));
    }

    Some(out)
}

fn nearest_heading(lines: &[&str], line_start: usize) -> Option<String> {
    let end = line_start.min(lines.len());
    for line in lines[..end].iter().rev() {
        let trimmed = line.trim_start();
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) {
            let rest = &trimmed[hashes..];
            if rest.starts_with(' ') || rest.starts_with('\t') {
                let text = rest.trim();
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
    }
    None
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
