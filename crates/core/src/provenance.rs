use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::registry::read_file_bytes_contained;

const MAX_FIELD_CHARS: usize = 128;
const MAX_PROMPT_CHARS: usize = 512;
const MAX_SIDECAR_BYTES: u64 = 64 * 1024;
const MAX_GIT_HEAD_BYTES: u64 = 1024;
const DETACHED_PREFIX_LEN: usize = 8;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProvenanceSource {
    Frontmatter,
    Sidecar,
    Cli,
    Inferred,
}

impl ProvenanceSource {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Frontmatter => "frontmatter",
            Self::Sidecar => "sidecar",
            Self::Cli => "cli",
            Self::Inferred => "inferred",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        match raw {
            "frontmatter" => Self::Frontmatter,
            "sidecar" => Self::Sidecar,
            "cli" => Self::Cli,
            _ => Self::Inferred,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProvenanceSummary {
    pub agent: Option<String>,
    pub git_branch: Option<String>,
    pub session_short: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProvenanceInput {
    pub agent: Option<String>,
    pub repo_name: Option<String>,
    pub git_branch: Option<String>,
    pub session_id: Option<String>,
    pub prompt_summary: Option<String>,
    pub source: ProvenanceSource,
}

impl ProvenanceInput {
    fn is_empty(&self) -> bool {
        self.agent.is_none()
            && self.repo_name.is_none()
            && self.git_branch.is_none()
            && self.session_id.is_none()
            && self.prompt_summary.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProvenanceRecord {
    pub id: i64,
    pub file_id: i64,
    pub agent: Option<String>,
    pub repo_name: Option<String>,
    pub git_branch: Option<String>,
    pub session_id: Option<String>,
    pub prompt_summary: Option<String>,
    pub source: ProvenanceSource,
    pub content_hash: Option<String>,
    pub created_at: i64,
}

pub fn summarize_provenance(input: &ProvenanceRecord) -> ProvenanceSummary {
    let session_short = input
        .session_id
        .as_deref()
        .map(|s| s.chars().take(8).collect::<String>())
        .filter(|s| !s.is_empty());
    ProvenanceSummary {
        agent: input.agent.clone(),
        git_branch: input.git_branch.clone(),
        session_short,
    }
}

/// Sanitizes a single-line plain-text provenance field: strips surrounding matching
/// YAML scalar quotes, turns `\n`/`\r`/`\t` (and other whitespace) into single spaces,
/// strips remaining ASCII control characters, collapses excess whitespace, trims,
/// caps at `max_chars` Unicode scalar values, and returns `None` if empty.
///
/// Printable characters such as `<script>` are intentionally preserved because
/// provenance fields are stored as plain text; HTML escaping is the UI layer's
/// responsibility.
fn sanitize_field(raw: &str, max_chars: usize) -> Option<String> {
    let unquoted = strip_matching_quotes(raw.trim());
    sanitize_plain_text(unquoted, max_chars)
}

/// Normalizes already-unquoted plain text (see `sanitize_field` for control-character
/// and HTML-escaping semantics).
fn sanitize_plain_text(raw: &str, max_chars: usize) -> Option<String> {
    let mut normalized = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        match ch {
            '\n' | '\r' | '\t' | ' ' => {
                if !prev_space {
                    normalized.push(' ');
                    prev_space = true;
                }
            }
            c if c.is_ascii_control() => {}
            c if c.is_whitespace() => {
                if !prev_space {
                    normalized.push(' ');
                    prev_space = true;
                }
            }
            c => {
                normalized.push(c);
                prev_space = false;
            }
        }
    }
    if normalized.ends_with(' ') {
        normalized.pop();
    }
    if normalized.is_empty() {
        return None;
    }
    let capped: String = normalized.chars().take(max_chars).collect();
    let trimmed = capped.trim_end();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn strip_matching_quotes(s: &str) -> &str {
    let bytes = s.as_bytes();
    if bytes.len() < 2 {
        return s;
    }
    match (bytes[0], bytes[bytes.len() - 1]) {
        (b'"', b'"') => {
            let inner = &bytes[1..bytes.len() - 1];
            let mut escaped = false;
            for &b in inner {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    return s;
                }
            }
            if escaped {
                return s;
            }
            &s[1..s.len() - 1]
        }
        (b'\'', b'\'') => {
            let inner = &bytes[1..bytes.len() - 1];
            let mut i = 0;
            while i < inner.len() {
                if inner[i] == b'\'' {
                    if i + 1 < inner.len() && inner[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    return s;
                }
                i += 1;
            }
            &s[1..s.len() - 1]
        }
        _ => s,
    }
}

fn parse_yaml_scalar(raw_value: &str) -> Option<(String, bool)> {
    let trimmed = raw_value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::with_capacity(rest.len());
        let mut chars = rest.chars();
        let mut closed = false;
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('0') => {}
                    Some(other) => out.push(other),
                    None => return None,
                }
            } else if ch == '"' {
                closed = true;
                break;
            } else {
                out.push(ch);
            }
        }
        if !closed {
            return None;
        }
        let trailing = chars.as_str().trim_start();
        if !trailing.is_empty() && !trailing.starts_with('#') {
            return None;
        }
        return Some((out, true));
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        let mut out = String::with_capacity(rest.len());
        let mut chars = rest.chars().peekable();
        let mut closed = false;
        let mut trailing_start = String::new();
        while let Some(ch) = chars.next() {
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    out.push('\'');
                } else {
                    closed = true;
                    trailing_start = chars.collect();
                    break;
                }
            } else {
                out.push(ch);
            }
        }
        if !closed {
            return None;
        }
        let trailing = trailing_start.trim_start();
        if !trailing.is_empty() && !trailing.starts_with('#') {
            return None;
        }
        return Some((out, true));
    }

    // Unquoted scalar: strip inline `#` comment when preceded by whitespace or at start.
    let mut end = trimmed.len();
    let mut prev_ws = true;
    for (idx, ch) in trimmed.char_indices() {
        if ch == '#' && prev_ws {
            end = idx;
            break;
        }
        prev_ws = ch == ' ' || ch == '\t';
    }
    let scalar = trimmed[..end].trim();
    if scalar.is_empty()
        || scalar.starts_with('[')
        || scalar.starts_with('{')
        || matches!(scalar, "|" | ">" | "|-" | ">-" | "|+" | ">+" | "~")
        || scalar.eq_ignore_ascii_case("null")
    {
        return None;
    }
    Some((scalar.to_string(), false))
}

pub fn parse_frontmatter_provenance(front_matter: &str) -> Option<ProvenanceInput> {
    let mut agent = None;
    let mut repo_name = None;
    let mut git_branch = None;
    let mut session_id = None;
    let mut prompt_summary = None;

    for line in front_matter.lines() {
        // Ignore indented lines (nested YAML objects/arrays) and top-level sequence entries.
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("- ")
            || trimmed == "-"
            || trimmed == "---"
            || trimmed == "..."
        {
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once(':') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let max_chars = match key.as_str() {
            "agent" | "generated_by" | "generated-by" | "repo" | "repository" | "branch"
            | "git_branch" | "session" | "session_id" => MAX_FIELD_CHARS,
            "prompt" | "prompt_summary" => MAX_PROMPT_CHARS,
            _ => continue,
        };
        let Some((scalar, already_unquoted)) = parse_yaml_scalar(raw_value) else {
            continue;
        };
        let clean = if already_unquoted {
            sanitize_plain_text(&scalar, max_chars)
        } else {
            sanitize_field(&scalar, max_chars)
        };
        let Some(clean) = clean else {
            continue;
        };
        match key.as_str() {
            "agent" | "generated_by" | "generated-by" => agent = Some(clean),
            "repo" | "repository" => repo_name = Some(clean),
            "branch" | "git_branch" => git_branch = Some(clean),
            "session" | "session_id" => session_id = Some(clean),
            "prompt" | "prompt_summary" => prompt_summary = Some(clean),
            _ => {}
        }
    }

    let input = ProvenanceInput {
        agent,
        repo_name,
        git_branch,
        session_id,
        prompt_summary,
        source: ProvenanceSource::Frontmatter,
    };
    if input.is_empty() { None } else { Some(input) }
}

fn adjacent_sidecar_path(file_path: &Path) -> PathBuf {
    let mut os = file_path.as_os_str().to_os_string();
    os.push(".unskim.json");
    PathBuf::from(os)
}

fn meta_sidecar_path(project_root: &Path, file_path: &Path) -> Option<PathBuf> {
    let canonical_root = fs::canonicalize(project_root).ok()?;
    let canonical_file = fs::canonicalize(file_path).ok()?;
    let rel = canonical_file.strip_prefix(&canonical_root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        if let Component::Normal(part) = comp {
            parts.push(part.to_str()?);
        }
    }
    if parts.is_empty() {
        return None;
    }
    let rel_key = parts.join("/");
    let hash = crate::blake3_hex(rel_key.as_bytes());
    Some(
        canonical_root
            .join(".unskim")
            .join("meta")
            .join(format!("{hash}.json")),
    )
}

fn read_sidecar_json(project_root: &Path, sidecar: &Path) -> Option<ProvenanceInput> {
    let meta = fs::symlink_metadata(sidecar).ok()?;
    if !meta.file_type().is_file() {
        // Reject symlinks (even intra-root ones), directories, FIFOs, and devices.
        return None;
    }
    let bytes =
        match read_file_bytes_contained(sidecar, Some(project_root), false, MAX_SIDECAR_BYTES) {
            Ok(Some((_canonical, bytes))) => bytes,
            Ok(None) | Err(_) => return None,
        };
    parse_sidecar_json(&bytes)
}

fn parse_sidecar_json(bytes: &[u8]) -> Option<ProvenanceInput> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let obj = value.as_object()?;

    let get_str = |keys: &[&str], max_chars: usize| -> Option<String> {
        for key in keys {
            if let Some(raw) = obj.get(*key).and_then(Value::as_str)
                && let Some(clean) = sanitize_plain_text(raw, max_chars)
            {
                return Some(clean);
            }
        }
        None
    };

    let input = ProvenanceInput {
        agent: get_str(&["agent"], MAX_FIELD_CHARS),
        repo_name: get_str(&["repo", "repoName"], MAX_FIELD_CHARS),
        git_branch: get_str(&["branch", "gitBranch"], MAX_FIELD_CHARS),
        session_id: get_str(&["session", "sessionId"], MAX_FIELD_CHARS),
        prompt_summary: get_str(&["prompt", "promptSummary"], MAX_PROMPT_CHARS),
        source: ProvenanceSource::Sidecar,
    };
    if input.is_empty() { None } else { Some(input) }
}

pub fn read_sidecar_provenance(project_root: &Path, file_path: &Path) -> Option<ProvenanceInput> {
    let adjacent = adjacent_sidecar_path(file_path);
    if let Some(prov) = read_sidecar_json(project_root, &adjacent) {
        return Some(prov);
    }
    let meta = meta_sidecar_path(project_root, file_path)?;
    read_sidecar_json(project_root, &meta)
}

pub fn read_git_head_branch(project_root: &Path) -> Option<String> {
    let head_path = project_root.join(".git").join("HEAD");
    let bytes = match read_file_bytes_contained(
        &head_path,
        Some(project_root),
        false,
        MAX_GIT_HEAD_BYTES,
    ) {
        Ok(Some((_canonical, bytes))) => bytes,
        Ok(None) | Err(_) => return None,
    };
    let text = std::str::from_utf8(&bytes).ok()?;
    let content = text.trim();
    if content.is_empty() {
        return None;
    }
    if let Some(target) = content.strip_prefix("ref:") {
        let branch = target.trim().strip_prefix("refs/heads/")?;
        if branch.contains(['\n', '\r']) {
            return None;
        }
        return sanitize_plain_text(branch, MAX_FIELD_CHARS);
    }
    if (DETACHED_PREFIX_LEN..=64).contains(&content.len())
        && content.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Some(format!(
            "detached@{}",
            content[..DETACHED_PREFIX_LEN].to_ascii_lowercase()
        ));
    }
    None
}

fn is_claude_plans_path(path: &Path) -> bool {
    let mut prev_is_claude = false;
    for component in path.components() {
        match component {
            Component::Normal(name) => {
                let is_claude = name == ".claude";
                if prev_is_claude && name == "plans" {
                    return true;
                }
                prev_is_claude = is_claude;
            }
            _ => prev_is_claude = false,
        }
    }
    false
}

pub fn infer_provenance_for_file(
    project_root: &Path,
    project_name: &str,
    file_path: &Path,
    front_matter: Option<&str>,
) -> Option<ProvenanceInput> {
    let sidecar = read_sidecar_provenance(project_root, file_path);
    let fm = front_matter.and_then(parse_frontmatter_provenance);

    let source = if sidecar.is_some() {
        ProvenanceSource::Sidecar
    } else if fm.is_some() {
        ProvenanceSource::Frontmatter
    } else {
        ProvenanceSource::Inferred
    };

    let sidecar_ref = sidecar.as_ref();
    let fm_ref = fm.as_ref();

    let agent = sidecar_ref
        .and_then(|p| p.agent.clone())
        .or_else(|| fm_ref.and_then(|p| p.agent.clone()))
        .or_else(|| {
            (is_claude_plans_path(project_root) || is_claude_plans_path(file_path))
                .then(|| "claude-code".to_string())
        });

    let repo_name = sidecar_ref
        .and_then(|p| p.repo_name.clone())
        .or_else(|| fm_ref.and_then(|p| p.repo_name.clone()))
        .or_else(|| sanitize_plain_text(project_name, MAX_FIELD_CHARS));

    let git_branch = sidecar_ref
        .and_then(|p| p.git_branch.clone())
        .or_else(|| fm_ref.and_then(|p| p.git_branch.clone()))
        .or_else(|| read_git_head_branch(project_root));

    let session_id = sidecar_ref
        .and_then(|p| p.session_id.clone())
        .or_else(|| fm_ref.and_then(|p| p.session_id.clone()));

    let prompt_summary = sidecar_ref
        .and_then(|p| p.prompt_summary.clone())
        .or_else(|| fm_ref.and_then(|p| p.prompt_summary.clone()));

    let input = ProvenanceInput {
        agent,
        repo_name,
        git_branch,
        session_id,
        prompt_summary,
        source,
    };
    if input.is_empty() { None } else { Some(input) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    #[test]
    fn sanitize_field_strips_controls_collapses_whitespace_quotes_and_caps() {
        assert_eq!(
            sanitize_field("  \"claude\x00\x07\t\n  code\"  ", 128),
            Some("claude code".to_string())
        );
        assert_eq!(
            sanitize_field("  'codex-cli'  ", 128),
            Some("codex-cli".to_string())
        );
        // Multiple quoted segments are not stripped from the outer ends.
        assert_eq!(
            sanitize_field("\"a\" and \"b\"", 128),
            Some("\"a\" and \"b\"".to_string())
        );
        assert_eq!(sanitize_field("   \r\n\t\x1b\x7f  ", 128), None);
        assert_eq!(sanitize_field("\"   \"", 128), None);
        assert_eq!(
            sanitize_field(&"a".repeat(200), MAX_FIELD_CHARS)
                .unwrap()
                .len(),
            MAX_FIELD_CHARS
        );
        assert_eq!(
            sanitize_field(&"p".repeat(600), MAX_PROMPT_CHARS)
                .unwrap()
                .len(),
            MAX_PROMPT_CHARS
        );
        // Plain-text preservation: HTML escaping happens in the UI layer.
        assert_eq!(
            sanitize_field("<script>alert(1)</script>", 128),
            Some("<script>alert(1)</script>".to_string())
        );
    }

    #[test]
    fn parse_frontmatter_variants_quotes_comments_and_nested_ignored() {
        let fm = r#"---
# leading comment
Generated-By: "claude\t\tcode" # inline comment
REPOSITORY: 'acme/unskim'
git_branch: feat/provenance
Session_ID: "abc12345-def6"
prompt_summary: "Fix \"login\"\nbug #42"
tags:
  - alpha
  - beta
nested:
  agent: should-be-ignored
  branch: nested-branch
flow_array: [one, two]
flow_obj: {agent: nope}
block_scalar: |
  multiline
empty_val:
null_val: null
...
"#;
        let prov = parse_frontmatter_provenance(fm).unwrap();
        assert_eq!(prov.source, ProvenanceSource::Frontmatter);
        assert_eq!(prov.agent.as_deref(), Some("claude code"));
        assert_eq!(prov.repo_name.as_deref(), Some("acme/unskim"));
        assert_eq!(prov.git_branch.as_deref(), Some("feat/provenance"));
        assert_eq!(prov.session_id.as_deref(), Some("abc12345-def6"));
        assert_eq!(
            prov.prompt_summary.as_deref(),
            Some("Fix \"login\" bug #42")
        );

        // Alternative aliases + single-quote escaping + actual control char + escaped CRLF.
        let fm_alt = "generated_by: 'it''s-agent'\nrepo: my-repo\nbranch: main\nsession: s-999\nprompt: \"<script>alert('xss')</script>\x07\\r\\nnow\"";
        let prov_alt = parse_frontmatter_provenance(fm_alt).unwrap();
        assert_eq!(prov_alt.agent.as_deref(), Some("it's-agent"));
        assert_eq!(prov_alt.repo_name.as_deref(), Some("my-repo"));
        assert_eq!(prov_alt.git_branch.as_deref(), Some("main"));
        assert_eq!(prov_alt.session_id.as_deref(), Some("s-999"));
        assert_eq!(
            prov_alt.prompt_summary.as_deref(),
            Some("<script>alert('xss')</script> now")
        );

        // Explicitly quoted inner quotes are preserved (not double-stripped).
        let fm_quoted = "prompt: '\"quoted\"'";
        assert_eq!(
            parse_frontmatter_provenance(fm_quoted)
                .unwrap()
                .prompt_summary
                .as_deref(),
            Some("\"quoted\"")
        );
    }

    #[test]
    fn parse_frontmatter_returns_none_when_empty_or_unrecognized() {
        assert_eq!(parse_frontmatter_provenance(""), None);
        assert_eq!(
            parse_frontmatter_provenance(
                "title: Hello\ntags: [a, b]\nagent: \nnested:\n  agent: ignored\n"
            ),
            None
        );
        assert_eq!(parse_frontmatter_provenance("agent: \"unterminated"), None);
        assert_eq!(parse_frontmatter_provenance("agent: [a, b]"), None);
        assert_eq!(parse_frontmatter_provenance("agent: {a: b}"), None);
    }

    #[test]
    fn sidecar_adjacent_and_meta_paths_work() {
        let dir = TempDir::new().unwrap();
        let sub = dir.path().join("docs");
        fs::create_dir_all(&sub).unwrap();
        let md = sub.join("plan.md");
        fs::write(&md, "# Plan").unwrap();

        // Meta sidecar hashed by canonical relative path with `/` separator.
        let hash = crate::blake3_hex(b"docs/plan.md");
        let meta_dir = dir.path().join(".unskim").join("meta");
        fs::create_dir_all(&meta_dir).unwrap();
        fs::write(
            meta_dir.join(format!("{hash}.json")),
            r#"{
                "agent": "meta-agent",
                "repoName": "meta-repo",
                "gitBranch": "meta-branch",
                "sessionId": "meta-session-1234",
                "promptSummary": "meta <script>prompt</script>\nline2"
            }"#,
        )
        .unwrap();

        let from_meta = read_sidecar_provenance(dir.path(), &md).unwrap();
        assert_eq!(from_meta.source, ProvenanceSource::Sidecar);
        assert_eq!(from_meta.agent.as_deref(), Some("meta-agent"));
        assert_eq!(from_meta.repo_name.as_deref(), Some("meta-repo"));
        assert_eq!(from_meta.git_branch.as_deref(), Some("meta-branch"));
        assert_eq!(from_meta.session_id.as_deref(), Some("meta-session-1234"));
        assert_eq!(
            from_meta.prompt_summary.as_deref(),
            Some("meta <script>prompt</script> line2")
        );

        // Adjacent sidecar takes precedence over meta sidecar.
        let adjacent = sub.join("plan.md.unskim.json");
        fs::write(
            &adjacent,
            r#"{"agent": "adjacent-agent", "repo": "adj-repo", "branch": "adj-branch", "session": "s1", "prompt": "hi"}"#,
        )
        .unwrap();
        let from_adj = read_sidecar_provenance(dir.path(), &md).unwrap();
        assert_eq!(from_adj.agent.as_deref(), Some("adjacent-agent"));
        assert_eq!(from_adj.repo_name.as_deref(), Some("adj-repo"));
        assert_eq!(from_adj.git_branch.as_deref(), Some("adj-branch"));
        assert_eq!(from_adj.session_id.as_deref(), Some("s1"));
        assert_eq!(from_adj.prompt_summary.as_deref(), Some("hi"));
    }

    #[test]
    fn sidecar_rejects_oversized_symlink_and_malformed_json() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let md = dir.path().join("plan.md");
        fs::write(&md, "# Plan").unwrap();
        let adjacent = dir.path().join("plan.md.unskim.json");

        // Oversized (> 64 KiB)
        let huge = format!(
            "{{\"agent\":\"a\",\"prompt\":\"{}\"}}",
            "x".repeat((MAX_SIDECAR_BYTES as usize) + 64)
        );
        fs::write(&adjacent, huge).unwrap();
        assert_eq!(read_sidecar_provenance(dir.path(), &md), None);

        // Malformed JSON
        fs::write(&adjacent, "{not valid json").unwrap();
        assert_eq!(read_sidecar_provenance(dir.path(), &md), None);

        // Valid JSON but non-string values
        fs::write(&adjacent, r#"{"agent": 42, "repo": ["x"]}"#).unwrap();
        assert_eq!(read_sidecar_provenance(dir.path(), &md), None);

        #[cfg(unix)]
        {
            // Symlink pointing outside project root
            fs::remove_file(&adjacent).unwrap();
            let outside_json = outside.path().join("secret.json");
            fs::write(&outside_json, r#"{"agent":"evil"}"#).unwrap();
            symlink(&outside_json, &adjacent).unwrap();
            assert_eq!(read_sidecar_provenance(dir.path(), &md), None);

            // Symlink pointing inside project root (still rejected)
            fs::remove_file(&adjacent).unwrap();
            let inside_json = dir.path().join("real.json");
            fs::write(&inside_json, r#"{"agent":"symlinked-inside"}"#).unwrap();
            symlink(&inside_json, &adjacent).unwrap();
            assert_eq!(read_sidecar_provenance(dir.path(), &md), None);
        }
        #[cfg(not(unix))]
        let _ = outside;
    }

    #[test]
    fn read_git_head_handles_symbolic_detached_missing_and_symlink_escape() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();

        // Missing .git
        assert_eq!(read_git_head_branch(dir.path()), None);

        let git_dir = dir.path().join(".git");
        fs::create_dir_all(&git_dir).unwrap();
        let head = git_dir.join("HEAD");

        // Symbolic ref
        fs::write(&head, "ref: refs/heads/feat/provenance-v1\n").unwrap();
        assert_eq!(
            read_git_head_branch(dir.path()),
            Some("feat/provenance-v1".to_string())
        );

        // Non-branch ref ignored
        fs::write(&head, "ref: refs/tags/v1.0.0\n").unwrap();
        assert_eq!(read_git_head_branch(dir.path()), None);

        // Multi-line symbolic ref rejected
        fs::write(&head, "ref: refs/heads/main\nextra-line\n").unwrap();
        assert_eq!(read_git_head_branch(dir.path()), None);

        // Detached SHA
        fs::write(&head, "A1B2C3D4E5F678901234567890abcdef12345678\n").unwrap();
        assert_eq!(
            read_git_head_branch(dir.path()),
            Some("detached@a1b2c3d4".to_string())
        );

        // Oversized HEAD (> 1024 bytes)
        fs::write(
            &head,
            format!(
                "ref: refs/heads/{}\n",
                "b".repeat(MAX_GIT_HEAD_BYTES as usize)
            ),
        )
        .unwrap();
        assert_eq!(read_git_head_branch(dir.path()), None);

        #[cfg(unix)]
        {
            // Symlink escaping project root
            fs::remove_file(&head).unwrap();
            let outside_head = outside.path().join("HEAD");
            fs::write(&outside_head, "ref: refs/heads/escaped\n").unwrap();
            symlink(&outside_head, &head).unwrap();
            assert_eq!(read_git_head_branch(dir.path()), None);
        }
        #[cfg(not(unix))]
        let _ = outside;
    }

    #[test]
    fn infer_precedence_sidecar_over_frontmatter_over_inferred_and_claude_plans() {
        let dir = TempDir::new().unwrap();
        let git_dir = dir.path().join(".git");
        fs::create_dir_all(&git_dir).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();

        let plans_dir = dir.path().join(".claude").join("plans");
        fs::create_dir_all(&plans_dir).unwrap();
        let md = plans_dir.join("roadmap.md");
        fs::write(&md, "# Roadmap").unwrap();

        // Inferred only (.claude/plans + project_name + .git/HEAD)
        let inferred = infer_provenance_for_file(dir.path(), "unskim", &md, None).unwrap();
        assert_eq!(inferred.source, ProvenanceSource::Inferred);
        assert_eq!(inferred.agent.as_deref(), Some("claude-code"));
        assert_eq!(inferred.repo_name.as_deref(), Some("unskim"));
        assert_eq!(inferred.git_branch.as_deref(), Some("main"));
        assert_eq!(inferred.session_id, None);
        assert_eq!(inferred.prompt_summary, None);

        // Frontmatter overrides inferred agent/branch while keeping fallback repo_name.
        let fm = "agent: fm-agent\nbranch: fm-branch\nsession_id: fm-session\n";
        let from_fm = infer_provenance_for_file(dir.path(), "unskim", &md, Some(fm)).unwrap();
        assert_eq!(from_fm.source, ProvenanceSource::Frontmatter);
        assert_eq!(from_fm.agent.as_deref(), Some("fm-agent"));
        assert_eq!(from_fm.repo_name.as_deref(), Some("unskim"));
        assert_eq!(from_fm.git_branch.as_deref(), Some("fm-branch"));
        assert_eq!(from_fm.session_id.as_deref(), Some("fm-session"));

        // Sidecar overrides frontmatter on set fields and falls back to frontmatter/inferred on missing fields.
        let adjacent = plans_dir.join("roadmap.md.unskim.json");
        fs::write(
            &adjacent,
            r#"{"agent": "sidecar-agent", "prompt": "sidecar prompt"}"#,
        )
        .unwrap();
        let from_sc = infer_provenance_for_file(dir.path(), "unskim", &md, Some(fm)).unwrap();
        assert_eq!(from_sc.source, ProvenanceSource::Sidecar);
        assert_eq!(from_sc.agent.as_deref(), Some("sidecar-agent"));
        assert_eq!(from_sc.repo_name.as_deref(), Some("unskim"));
        assert_eq!(from_sc.git_branch.as_deref(), Some("fm-branch"));
        assert_eq!(from_sc.session_id.as_deref(), Some("fm-session"));
        assert_eq!(from_sc.prompt_summary.as_deref(), Some("sidecar prompt"));
    }

    #[test]
    fn infer_claude_plans_checks_root_and_rejects_non_adjacent_components() {
        let root_under_claude = TempDir::new().unwrap();
        let plans_root = root_under_claude.path().join(".claude").join("plans");
        fs::create_dir_all(&plans_root).unwrap();
        let md = plans_root.join("p.md");
        fs::write(&md, "# P").unwrap();
        let prov = infer_provenance_for_file(&plans_root, "", Path::new("p.md"), None).unwrap();
        assert_eq!(prov.agent.as_deref(), Some("claude-code"));
        assert_eq!(prov.repo_name, None);

        // Non-adjacent `.claude` and `plans` components do not infer claude-code.
        let other = TempDir::new().unwrap();
        let nested = other.path().join(".claude").join("other").join("plans");
        fs::create_dir_all(&nested).unwrap();
        let other_md = nested.join("note.md");
        fs::write(&other_md, "# Note").unwrap();
        assert_eq!(
            infer_provenance_for_file(other.path(), "   ", &other_md, None),
            None
        );
    }

    #[test]
    fn summarizes_and_preserves_script_tag_as_plain_text() {
        let rec = ProvenanceRecord {
            id: 1,
            file_id: 2,
            agent: Some("<script>alert(1)</script>".to_string()),
            repo_name: Some("repo".to_string()),
            git_branch: Some("main".to_string()),
            session_id: Some("1234567890abcdef".to_string()),
            prompt_summary: None,
            source: ProvenanceSource::Sidecar,
            content_hash: None,
            created_at: 0,
        };
        let summary = summarize_provenance(&rec);
        assert_eq!(summary.agent.as_deref(), Some("<script>alert(1)</script>"));
        assert_eq!(summary.git_branch.as_deref(), Some("main"));
        assert_eq!(summary.session_short.as_deref(), Some("12345678"));
    }
}
