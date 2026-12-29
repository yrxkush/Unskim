use std::iter::Peekable;
use std::str::Chars;

use serde::{Deserialize, Serialize};

use crate::comments::CommentRow;
use crate::triage::TriageLevel;

pub const IPC_PROTOCOL_VERSION: u32 = 1;
pub const MAX_IPC_FRAME_BYTES: usize = 1024 * 1024;

pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_CHANGES_REQUESTED: i32 = 2;
pub const EXIT_DISMISSED: i32 = 3;
pub const EXIT_APP_UNREACHABLE: i32 = 4;
pub const EXIT_TIMEOUT: i32 = 5;
pub const EXIT_AUTH_ERROR: i32 = 6;
pub const EXIT_INTERRUPTED: i32 = 130;

const MAX_PROVENANCE_FIELD_CHARS: usize = 128;
const MAX_PROVENANCE_PROMPT_CHARS: usize = 512;
const MAX_MARKDOWN_PATH_CHARS: usize = 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    Dismissed,
    Cancelled,
}

impl ReviewDecision {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::ChangesRequested => "changes_requested",
            Self::Dismissed => "dismissed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Approved => EXIT_OK,
            Self::ChangesRequested => EXIT_CHANGES_REQUESTED,
            Self::Dismissed => EXIT_DISMISSED,
            Self::Cancelled => EXIT_INTERRUPTED,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IpcProvenance {
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub repo_name: Option<String>,
    #[serde(default)]
    pub git_branch: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub prompt_summary: Option<String>,
}

impl IpcProvenance {
    /// Returns a copy with ANSI escape sequences and control characters stripped,
    /// whitespace normalized, and fields bounded to safe character limits.
    pub fn sanitized(&self) -> Self {
        Self {
            agent: self
                .agent
                .as_deref()
                .and_then(|s| sanitize_ipc_text(s, MAX_PROVENANCE_FIELD_CHARS)),
            repo_name: self
                .repo_name
                .as_deref()
                .and_then(|s| sanitize_ipc_text(s, MAX_PROVENANCE_FIELD_CHARS)),
            git_branch: self
                .git_branch
                .as_deref()
                .and_then(|s| sanitize_ipc_text(s, MAX_PROVENANCE_FIELD_CHARS)),
            session_id: self
                .session_id
                .as_deref()
                .and_then(|s| sanitize_ipc_text(s, MAX_PROVENANCE_FIELD_CHARS)),
            prompt_summary: self
                .prompt_summary
                .as_deref()
                .and_then(|s| sanitize_ipc_text(s, MAX_PROVENANCE_PROMPT_CHARS)),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IpcRealitySummary {
    pub missing_paths: usize,
    #[serde(default)]
    pub unresolved_names: usize,
    pub ambiguous_paths: usize,
    pub unknown_scripts: usize,
    pub unknown_symbols: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IpcComment {
    pub id: i64,
    pub status: String,
    pub heading: Option<String>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub quote: String,
    pub body: String,
}

impl From<&CommentRow> for IpcComment {
    fn from(row: &CommentRow) -> Self {
        Self {
            id: row.id,
            status: row.status.as_str().to_string(),
            heading: row.heading.clone(),
            line_start: row.line_start,
            line_end: row.line_end,
            quote: row.quote.clone(),
            body: row.body.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewResultPayload {
    pub protocol: u32,
    pub request_id: String,
    pub decision: ReviewDecision,
    pub file: String,
    pub relative_path: String,
    pub content_hash: String,
    pub note: Option<String>,
    pub comments: Vec<IpcComment>,
    pub reality_summary: Option<IpcRealitySummary>,
    pub decided_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenParams {
    pub path: String,
    #[serde(default)]
    pub beside: bool,
    #[serde(default)]
    pub wait: bool,
    #[serde(default)]
    pub provenance: Option<IpcProvenance>,
    #[serde(default)]
    pub triage_hint: Option<TriageLevel>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InboxParams {
    #[serde(default)]
    pub filter: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InboxItemSummary {
    pub file_id: i64,
    pub project_name: String,
    pub rel_path: String,
    pub file_name: String,
    pub status: String,
    pub triage_level: String,
    pub review_state: String,
    pub modified_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InboxSummaryPayload {
    pub unread_count: usize,
    pub changed_count: usize,
    pub decision_count: usize,
    pub awaiting_count: usize,
    pub items: Vec<InboxItemSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatusPayload {
    pub running: bool,
    pub protocol: u32,
    pub app_version: String,
    pub pid: u32,
    pub active_reviews: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IpcRequest {
    pub protocol: u32,
    pub token: String,
    pub id: String,
    pub cmd: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IpcEvent {
    pub protocol: u32,
    pub id: String,
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
}

/// Compares two byte slices without short-circuiting on the first differing byte.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let ab = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= usize::from(ab ^ bb);
    }
    std::hint::black_box(diff) == 0
}

/// Strips ANSI escape sequences and control characters, collapses whitespace
/// (including `\n`, `\r`, and `\t`) to single spaces, trims edges, caps at
/// `max_chars` Unicode scalar values, and returns `None` if nothing remains.
pub fn sanitize_ipc_text(raw: &str, max_chars: usize) -> Option<String> {
    if max_chars == 0 {
        return None;
    }

    let mut out = String::new();
    let mut char_count = 0usize;
    let mut pending_space = false;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if skip_ansi_escape(ch, &mut chars) {
            continue;
        }
        if ch == '\n' || ch == '\r' || ch == '\t' || ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }

        if pending_space {
            // Avoid writing a trailing space when the next non-space char would exceed max_chars.
            if char_count + 1 >= max_chars {
                break;
            }
            out.push(' ');
            char_count += 1;
            pending_space = false;
        }
        if char_count >= max_chars {
            break;
        }
        out.push(ch);
        char_count += 1;
    }

    if out.is_empty() { None } else { Some(out) }
}

/// Formats a `ReviewResultPayload` as safe Markdown suitable for passing back
/// to a coding agent. Control characters and ANSI escapes are stripped, and
/// quotes/notes containing backticks or newlines are wrapped in dynamic fences.
pub fn format_review_markdown(result: &ReviewResultPayload) -> String {
    let clean_file = sanitize_ipc_text(&result.file, MAX_MARKDOWN_PATH_CHARS).unwrap_or_default();
    let mut out = format!(
        "Review decision: {}\nFile: {}\n",
        result.decision.as_str(),
        inline_code(&clean_file)
    );

    if let Some(note) = result.note.as_deref() {
        let safe_note = sanitize_multiline_text(note);
        if !safe_note.is_empty() {
            if needs_fenced_block(&safe_note) {
                let fence = backtick_fence_block(&safe_note);
                out.push_str(&format!("Note:\n{fence}text\n{safe_note}\n{fence}\n"));
            } else {
                out.push_str(&format!("Note: {safe_note}\n"));
            }
        }
    }

    let active_comments: Vec<&IpcComment> = result
        .comments
        .iter()
        .filter(|c| c.status != "resolved")
        .collect();
    if active_comments.is_empty() {
        return out;
    }

    for (idx, comment) in active_comments.iter().enumerate() {
        out.push('\n');
        let mut meta_parts = Vec::new();
        match (comment.line_start, comment.line_end) {
            (Some(s), Some(e)) if s == e => meta_parts.push(format!("Line {s}")),
            (Some(s), Some(e)) => meta_parts.push(format!("Lines {s}-{e}")),
            (Some(s), None) => meta_parts.push(format!("Line {s}")),
            _ => meta_parts.push("Selection".to_string()),
        }
        if let Some(heading) = comment.heading.as_deref()
            && let Some(safe_heading) = sanitize_ipc_text(heading, MAX_PROVENANCE_FIELD_CHARS)
        {
            let escaped = safe_heading.replace('"', "\\\"");
            meta_parts.push(format!("under \"{escaped}\""));
        }
        if comment.status == "outdated" {
            meta_parts.push("[outdated]".to_string());
        }
        out.push_str(&format!("{}. {}:\n", idx + 1, meta_parts.join(" ")));

        let safe_quote = sanitize_multiline_text(&comment.quote);
        if !safe_quote.is_empty() {
            if needs_fenced_block(&safe_quote) {
                let fence = backtick_fence_block(&safe_quote);
                out.push_str(&format!("{fence}text\n{safe_quote}\n{fence}\n"));
            } else {
                out.push_str(&format!("> {safe_quote}\n"));
            }
        }

        let safe_body = sanitize_multiline_text(&comment.body);
        if needs_fenced_block(&safe_body) {
            let fence = backtick_fence_block(&safe_body);
            out.push_str(&format!("Comment:\n{fence}text\n{safe_body}\n{fence}\n"));
        } else {
            out.push_str(&format!("Comment: {safe_body}\n"));
        }
    }

    out
}

/// Serializes `value` as a single newline-delimited JSON frame, rejecting frames
/// larger than `MAX_IPC_FRAME_BYTES`.
pub fn encode_ndjson_line<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let mut bytes =
        serde_json::to_vec(value).map_err(|err| format!("failed to serialize IPC frame: {err}"))?;
    bytes.push(b'\n');
    if bytes.len() > MAX_IPC_FRAME_BYTES {
        return Err(format!(
            "IPC frame size {} exceeds maximum {} bytes",
            bytes.len(),
            MAX_IPC_FRAME_BYTES
        ));
    }
    Ok(bytes)
}

/// Deserializes a single newline-delimited JSON frame, rejecting frames larger
/// than `MAX_IPC_FRAME_BYTES` or empty frames.
pub fn decode_ndjson_line<T: for<'de> Deserialize<'de>>(line: &[u8]) -> Result<T, String> {
    if line.len() > MAX_IPC_FRAME_BYTES {
        return Err(format!(
            "IPC frame size {} exceeds maximum {} bytes",
            line.len(),
            MAX_IPC_FRAME_BYTES
        ));
    }
    let trimmed = line.strip_suffix(b"\n").unwrap_or(line);
    let trimmed = trimmed.strip_suffix(b"\r").unwrap_or(trimmed);
    if trimmed.is_empty() {
        return Err("empty IPC frame".to_string());
    }
    serde_json::from_slice(trimmed).map_err(|err| format!("failed to deserialize IPC frame: {err}"))
}

fn skip_ansi_escape(ch: char, chars: &mut Peekable<Chars<'_>>) -> bool {
    match ch {
        '\x1b' => {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    skip_csi_sequence(chars);
                }
                Some(']') => {
                    chars.next();
                    skip_osc_sequence(chars);
                }
                Some('(' | ')' | '*' | '+') => {
                    chars.next();
                    chars.next();
                }
                Some('\x40'..='\x7e') => {
                    chars.next();
                }
                _ => {}
            }
            true
        }
        '\u{009b}' => {
            skip_csi_sequence(chars);
            true
        }
        '\u{009d}' => {
            skip_osc_sequence(chars);
            true
        }
        _ => false,
    }
}

fn skip_csi_sequence(chars: &mut Peekable<Chars<'_>>) {
    for c in chars.by_ref() {
        if ('\x40'..='\x7e').contains(&c) {
            break;
        }
    }
}

fn skip_osc_sequence(chars: &mut Peekable<Chars<'_>>) {
    while let Some(c) = chars.next() {
        if c == '\x07' {
            break;
        }
        if c == '\x1b' && chars.peek() == Some(&'\\') {
            chars.next();
            break;
        }
    }
}

fn sanitize_multiline_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if skip_ansi_escape(ch, &mut chars) {
            continue;
        }
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

fn needs_fenced_block(text: &str) -> bool {
    text.contains('\n') || text.contains('`')
}

fn max_backtick_run(text: &str) -> usize {
    let mut max_run = 0usize;
    let mut cur = 0usize;
    for b in text.bytes() {
        if b == b'`' {
            cur += 1;
            max_run = max_run.max(cur);
        } else {
            cur = 0;
        }
    }
    max_run
}

fn backtick_fence_block(text: &str) -> String {
    "`".repeat(max_backtick_run(text).max(2) + 1)
}

fn inline_code(text: &str) -> String {
    let fence = "`".repeat(max_backtick_run(text) + 1);
    if text.starts_with('`') || text.ends_with('`') {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::CommentStatus;

    #[test]
    fn constant_time_eq_handles_all_cases() {
        assert!(constant_time_eq(b"", b""));
        assert!(constant_time_eq(b"secret-token", b"secret-token"));
        assert!(!constant_time_eq(b"secret-token", b"secret-tokeN"));
        assert!(!constant_time_eq(b"short", b"longer-value"));
        assert!(!constant_time_eq(b"", b"nonempty"));
    }

    #[test]
    fn sanitize_ipc_text_strips_controls_ansi_and_caps_unicode() {
        assert_eq!(
            sanitize_ipc_text("\x1b[31mred\x1b[0m\ttext\nnext\x00\x07\x7f!", 128),
            Some("red text next!".to_string())
        );
        assert_eq!(
            sanitize_ipc_text(
                "\x1b]0;spoofed title\x07clean\x1b]8;;https://x\x1b\\ok",
                128
            ),
            Some("cleanok".to_string())
        );
        assert_eq!(
            sanitize_ipc_text("\u{009b}1;32mc1-csi\u{009b}0m", 128),
            Some("c1-csi".to_string())
        );
        assert_eq!(sanitize_ipc_text("ab\x1b[31", 128), Some("ab".to_string()));
        assert_eq!(
            sanitize_ipc_text("   \r\n\t\x00\x1b[31m\x1b[0m\x7f  ", 128),
            None
        );
        assert_eq!(sanitize_ipc_text("hello", 0), None);
        assert_eq!(
            sanitize_ipc_text("héllo 🚀 世界", 8),
            Some("héllo 🚀".to_string())
        );
        assert_eq!(
            sanitize_ipc_text("héllo 🚀 世界", 9),
            Some("héllo 🚀 世".to_string())
        );
        assert_eq!(sanitize_ipc_text("a   b  c", 4), Some("a b".to_string()));
    }

    #[test]
    fn encode_and_decode_ndjson_line_round_trip_and_limit() {
        let req = IpcRequest {
            protocol: IPC_PROTOCOL_VERSION,
            token: "tok-123".to_string(),
            id: "req-1".to_string(),
            cmd: "open".to_string(),
            params: serde_json::json!({ "path": "/repo/plan.md", "wait": true }),
        };
        let encoded = encode_ndjson_line(&req).unwrap();
        assert!(encoded.ends_with(b"\n"));
        let decoded: IpcRequest = decode_ndjson_line(&encoded).unwrap();
        assert_eq!(decoded, req);

        // Oversized encode rejected
        let huge_req = IpcRequest {
            protocol: IPC_PROTOCOL_VERSION,
            token: "t".to_string(),
            id: "1".to_string(),
            cmd: "open".to_string(),
            params: serde_json::json!({ "blob": "a".repeat(MAX_IPC_FRAME_BYTES) }),
        };
        assert!(encode_ndjson_line(&huge_req).is_err());

        // Oversized decode rejected
        let mut oversized = vec![b'{'; MAX_IPC_FRAME_BYTES + 1];
        oversized[MAX_IPC_FRAME_BYTES] = b'\n';
        assert!(decode_ndjson_line::<serde_json::Value>(&oversized).is_err());

        // Empty frame rejected
        assert!(decode_ndjson_line::<serde_json::Value>(b"\n").is_err());
    }

    #[test]
    fn review_decision_serde_and_exit_codes() {
        assert_eq!(
            serde_json::to_string(&ReviewDecision::Approved).unwrap(),
            "\"approved\""
        );
        assert_eq!(
            serde_json::to_string(&ReviewDecision::ChangesRequested).unwrap(),
            "\"changes_requested\""
        );
        assert_eq!(
            serde_json::to_string(&ReviewDecision::Dismissed).unwrap(),
            "\"dismissed\""
        );
        assert_eq!(
            serde_json::to_string(&ReviewDecision::Cancelled).unwrap(),
            "\"cancelled\""
        );

        let parsed: ReviewDecision = serde_json::from_str("\"changes_requested\"").unwrap();
        assert_eq!(parsed, ReviewDecision::ChangesRequested);
        assert_eq!(ReviewDecision::Approved.as_str(), "approved");
        assert_eq!(
            ReviewDecision::ChangesRequested.as_str(),
            "changes_requested"
        );
        assert_eq!(ReviewDecision::Dismissed.as_str(), "dismissed");
        assert_eq!(ReviewDecision::Cancelled.as_str(), "cancelled");

        assert_eq!(ReviewDecision::Approved.exit_code(), EXIT_OK);
        assert_eq!(
            ReviewDecision::ChangesRequested.exit_code(),
            EXIT_CHANGES_REQUESTED
        );
        assert_eq!(ReviewDecision::Dismissed.exit_code(), EXIT_DISMISSED);
        assert_eq!(ReviewDecision::Cancelled.exit_code(), EXIT_INTERRUPTED);
    }

    #[test]
    fn ipc_provenance_sanitized_caps_lengths_and_strips_controls() {
        let raw = IpcProvenance {
            agent: Some(format!("\x1b[32m{}\x1b[0m", "a".repeat(200))),
            repo_name: Some("my\nrepo\x00".to_string()),
            git_branch: Some("feat\tbranch\x7f".to_string()),
            session_id: Some("s".repeat(150)),
            prompt_summary: Some(format!("hi\n{}", "p".repeat(600))),
        };
        let clean = raw.sanitized();
        assert_eq!(clean.agent.as_deref().unwrap().chars().count(), 128);
        assert_eq!(clean.repo_name.as_deref(), Some("my repo"));
        assert_eq!(clean.git_branch.as_deref(), Some("feat branch"));
        assert_eq!(clean.session_id.as_deref().unwrap().chars().count(), 128);
        assert_eq!(
            clean.prompt_summary.as_deref().unwrap().chars().count(),
            512
        );
        assert!(clean.prompt_summary.as_deref().unwrap().starts_with("hi p"));
    }

    #[test]
    fn ipc_comment_from_comment_row() {
        let row = CommentRow {
            id: 7,
            file_id: 42,
            quote: "hello".to_string(),
            heading: Some("Intro".to_string()),
            line_start: Some(3),
            line_end: Some(5),
            body: "Clarify this.".to_string(),
            status: CommentStatus::Outdated,
            created_at: 1234,
        };
        let ipc = IpcComment::from(&row);
        assert_eq!(ipc.id, 7);
        assert_eq!(ipc.status, "outdated");
        assert_eq!(ipc.heading.as_deref(), Some("Intro"));
        assert_eq!(ipc.line_start, Some(3));
        assert_eq!(ipc.line_end, Some(5));
        assert_eq!(ipc.quote, "hello");
        assert_eq!(ipc.body, "Clarify this.");
    }

    #[test]
    fn format_review_markdown_handles_note_headings_ranges_fences_and_resolved() {
        let result = ReviewResultPayload {
            protocol: IPC_PROTOCOL_VERSION,
            request_id: "req-42".to_string(),
            decision: ReviewDecision::ChangesRequested,
            file: "/repo/plan.md".to_string(),
            relative_path: "plan.md".to_string(),
            content_hash: "abc".to_string(),
            note: Some("Please adjust:\n```md\nkeep this safe\n```".to_string()),
            comments: vec![
                IpcComment {
                    id: 1,
                    status: "open".to_string(),
                    heading: Some("Migration \"v2\"\nstep".to_string()),
                    line_start: Some(10),
                    line_end: Some(12),
                    quote: "line 1\n```sql\nDROP TABLE users;\n```".to_string(),
                    body: "Keep the old table\x1b[31m for now\x1b[0m.".to_string(),
                },
                IpcComment {
                    id: 2,
                    status: "resolved".to_string(),
                    heading: None,
                    line_start: Some(2),
                    line_end: Some(2),
                    quote: "already done".to_string(),
                    body: "Should not appear.".to_string(),
                },
                IpcComment {
                    id: 3,
                    status: "outdated".to_string(),
                    heading: None,
                    line_start: Some(5),
                    line_end: Some(5),
                    quote: "simple quote".to_string(),
                    body: "Needs re-check.".to_string(),
                },
            ],
            reality_summary: None,
            decided_at: 99,
        };

        let md = format_review_markdown(&result);
        assert!(md.contains("Review decision: changes_requested\n"));
        assert!(md.contains("File: `/repo/plan.md`\n"));
        assert!(md.contains("Note:\n````text\nPlease adjust:\n```md\nkeep this safe\n```\n````\n"));
        assert!(md.contains("1. Lines 10-12 under \"Migration \\\"v2\\\" step\":\n"));
        assert!(md.contains("````text\nline 1\n```sql\nDROP TABLE users;\n```\n````\n"));
        assert!(md.contains("Comment: Keep the old table for now.\n"));
        assert!(!md.contains("Should not appear."));
        assert!(md.contains("2. Line 5 [outdated]:\n"));
        assert!(md.contains("> simple quote\n"));
        assert!(md.contains("Comment: Needs re-check.\n"));
    }

    #[test]
    fn ipc_event_skips_none_optional_fields() {
        let ev = IpcEvent {
            protocol: IPC_PROTOCOL_VERSION,
            id: "req-1".to_string(),
            event: "heartbeat".to_string(),
            file_id: None,
            ok: None,
            error: None,
            error_code: None,
            payload: None,
        };
        let json = serde_json::to_string(&ev).unwrap();
        assert_eq!(json, r#"{"protocol":1,"id":"req-1","event":"heartbeat"}"#);
    }

    #[test]
    fn open_params_defaults_and_triage_hint() {
        let parsed: OpenParams =
            serde_json::from_str(r#"{"path":"/tmp/a.md","triageHint":"decision"}"#).unwrap();
        assert_eq!(parsed.path, "/tmp/a.md");
        assert!(!parsed.beside);
        assert!(!parsed.wait);
        assert_eq!(parsed.provenance, None);
        assert_eq!(parsed.triage_hint, Some(TriageLevel::Decision));
    }
}
