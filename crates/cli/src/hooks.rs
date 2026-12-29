use std::path::{Path, PathBuf};

use serde_json::Value;

use md_core::is_markdown_path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookPayload {
    pub agent: String,
    pub paths: Vec<PathBuf>,
    pub session_id: Option<String>,
    pub prompt: Option<String>,
}

/// Parses stdin JSON payloads from Claude Code, Codex CLI, or Cursor hooks.
/// Extracts only candidate Markdown paths (returning empty `paths` for non-Markdown turns
/// so hooks exit `0` immediately without touching the IPC socket).
pub fn parse_hook_stdin(kind: &str, raw: &str) -> Result<HookPayload, String> {
    let trimmed = raw.trim();
    let agent = match kind {
        "claude-post-tool" | "claude-stop" => "claude-code",
        "codex-notify" => "codex",
        "cursor" => "cursor",
        other => return Err(format!("Unknown hook kind: {other}")),
    }
    .to_string();

    if trimmed.is_empty() {
        return Ok(HookPayload {
            agent,
            paths: Vec::new(),
            session_id: None,
            prompt: None,
        });
    }

    let val: Value =
        serde_json::from_str(trimmed).map_err(|err| format!("Malformed hook JSON: {err}"))?;
    let cwd = val.get("cwd").and_then(Value::as_str).map(PathBuf::from);
    let session_id = val
        .get("session_id")
        .or_else(|| val.get("sessionId"))
        .or_else(|| val.get("thread-id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let prompt = val
        .get("prompt")
        .or_else(|| val.get("last-assistant-message"))
        .or_else(|| val.get("summary"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let mut raw_paths: Vec<String> = Vec::new();
    match kind {
        "claude-post-tool" => {
            if let Some(ti) = val.get("tool_input") {
                push_str(ti.get("file_path"), &mut raw_paths);
                push_str(ti.get("path"), &mut raw_paths);
            }
            push_str(val.get("file_path"), &mut raw_paths);
        }
        "claude-stop" => {
            push_str(val.get("file_path"), &mut raw_paths);
            push_str_array(val.get("files"), &mut raw_paths);
            push_str_array(val.get("modified_files"), &mut raw_paths);
        }
        "codex-notify" => {
            push_str(val.get("file_path"), &mut raw_paths);
            push_str_array(val.get("files"), &mut raw_paths);
            push_str_array(val.get("changed_files"), &mut raw_paths);
        }
        "cursor" => {
            push_str(val.get("file_path"), &mut raw_paths);
            push_str(val.get("filePath"), &mut raw_paths);
            push_str_array(val.get("files"), &mut raw_paths);
        }
        _ => {}
    }

    let mut paths = Vec::new();
    for p in raw_paths {
        let candidate = Path::new(&p);
        let full = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else if let Some(ref base) = cwd {
            base.join(candidate)
        } else {
            candidate.to_path_buf()
        };
        if is_markdown_path(&full) && !paths.contains(&full) {
            paths.push(full);
        }
    }

    Ok(HookPayload {
        agent,
        paths,
        session_id,
        prompt,
    })
}

fn push_str(v: Option<&Value>, out: &mut Vec<String>) {
    if let Some(s) = v.and_then(Value::as_str)
        && !s.trim().is_empty()
    {
        out.push(s.to_string());
    }
}

fn push_str_array(v: Option<&Value>, out: &mut Vec<String>) {
    if let Some(arr) = v.and_then(Value::as_array) {
        for item in arr {
            push_str(Some(item), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_non_markdown_claude_edit_hook() {
        let raw = r#"{"cwd":"/repo","session_id":"s1","tool_input":{"file_path":"src/main.ts"}}"#;
        let parsed = parse_hook_stdin("claude-post-tool", raw).unwrap();
        assert_eq!(parsed.agent, "claude-code");
        assert!(parsed.paths.is_empty());
        assert_eq!(parsed.session_id.as_deref(), Some("s1"));
    }

    #[test]
    fn resolves_relative_markdown_path_with_cwd() {
        let raw = r#"{"cwd":"/repo","session_id":"s2","tool_input":{"file_path":"docs/plan.md"}}"#;
        let parsed = parse_hook_stdin("claude-post-tool", raw).unwrap();
        assert_eq!(parsed.paths, vec![PathBuf::from("/repo/docs/plan.md")]);
    }

    #[test]
    fn parses_codex_and_cursor_payloads() {
        let codex = r#"{"cwd":"/r","thread-id":"t1","changed_files":["a.md","b.rs"],"last-assistant-message":"done"}"#;
        let p = parse_hook_stdin("codex-notify", codex).unwrap();
        assert_eq!(p.agent, "codex");
        assert_eq!(p.paths, vec![PathBuf::from("/r/a.md")]);
        assert_eq!(p.session_id.as_deref(), Some("t1"));

        let cursor = r#"{"filePath":"/r/spec.markdown","sessionId":"c1"}"#;
        let c = parse_hook_stdin("cursor", cursor).unwrap();
        assert_eq!(c.agent, "cursor");
        assert_eq!(c.paths, vec![PathBuf::from("/r/spec.markdown")]);
    }

    #[test]
    fn rejects_malformed_json_and_unknown_kind() {
        assert!(parse_hook_stdin("claude-post-tool", "{bad").is_err());
        assert!(parse_hook_stdin("nope", "{}").is_err());
    }
}
