use std::borrow::Cow;

use serde::{Deserialize, Serialize};

/// Maximum document byte size analyzed by triage (matches plain-text open threshold).
const MAX_TRIAGE_BYTES: usize = 2 * 1024 * 1024;
/// Maximum Unicode scalar value length for `TriageResult::reason`.
const MAX_REASON_CHARS: usize = 160;
/// Maximum byte length inspected when checking leading inline YAML frontmatter.
const MAX_INLINE_FRONTMATTER_BYTES: usize = 8 * 1024;
/// Maximum number of lines inspected in leading inline YAML frontmatter.
const MAX_INLINE_FRONTMATTER_LINES: usize = 64;
/// Maximum normalized tag length.
const MAX_TAG_CHARS: usize = 32;
/// Decision score required to classify a document as `TriageLevel::Decision`.
const DECISION_THRESHOLD: u32 = 2;

const DECISION_OVERRIDE_STATUSES: &[&str] = &[
    "needs-review",
    "needs_review",
    "proposed",
    "draft",
    "blocked",
    "pending",
];
const FYI_OVERRIDE_STATUSES: &[&str] =
    &["approved", "done", "complete", "final", "shipped", "info"];

const STRONG_DECISION_HEADINGS: &[&str] = &[
    "decisions needed",
    "decision needed",
    "decision required",
    "approval",
    "approvals",
    "review required",
    "blocker",
    "blockers",
];
const REGULAR_DECISION_HEADINGS: &[&str] = &[
    "decision",
    "decisions",
    "open questions",
    "questions",
    "choose",
    "options",
    "trade-offs",
    "tradeoffs",
];
const QUESTION_SECTION_HEADINGS: &[&str] = &[
    "open questions",
    "questions",
    "decision",
    "decisions",
    "decisions needed",
    "decision needed",
    "decision required",
];
const TASK_ACTION_VERBS: &[&str] = &["approve", "confirm", "decide", "choose", "review", "pick"];
const EXPLICIT_MARKERS: &[&str] = &[
    "DECISION:",
    "NEEDS REVIEW:",
    "ACTION REQUIRED:",
    "TBD:",
    "BLOCKED:",
];
const FYI_PATH_KEYWORDS: &[&str] = &[
    "release-notes",
    "changelog",
    "walkthrough",
    "summary",
    "notes",
    "report",
    "status",
    "guide",
    "readme",
];

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TriageLevel {
    #[default]
    None,
    Fyi,
    Decision,
}

impl TriageLevel {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Fyi => "fyi",
            Self::Decision => "decision",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        match raw {
            "decision" => Self::Decision,
            "fyi" => Self::Fyi,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ReviewState {
    #[default]
    None,
    Awaiting,
    Approved,
    ChangesRequested,
}

impl ReviewState {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Awaiting => "awaiting",
            Self::Approved => "approved",
            Self::ChangesRequested => "changes_requested",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        match raw {
            "awaiting" => Self::Awaiting,
            "approved" => Self::Approved,
            "changes_requested" => Self::ChangesRequested,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TriageResult {
    pub level: TriageLevel,
    pub reason: Option<String>,
}

/// Classifies a Markdown document into `Decision`, `Fyi`, or `None` in a single O(N) pass.
///
/// Documents larger than 2 MB return `TriageResult::default()`.
pub fn classify_document(
    rel_path: &str,
    markdown: &str,
    front_matter: Option<&str>,
) -> TriageResult {
    if markdown.len() > MAX_TRIAGE_BYTES {
        return TriageResult::default();
    }

    let (inline_fm, body) = split_leading_frontmatter(markdown);
    if let Some(fm) = front_matter {
        if let Some(result) = classify_frontmatter(fm) {
            return result;
        }
    } else if let Some(fm) = inline_fm
        && let Some(result) = classify_frontmatter(fm)
    {
        return result;
    }

    let mut score: u32 = 0;
    let mut has_explicit_marker = false;
    let mut markers_found: Vec<&'static str> = Vec::new();
    let mut decision_headings: Vec<String> = Vec::new();
    let mut unchecked_count: u32 = 0;
    let mut action_unchecked_count: u32 = 0;
    let mut checked_count: u32 = 0;
    let mut question_count: u32 = 0;

    let mut fence: Option<(u8, usize)> = None;
    let mut question_section_level: Option<u8> = None;
    let mut stripped_buf = String::new();

    for raw_line in body.lines() {
        if let Some((fence_char, fence_len)) = fence {
            if is_closing_fence(raw_line, fence_char, fence_len) {
                fence = None;
            }
            continue;
        }
        if let Some(opening) = parse_opening_fence(raw_line) {
            fence = Some(opening);
            continue;
        }

        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some((heading_level, heading_text)) = parse_atx_heading(raw_line) {
            let clean_heading = strip_inline_code_into(heading_text, &mut stripped_buf);
            let lower_heading = clean_heading.to_ascii_lowercase();

            let is_strong = STRONG_DECISION_HEADINGS
                .iter()
                .any(|kw| contains_phrase(&lower_heading, kw));
            let is_regular = !is_strong
                && REGULAR_DECISION_HEADINGS
                    .iter()
                    .any(|kw| contains_phrase(&lower_heading, kw));
            let is_question_heading = QUESTION_SECTION_HEADINGS
                .iter()
                .any(|kw| contains_phrase(&lower_heading, kw));

            if is_strong {
                score = score.saturating_add(2);
                push_unique_heading(&mut decision_headings, clean_heading);
            } else if is_regular {
                score = score.saturating_add(1);
                push_unique_heading(&mut decision_headings, clean_heading);
            }

            if is_question_heading {
                question_section_level = Some(heading_level);
                continue;
            }

            if let Some(section_level) = question_section_level {
                if heading_level <= section_level {
                    question_section_level = None;
                } else if is_question_line(clean_heading) {
                    question_count = question_count.saturating_add(1);
                    score = score.saturating_add(1);
                }
            }
            continue;
        }

        let code_stripped = strip_inline_code_into(raw_line, &mut stripped_buf);

        if let Some(marker) = find_explicit_marker(code_stripped) {
            has_explicit_marker = true;
            score = score.saturating_add(3);
            if markers_found.len() < 3 && !markers_found.contains(&marker) {
                markers_found.push(marker);
            }
        }

        if let Some((is_checked, task_text)) = parse_task_item(code_stripped) {
            if is_checked {
                checked_count = checked_count.saturating_add(1);
            } else {
                unchecked_count = unchecked_count.saturating_add(1);
                score = score.saturating_add(1);
                let lower_task = task_text.to_ascii_lowercase();
                if TASK_ACTION_VERBS
                    .iter()
                    .any(|verb| contains_phrase(&lower_task, verb))
                {
                    action_unchecked_count = action_unchecked_count.saturating_add(1);
                    score = score.saturating_add(1);
                }
            }
        }

        if question_section_level.is_some() && is_question_line(code_stripped) {
            question_count = question_count.saturating_add(1);
            score = score.saturating_add(1);
        }
    }

    if has_explicit_marker || score >= DECISION_THRESHOLD {
        let mut parts: Vec<String> = Vec::new();
        if !markers_found.is_empty() {
            parts.push(format!("Marker: {}", markers_found.join(", ")));
        }
        if !decision_headings.is_empty() {
            parts.push(format!("Section: {}", decision_headings.join(", ")));
        }
        if unchecked_count > 0 {
            if action_unchecked_count > 0 {
                parts.push(format!(
                    "{unchecked_count} open {} ({action_unchecked_count} awaiting action)",
                    pluralize(unchecked_count, "task", "tasks")
                ));
            } else {
                parts.push(format!(
                    "{unchecked_count} open {}",
                    pluralize(unchecked_count, "task", "tasks")
                ));
            }
        }
        if question_count > 0 {
            parts.push(format!(
                "{question_count} open {}",
                pluralize(question_count, "question", "questions")
            ));
        }

        let reason = if parts.is_empty() {
            "Contains decision signals".to_string()
        } else {
            parts.join("; ")
        };
        return TriageResult {
            level: TriageLevel::Decision,
            reason: clean_reason(&reason),
        };
    }

    let mut fyi_parts: Vec<String> = Vec::new();
    if checked_count > 0 && unchecked_count == 0 {
        fyi_parts.push(format!(
            "All {checked_count} {} checked",
            pluralize(checked_count, "task", "tasks")
        ));
    }
    if let Some(keyword) = match_fyi_path(rel_path) {
        fyi_parts.push(format!("Matches {keyword} doc"));
    }

    if !fyi_parts.is_empty() {
        return TriageResult {
            level: TriageLevel::Fyi,
            reason: clean_reason(&fyi_parts.join("; ")),
        };
    }

    TriageResult::default()
}

/// Normalizes a user or document tag: trimmed, lowercase ASCII alphanumeric with `-`/`_`,
/// whitespace runs converted to `-`, repeated `-` collapsed, edge `-`/`_` trimmed, capped at 32 chars.
pub fn normalize_tag(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len().min(MAX_TAG_CHARS));
    let mut pending_dash = false;

    for ch in raw.trim().chars() {
        if ch.is_whitespace() || ch == '-' {
            if !out.is_empty() {
                pending_dash = true;
            }
        } else if ch.is_ascii_alphanumeric() || ch == '_' {
            if pending_dash {
                out.push('-');
                pending_dash = false;
            }
            out.push(ch.to_ascii_lowercase());
        }
    }

    let trimmed = out.trim_matches(['-', '_']);
    if trimmed.is_empty() {
        return None;
    }

    let capped = if trimmed.len() > MAX_TAG_CHARS {
        trimmed[..MAX_TAG_CHARS].trim_end_matches(['-', '_'])
    } else {
        trimmed
    };

    if capped.is_empty() {
        None
    } else {
        Some(capped.to_string())
    }
}

fn classify_frontmatter(raw: &str) -> Option<TriageResult> {
    let mut triage_override: Option<TriageResult> = None;
    let mut status_override: Option<TriageResult> = None;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line == "---" || line == "..." || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key_lower = key.trim().to_ascii_lowercase();
        let val_lower = strip_yaml_scalar(value).to_ascii_lowercase();
        if val_lower.is_empty() {
            continue;
        }

        match key_lower.as_str() {
            "triage" => match val_lower.as_str() {
                "decision" => {
                    triage_override = Some(TriageResult {
                        level: TriageLevel::Decision,
                        reason: clean_reason("Frontmatter triage: decision"),
                    });
                }
                "fyi" => {
                    triage_override = Some(TriageResult {
                        level: TriageLevel::Fyi,
                        reason: clean_reason("Frontmatter triage: fyi"),
                    });
                }
                _ => {}
            },
            "status" => {
                if DECISION_OVERRIDE_STATUSES.contains(&val_lower.as_str()) {
                    status_override = Some(TriageResult {
                        level: TriageLevel::Decision,
                        reason: clean_reason(&format!("Frontmatter status: {val_lower}")),
                    });
                } else if FYI_OVERRIDE_STATUSES.contains(&val_lower.as_str()) {
                    status_override = Some(TriageResult {
                        level: TriageLevel::Fyi,
                        reason: clean_reason(&format!("Frontmatter status: {val_lower}")),
                    });
                }
            }
            _ => {}
        }
    }

    triage_override.or(status_override)
}

fn strip_yaml_scalar(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return rest[..end].trim();
    }
    if let Some(rest) = trimmed.strip_prefix('\'')
        && let Some(end) = rest.find('\'')
    {
        return rest[..end].trim();
    }
    // Strip unquoted inline YAML comment preceded by whitespace.
    for (idx, ch) in trimmed.char_indices() {
        if ch == '#' && idx > 0 && trimmed.as_bytes()[idx - 1].is_ascii_whitespace() {
            return trimmed[..idx].trim();
        }
    }
    trimmed
}

fn split_leading_frontmatter(markdown: &str) -> (Option<&str>, &str) {
    let rest = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let Some(after_open) = rest
        .strip_prefix("---\r\n")
        .or_else(|| rest.strip_prefix("---\n"))
    else {
        return (None, rest);
    };

    let mut offset = 0usize;
    let mut has_kv = false;
    for (line_idx, segment) in after_open.split_inclusive('\n').enumerate() {
        if line_idx >= MAX_INLINE_FRONTMATTER_LINES || offset > MAX_INLINE_FRONTMATTER_BYTES {
            return (None, rest);
        }
        let line = segment.trim_end_matches(['\r', '\n']);
        if line.trim() == "---" || line.trim() == "..." {
            if has_kv {
                return (
                    Some(&after_open[..offset]),
                    &after_open[offset + segment.len()..],
                );
            }
            return (None, rest);
        }
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((key, _)) = trimmed.split_once(':')
                && is_yaml_key(key.trim())
            {
                has_kv = true;
            } else if !line.starts_with([' ', '\t']) && !trimmed.starts_with("- ") {
                return (None, rest);
            }
        }
        offset += segment.len();
    }

    (None, rest)
}

fn is_yaml_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn parse_opening_fence(line: &str) -> Option<(u8, usize)> {
    let bytes = line.as_bytes();
    let indent = count_leading_spaces(bytes);
    if indent > 3 || indent >= bytes.len() {
        return None;
    }
    let ch = bytes[indent];
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let mut count = 0usize;
    while indent + count < bytes.len() && bytes[indent + count] == ch {
        count += 1;
    }
    if count < 3 {
        return None;
    }
    // CommonMark: backtick fence info strings cannot contain backticks.
    if ch == b'`' && bytes[indent + count..].contains(&b'`') {
        return None;
    }
    Some((ch, count))
}

fn is_closing_fence(line: &str, fence_char: u8, min_len: usize) -> bool {
    let bytes = line.as_bytes();
    let indent = count_leading_spaces(bytes);
    if indent > 3 || indent >= bytes.len() {
        return false;
    }
    let mut count = 0usize;
    while indent + count < bytes.len() && bytes[indent + count] == fence_char {
        count += 1;
    }
    if count < min_len {
        return false;
    }
    bytes[indent + count..]
        .iter()
        .all(|b| b.is_ascii_whitespace())
}

fn count_leading_spaces(bytes: &[u8]) -> usize {
    let mut n = 0usize;
    while n < bytes.len() && bytes[n] == b' ' {
        n += 1;
    }
    n
}

fn parse_atx_heading(line: &str) -> Option<(u8, &str)> {
    let bytes = line.as_bytes();
    let indent = count_leading_spaces(bytes);
    if indent > 3 || indent >= bytes.len() {
        return None;
    }
    let mut level = 0usize;
    while indent + level < bytes.len() && bytes[indent + level] == b'#' {
        level += 1;
    }
    if !(1..=6).contains(&level) {
        return None;
    }
    let after_hashes = &line[indent + level..];
    if !after_hashes.is_empty() && !after_hashes.starts_with([' ', '\t']) {
        return None;
    }
    let trimmed = after_hashes.trim();
    // Strip optional closing ATX hashes when preceded by whitespace.
    let without_closing = {
        let stripped = trimmed.trim_end_matches('#');
        if stripped.len() < trimmed.len()
            && (stripped.is_empty() || stripped.ends_with([' ', '\t']))
        {
            stripped.trim()
        } else {
            trimmed
        }
    };
    Some((level as u8, without_closing))
}

fn parse_task_item(line: &str) -> Option<(bool, &str)> {
    let mut rest = line.trim_start();
    while let Some(after_quote) = rest.strip_prefix('>') {
        rest = after_quote.trim_start();
    }
    let after_bullet = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))?;
    let checkbox = after_bullet.trim_start();
    if let Some(tail) = checkbox.strip_prefix("[ ]")
        && (tail.is_empty() || tail.starts_with([' ', '\t']))
    {
        return Some((false, tail.trim()));
    }
    if let Some(tail) = checkbox
        .strip_prefix("[x]")
        .or_else(|| checkbox.strip_prefix("[X]"))
        && (tail.is_empty() || tail.starts_with([' ', '\t']))
    {
        return Some((true, tail.trim()));
    }
    None
}

fn find_explicit_marker(line: &str) -> Option<&'static str> {
    for &marker in EXPLICIT_MARKERS {
        if contains_marker_token(line, marker) {
            return Some(marker);
        }
    }

    let prefix_stripped = strip_line_prefixes(line);
    let lower = prefix_stripped.to_ascii_lowercase();
    for &marker in EXPLICIT_MARKERS {
        let lower_marker = marker.to_ascii_lowercase();
        if lower.starts_with(&lower_marker) {
            return Some(marker);
        }
    }
    None
}

fn contains_marker_token(haystack: &str, marker: &str) -> bool {
    let mut offset = 0usize;
    while let Some(pos) = haystack[offset..].find(marker) {
        let abs = offset + pos;
        let boundary_before = if abs == 0 {
            true
        } else {
            haystack[..abs]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
        };
        if boundary_before {
            return true;
        }
        offset = abs + marker.len();
    }
    false
}

fn strip_line_prefixes(mut line: &str) -> &str {
    loop {
        line = line.trim_start();
        if let Some(rest) = line.strip_prefix('>') {
            line = rest;
        } else if let Some(rest) = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .or_else(|| line.strip_prefix("+ "))
        {
            line = rest;
        } else if let Some(rest) = line.strip_prefix("[ ]") {
            line = rest;
        } else if let Some(rest) = line.strip_prefix("**").or_else(|| line.strip_prefix("__")) {
            line = rest;
        } else if let Some(rest) = strip_ordered_list_prefix(line) {
            line = rest;
        } else {
            break;
        }
    }
    line
}

fn strip_ordered_list_prefix(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || i + 1 >= bytes.len() {
        return None;
    }
    if (bytes[i] == b'.' || bytes[i] == b')') && bytes[i + 1].is_ascii_whitespace() {
        Some(&line[i + 2..])
    } else {
        None
    }
}

fn is_question_line(line: &str) -> bool {
    let without_links = strip_markdown_link_targets(line);
    let mut last_non_url: Option<&str> = None;
    for token in without_links.split_whitespace() {
        if is_url_token(token) {
            continue;
        }
        last_non_url = Some(token);
    }
    let Some(last) = last_non_url else {
        return false;
    };
    let trimmed = last.trim_end_matches(['*', '_', '"', '\'', '\u{201d}', '\u{2019}']);
    if !trimmed.ends_with('?') {
        return false;
    }
    without_links.bytes().any(|b| b.is_ascii_alphabetic())
}

fn strip_markdown_link_targets(input: &str) -> Cow<'_, str> {
    if !input.contains("](") {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b']' && i + 1 < bytes.len() && bytes[i + 1] == b'(' {
            out.push(']');
            i += 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                match bytes[i] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                i += 1;
            }
        } else {
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Cow::Owned(out)
}

fn is_url_token(token: &str) -> bool {
    let cleaned = token.trim_start_matches(['(', '<', '[', '"', '\'']);
    let lower_prefix: String = cleaned
        .chars()
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    lower_prefix.starts_with("http://")
        || lower_prefix.starts_with("https://")
        || lower_prefix.starts_with("ftp://")
        || lower_prefix.starts_with("mailto:")
        || lower_prefix.starts_with("www.")
}

/// Removes inline backtick code spans in O(N) time by caching unmatched run lengths.
fn strip_inline_code_into<'a>(line: &'a str, buf: &'a mut String) -> &'a str {
    if !line.contains('`') {
        return line;
    }
    buf.clear();
    buf.reserve(line.len());

    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut missing_lens: u64 = 0;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut tick_len = 0usize;
            while i + tick_len < bytes.len() && bytes[i + tick_len] == b'`' {
                tick_len += 1;
            }
            let can_search = tick_len > 64 || (missing_lens & (1u64 << (tick_len - 1))) == 0;
            if can_search
                && let Some(close_end) = find_closing_backticks(bytes, i + tick_len, tick_len)
            {
                i = close_end;
                continue;
            }
            if tick_len <= 64 {
                missing_lens |= 1u64 << (tick_len - 1);
            }
            for _ in 0..tick_len {
                buf.push('`');
            }
            i += tick_len;
        } else {
            let ch = line[i..].chars().next().unwrap_or('\0');
            buf.push(ch);
            i += ch.len_utf8();
        }
    }

    buf.as_str()
}

fn find_closing_backticks(bytes: &[u8], start: usize, target_len: usize) -> Option<usize> {
    let mut j = start;
    while j < bytes.len() {
        if bytes[j] == b'`' {
            let mut run = 0usize;
            while j + run < bytes.len() && bytes[j + run] == b'`' {
                run += 1;
            }
            if run == target_len {
                return Some(j + run);
            }
            j += run;
        } else {
            j += 1;
        }
    }
    None
}

fn contains_phrase(haystack_lower: &str, phrase: &str) -> bool {
    let mut offset = 0usize;
    while let Some(pos) = haystack_lower[offset..].find(phrase) {
        let abs = offset + pos;
        let end = abs + phrase.len();
        let before_ok = abs == 0 || !haystack_lower.as_bytes()[abs - 1].is_ascii_alphanumeric();
        let after_ok =
            end == haystack_lower.len() || !haystack_lower.as_bytes()[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        offset = abs + 1;
    }
    false
}

fn match_fyi_path(rel_path: &str) -> Option<&'static str> {
    let lower = rel_path.to_ascii_lowercase();
    FYI_PATH_KEYWORDS
        .iter()
        .copied()
        .find(|&keyword| contains_phrase(&lower, keyword))
}

fn push_unique_heading(headings: &mut Vec<String>, raw_heading: &str) {
    if headings.len() >= 2 {
        return;
    }
    let Some(clean) = clean_reason_fragment(raw_heading, 48) else {
        return;
    };
    if !headings.iter().any(|h| h.eq_ignore_ascii_case(&clean)) {
        headings.push(clean);
    }
}

fn clean_reason(raw: &str) -> Option<String> {
    clean_reason_fragment(raw, MAX_REASON_CHARS)
}

fn clean_reason_fragment(raw: &str, max_chars: usize) -> Option<String> {
    let mut normalized = String::with_capacity(raw.len().min(max_chars));
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !prev_space {
                normalized.push(' ');
                prev_space = true;
            }
        } else {
            normalized.push(ch);
            prev_space = false;
        }
    }
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= max_chars {
        return Some(trimmed.to_string());
    }
    let keep = max_chars.saturating_sub(3);
    let mut truncated: String = trimmed.chars().take(keep).collect();
    truncated.push_str("...");
    Some(truncated)
}

fn pluralize<'a>(count: u32, singular: &'a str, plural: &'a str) -> &'a str {
    if count == 1 { singular } else { plural }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_triage_and_status_overrides() {
        let decision_fm = "triage: decision\nstatus: done";
        let res = classify_document("notes/summary.md", "All good.", Some(decision_fm));
        assert_eq!(res.level, TriageLevel::Decision);
        assert!(res.reason.as_deref().unwrap_or("").contains("decision"));

        let fyi_fm = "triage: FYI";
        let res = classify_document(
            "plan.md",
            "## Decisions Needed\n- [ ] Approve now\nDECISION: pick one",
            Some(fyi_fm),
        );
        assert_eq!(res.level, TriageLevel::Fyi);

        for status in [
            "needs-review",
            "needs_review",
            "proposed",
            "draft",
            "blocked",
            "pending",
        ] {
            let res = classify_document(
                "doc.md",
                "plain text",
                Some(&format!("status: \"{status}\"")),
            );
            assert_eq!(res.level, TriageLevel::Decision, "status={status}");
        }

        for status in ["approved", "done", "complete", "final", "shipped", "info"] {
            let res =
                classify_document("doc.md", "plain text", Some(&format!("status: '{status}'")));
            assert_eq!(res.level, TriageLevel::Fyi, "status={status}");
        }

        let inline = "---\ntriage: decision\n---\nSimple body.";
        let res = classify_document("notes.md", inline, None);
        assert_eq!(res.level, TriageLevel::Decision);

        let inline_comment = "status: draft # waiting on review";
        let res = classify_document("doc.md", "text", Some(inline_comment));
        assert_eq!(res.level, TriageLevel::Decision);
    }

    #[test]
    fn skips_fenced_code_blocks_and_inline_code() {
        let md = "\
# Regular Doc

```markdown
## Decisions Needed
- [ ] Approve migration
DECISION: use postgres
```

~~~md
## Open Questions
- Should we ship?
ACTION REQUIRED: review this
~~~

Use `TBD:` or `BLOCKED:` sparingly in docs.
";
        let res = classify_document("architecture.md", md, None);
        assert_eq!(res.level, TriageLevel::None);
        assert_eq!(res.reason, None);
    }

    #[test]
    fn detects_decision_headings_tasks_and_markers() {
        let heading_doc = "## Decisions Needed\nPick storage backend.\n";
        let res = classify_document("plan.md", heading_doc, None);
        assert_eq!(res.level, TriageLevel::Decision);
        assert!(
            res.reason
                .as_deref()
                .unwrap_or("")
                .contains("Decisions Needed")
        );

        let task_doc = "- [ ] Approve the rollout plan\n";
        let res = classify_document("rollout.md", task_doc, None);
        assert_eq!(res.level, TriageLevel::Decision);

        let two_tasks = "- [ ] Update docs\n* [ ] Verify backups\n";
        let res = classify_document("checklist.md", two_tasks, None);
        assert_eq!(res.level, TriageLevel::Decision);

        let one_plain_task = "- [ ] Clean up formatting\n";
        let res = classify_document("notes.md", one_plain_task, None);
        assert_eq!(res.level, TriageLevel::Fyi);

        let marker_doc = "> **NEEDS REVIEW:** verify fallback timeout\n";
        let res = classify_document("notes/summary.md", marker_doc, None);
        assert_eq!(res.level, TriageLevel::Decision);
        assert!(
            res.reason
                .as_deref()
                .unwrap_or("")
                .contains("NEEDS REVIEW:")
        );

        let blocked_doc = "BLOCKED: waiting on API token rotation\n";
        let res = classify_document("status.md", blocked_doc, None);
        assert_eq!(res.level, TriageLevel::Decision);
    }

    #[test]
    fn open_questions_ignores_urls_and_code_spans() {
        let url_doc = "\
## Open Questions
See https://example.com/search?foo=bar
Check [docs](https://example.com/path?a=1&b=2)
Inspect `is_ready?`
";
        let res = classify_document("spec.md", url_doc, None);
        assert_eq!(res.level, TriageLevel::None);

        let real_question = "\
## Open Questions
- Should we keep `is_ready?` as the method name?
";
        let res = classify_document("spec.md", real_question, None);
        assert_eq!(res.level, TriageLevel::Decision);
        assert!(
            res.reason
                .as_deref()
                .unwrap_or("")
                .contains("1 open question")
        );

        let outside_section = "\
## Summary
Isn't this nice?
";
        let res = classify_document("summary.md", outside_section, None);
        assert_eq!(res.level, TriageLevel::Fyi);
    }

    #[test]
    fn detects_fyi_paths_and_completed_checklists() {
        for path in [
            "CHANGELOG.md",
            "docs/walkthrough.md",
            "summary.md",
            "notes/standup.md",
            "weekly-report.md",
            "release-notes.md",
            "project-status.md",
            "setup-guide.md",
            "README.md",
        ] {
            let res = classify_document(path, "Plain informational text.\n", None);
            assert_eq!(res.level, TriageLevel::Fyi, "path={path}");
        }

        let completed = "- [x] Build feature\n* [X] Add tests\n";
        let res = classify_document("misc.md", completed, None);
        assert_eq!(res.level, TriageLevel::Fyi);
        assert!(
            res.reason
                .as_deref()
                .unwrap_or("")
                .contains("All 2 tasks checked")
        );
    }

    #[test]
    fn skips_documents_over_2mb_and_caps_reason_with_no_control_chars() {
        let huge = format!("DECISION: pick one\n{}", "a".repeat(MAX_TRIAGE_BYTES + 1));
        assert_eq!(
            classify_document("big.md", &huge, None),
            TriageResult::default()
        );

        let dirty_heading = format!(
            "## Decisions Needed \u{0007}{}\n## Approval Required {}\nDECISION: choose\n- [ ] Approve {}\n",
            "x".repeat(120),
            "y".repeat(120),
            "z".repeat(120)
        );
        let res = classify_document("doc.md", &dirty_heading, None);
        assert_eq!(res.level, TriageLevel::Decision);
        let reason = res.reason.expect("expected reason");
        assert!(reason.chars().count() <= MAX_REASON_CHARS);
        assert!(reason.chars().all(|c| !c.is_control()));

        // Direct check on clean_reason capping over 160 chars.
        let long_reason =
            clean_reason(&format!("{} \u{0007} {}", "a".repeat(120), "b".repeat(120)))
                .expect("expected capped reason");
        assert_eq!(long_reason.chars().count(), MAX_REASON_CHARS);
        assert!(long_reason.ends_with("..."));
        assert!(long_reason.chars().all(|c| !c.is_control()));
    }

    #[test]
    fn normalize_tag_rules() {
        assert_eq!(normalize_tag("  Frontend  "), Some("frontend".to_string()));
        assert_eq!(
            normalize_tag("Needs   Review\tNow"),
            Some("needs-review-now".to_string())
        );
        assert_eq!(
            normalize_tag("foo--bar---baz"),
            Some("foo-bar-baz".to_string())
        );
        assert_eq!(
            normalize_tag("__hello_world__"),
            Some("hello_world".to_string())
        );
        assert_eq!(normalize_tag("--a - b--"), Some("a-b".to_string()));
        assert_eq!(
            normalize_tag("hello! @world#2"),
            Some("hello-world2".to_string())
        );
        assert_eq!(normalize_tag("---___   "), None);
        assert_eq!(normalize_tag(""), None);
        assert_eq!(normalize_tag("日本語"), None);

        let long_with_dash = format!("{}-bbbbbbbb", "a".repeat(31));
        let norm = normalize_tag(&long_with_dash).expect("expected tag");
        assert_eq!(norm.len(), 31);
        assert!(!norm.ends_with('-'));
    }
}
