mod client;
mod hooks;

use std::fs;
use std::io::{self, Read};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use md_core::ipc_proto::{
    EXIT_APP_UNREACHABLE, EXIT_CHANGES_REQUESTED, EXIT_ERROR, EXIT_OK, IPC_PROTOCOL_VERSION,
    InboxParams, IpcProvenance, OpenParams, ReviewResultPayload, format_review_markdown,
};
use md_core::{
    IGNORED_DIRS, RealityContext, RealityReport, RealitySeverity, SymbolIndex, TriageLevel,
    blake3_hex, classify_document, is_markdown_path,
};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(_sig: i32) {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
fn install_signal_handlers() {
    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;
    unsafe extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    unsafe {
        let _ = signal(SIGINT, handle_signal);
        let _ = signal(SIGTERM, handle_signal);
    }
}

#[cfg(windows)]
extern "system" fn handle_console_ctrl(_ctrl_type: u32) -> i32 {
    INTERRUPTED.store(true, Ordering::SeqCst);
    1
}

#[cfg(windows)]
fn install_signal_handlers() {
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(handle_console_ctrl), 1);
    }
}

fn main() {
    #[cfg(any(unix, windows))]
    install_signal_handlers();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let exit_code = match run(&args) {
        Ok(code) => code,
        Err(err) => {
            if !err.message.is_empty() {
                eprintln!("unskim: {}", err.message);
            }
            err.code
        }
    };
    std::process::exit(exit_code);
}

fn run(args: &[String]) -> Result<i32, client::ClientError> {
    let Some(cmd) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(EXIT_ERROR);
    };
    let rest = &args[1..];
    match cmd {
        "open" => cmd_open_or_review(rest, false),
        "open-dir" => cmd_open_dir(rest),
        "review" => cmd_open_or_review(rest, true),
        "inbox" => cmd_inbox(rest),
        "check" => cmd_check(rest),
        "check-dir" => cmd_check_dir(rest),
        "hook" => cmd_hook(rest),
        "status" => cmd_status(),
        "doctor" => cmd_doctor(),
        "debug" => cmd_debug(),
        "version" | "--version" | "-V" => {
            println!(
                "unskim {} (protocol {})",
                env!("CARGO_PKG_VERSION"),
                IPC_PROTOCOL_VERSION
            );
            Ok(EXIT_OK)
        }
        "help" | "--help" | "-h" => {
            print_usage();
            Ok(EXIT_OK)
        }
        other => Err(client::ClientError::new(
            EXIT_ERROR,
            format!("Unknown command '{other}'. Run `unskim --help`."),
        )),
    }
}

fn print_usage() {
    eprintln!(
        "Usage:
  unskim open <file.md> [--beside] [--wait] [--agent <name>] [--repo <name>]
                        [--branch <name>] [--session <id>] [--prompt <text>]
                        [--prompt-stdin] [--triage decision|fyi]
                        [--timeout <sec>] [--format json|markdown] [--no-launch]
  unskim open-dir <dir> [--max <N>] [--agent <name>] [--session <id>]
                        [--prompt <text>] [--no-launch]
  unskim review <file.md> [same flags as open --wait]
  unskim inbox [--filter all|decision|fyi|pinned|archived|awaiting]
               [--format json|text] [--no-launch]
  unskim check <file.md> [--root <dir>] [--strict] [--include-bare]
                         [--symbols] [--format json|text]
  unskim check-dir <dir> [--root <dir>] [--strict] [--include-bare]
                         [--symbols] [--format json|text]
  unskim hook <claude-post-tool|claude-stop|codex-notify|cursor>
              [--wait] [--best-effort] [--no-launch] [--format json|markdown] [--timeout <sec>]
  unskim status
  unskim doctor
  unskim debug
  unskim version"
    );
}

fn resolve_markdown_arg(raw: &str) -> Result<PathBuf, client::ClientError> {
    if raw.contains('\0') {
        return Err(client::ClientError::new(
            EXIT_ERROR,
            "File path contains a NUL byte.",
        ));
    }
    let path = Path::new(raw);
    let canon = fs::canonicalize(path).map_err(|err| {
        client::ClientError::new(EXIT_ERROR, format!("Cannot access '{raw}': {err}"))
    })?;
    if !canon.is_file() {
        return Err(client::ClientError::new(
            EXIT_ERROR,
            format!("'{raw}' is not a regular file."),
        ));
    }
    if !is_markdown_path(&canon) {
        return Err(client::ClientError::new(
            EXIT_ERROR,
            format!("'{raw}' is not a Markdown file (.md, .markdown, .mdx)."),
        ));
    }
    Ok(canon)
}

fn cmd_open_or_review(args: &[String], force_wait: bool) -> Result<i32, client::ClientError> {
    let mut file_arg: Option<String> = None;
    let mut beside = false;
    let mut wait = force_wait;
    let mut allow_launch = true;
    let mut timeout_secs: u64 = 0;
    let mut format = "json".to_string();
    let mut prov = IpcProvenance::default();
    let mut prompt_stdin = false;
    let mut triage_hint: Option<TriageLevel> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--beside" => beside = true,
            "--wait" => wait = true,
            "--no-launch" => allow_launch = false,
            "--prompt-stdin" => prompt_stdin = true,
            "--agent" => {
                i += 1;
                prov.agent = Some(require_arg(args, i, "--agent")?);
            }
            "--repo" => {
                i += 1;
                prov.repo_name = Some(require_arg(args, i, "--repo")?);
            }
            "--branch" => {
                i += 1;
                prov.git_branch = Some(require_arg(args, i, "--branch")?);
            }
            "--session" => {
                i += 1;
                prov.session_id = Some(require_arg(args, i, "--session")?);
            }
            "--prompt" => {
                i += 1;
                prov.prompt_summary = Some(require_arg(args, i, "--prompt")?);
            }
            "--triage" => {
                i += 1;
                let v = require_arg(args, i, "--triage")?;
                triage_hint = match v.to_ascii_lowercase().as_str() {
                    "decision" => Some(TriageLevel::Decision),
                    "fyi" => Some(TriageLevel::Fyi),
                    _ => {
                        return Err(client::ClientError::new(
                            EXIT_ERROR,
                            "Expected --triage decision|fyi.",
                        ));
                    }
                };
            }
            "--timeout" => {
                i += 1;
                let raw = require_arg(args, i, "--timeout")?;
                timeout_secs = raw.parse::<u64>().map_err(|_| {
                    client::ClientError::new(EXIT_ERROR, "Invalid --timeout value.")
                })?;
            }
            "--format" => {
                i += 1;
                let raw = require_arg(args, i, "--format")?;
                if raw != "json" && raw != "markdown" {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        "Expected --format json|markdown.",
                    ));
                }
                format = raw;
            }
            other if other.starts_with('-') => {
                return Err(client::ClientError::new(
                    EXIT_ERROR,
                    format!("Unknown flag '{other}'."),
                ));
            }
            positional => {
                if file_arg.is_none() {
                    file_arg = Some(positional.to_string());
                } else {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        format!("Unexpected extra argument '{positional}'."),
                    ));
                }
            }
        }
        i += 1;
    }

    if prompt_stdin {
        let mut buf = String::new();
        io::stdin()
            .take(8192)
            .read_to_string(&mut buf)
            .map_err(|err| client::ClientError::new(EXIT_ERROR, err.to_string()))?;
        prov.prompt_summary = Some(buf);
    }

    let raw_file = file_arg
        .ok_or_else(|| client::ClientError::new(EXIT_ERROR, "Missing Markdown file path."))?;
    let canon = resolve_markdown_arg(&raw_file)?;

    let has_prov = prov.agent.is_some()
        || prov.repo_name.is_some()
        || prov.git_branch.is_some()
        || prov.session_id.is_some()
        || prov.prompt_summary.is_some();

    let params = OpenParams {
        path: canon.to_string_lossy().into_owned(),
        beside,
        wait,
        provenance: has_prov.then(|| prov.sanitized()),
        triage_hint,
    };
    let params_val = serde_json::to_value(&params)
        .map_err(|err| client::ClientError::new(EXIT_ERROR, err.to_string()))?;

    let paths = client::IpcPaths::default_platform()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;

    if !wait {
        let evt = client::send_request_once(&paths, "open", params_val, allow_launch)?;
        if let Some(payload) = evt.payload {
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_default()
            );
        }
        return Ok(EXIT_OK);
    }

    let evt =
        client::send_review_and_wait(&paths, params_val, allow_launch, timeout_secs, &INTERRUPTED)?;
    let payload_val = evt
        .payload
        .ok_or_else(|| client::ClientError::new(EXIT_ERROR, "Review response missing payload."))?;
    let result: ReviewResultPayload = serde_json::from_value(payload_val).map_err(|err| {
        client::ClientError::new(EXIT_ERROR, format!("Bad review payload: {err}"))
    })?;
    if format == "markdown" {
        print!("{}", format_review_markdown(&result));
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&result).unwrap_or_default()
        );
    }
    Ok(result.decision.exit_code())
}

fn cmd_inbox(args: &[String]) -> Result<i32, client::ClientError> {
    let mut filter: Option<String> = None;
    let mut format = "json".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--filter" => {
                i += 1;
                filter = Some(require_arg(args, i, "--filter")?);
            }
            "--no-launch" => {
                // `inbox` never auto-launches the app; accepted for flag consistency.
            }
            "--format" => {
                i += 1;
                let raw = require_arg(args, i, "--format")?;
                if raw != "json" && raw != "text" {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        "Expected --format json|text.",
                    ));
                }
                format = raw;
            }
            other => {
                return Err(client::ClientError::new(
                    EXIT_ERROR,
                    format!("Unknown flag '{other}'."),
                ));
            }
        }
        i += 1;
    }
    let paths = client::IpcPaths::default_platform()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;
    let params = serde_json::to_value(InboxParams { filter })
        .map_err(|err| client::ClientError::new(EXIT_ERROR, err.to_string()))?;
    let evt = client::send_request_once(&paths, "inbox", params, false)?;
    if let Some(payload) = evt.payload {
        if format == "text" {
            print_inbox_text(&payload);
        } else {
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_default()
            );
        }
    }
    Ok(EXIT_OK)
}

fn print_inbox_text(payload: &serde_json::Value) {
    let unread = payload
        .get("unreadCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let changed = payload
        .get("changedCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let decision = payload
        .get("decisionCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let awaiting = payload
        .get("awaitingCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    println!("inbox: unread={unread} changed={changed} decision={decision} awaiting={awaiting}");
    if let Some(items) = payload.get("items").and_then(|v| v.as_array()) {
        for item in items {
            let id = item.get("fileId").and_then(|v| v.as_i64()).unwrap_or(0);
            let rel = item.get("relPath").and_then(|v| v.as_str()).unwrap_or("");
            let proj = item
                .get("projectName")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let status = item.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let triage = item
                .get("triageLevel")
                .and_then(|v| v.as_str())
                .unwrap_or("none");
            let review = item
                .get("reviewState")
                .and_then(|v| v.as_str())
                .unwrap_or("none");
            println!(
                "  #{id:<4} [{status:<7} triage={triage:<8} review={review:<8}] {proj} / {rel}"
            );
        }
    }
}

fn cmd_check(args: &[String]) -> Result<i32, client::ClientError> {
    let mut file_arg: Option<String> = None;
    let mut root_arg: Option<String> = None;
    let mut strict = false;
    let mut include_bare = false;
    let mut with_symbols = false;
    let mut format = "json".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root_arg = Some(require_arg(args, i, "--root")?);
            }
            "--strict" => strict = true,
            "--include-bare" => include_bare = true,
            "--symbols" => with_symbols = true,
            "--no-symbols" => with_symbols = false,
            "--format" => {
                i += 1;
                let raw = require_arg(args, i, "--format")?;
                if raw != "json" && raw != "text" {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        "Expected --format json|text.",
                    ));
                }
                format = raw;
            }
            other if other.starts_with('-') => {
                return Err(client::ClientError::new(
                    EXIT_ERROR,
                    format!("Unknown flag '{other}'."),
                ));
            }
            pos => {
                if file_arg.is_none() {
                    file_arg = Some(pos.to_string());
                } else {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        format!("Unexpected argument '{pos}'."),
                    ));
                }
            }
        }
        i += 1;
    }

    let raw_file = file_arg
        .ok_or_else(|| client::ClientError::new(EXIT_ERROR, "Missing Markdown file path."))?;
    let canon_file = resolve_markdown_arg(&raw_file)?;
    let root = match root_arg {
        Some(r) => fs::canonicalize(&r).map_err(|err| {
            client::ClientError::new(EXIT_ERROR, format!("Cannot access root '{r}': {err}"))
        })?,
        None => find_nearest_repo_root(&canon_file)
            .unwrap_or_else(|| canon_file.parent().unwrap_or(Path::new(".")).to_path_buf()),
    };
    let rel_path = canon_file
        .strip_prefix(&root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| {
            canon_file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });

    let bytes = fs::read(&canon_file)
        .map_err(|err| client::ClientError::new(EXIT_ERROR, format!("Cannot read file: {err}")))?;
    let hash = blake3_hex(&bytes);
    let md = String::from_utf8_lossy(&bytes);
    let sym_idx = with_symbols.then(|| SymbolIndex::build(&root));
    let mut ctx = RealityContext::new(&root, sym_idx.as_ref());
    let report = ctx.check(&rel_path, &md, &hash);
    let triage = classify_document(&rel_path, &md, None);

    if format == "text" {
        print_check_text(&rel_path, &triage, &report);
    } else {
        let out = serde_json::json!({
            "file": canon_file.to_string_lossy(),
            "relativePath": rel_path,
            "triage": triage,
            "reality": report,
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    }

    let strict_hits = report.missing_paths
        + report.unknown_scripts
        + if include_bare {
            report.unresolved_names
        } else {
            0
        };
    if strict && strict_hits > 0 {
        Ok(EXIT_CHANGES_REQUESTED)
    } else {
        Ok(EXIT_OK)
    }
}

fn severity_tag(sev: RealitySeverity) -> &'static str {
    match sev {
        RealitySeverity::OutOfRoot => "OUT_OF_ROOT",
        RealitySeverity::MissingPath => "MISSING",
        RealitySeverity::UnresolvedName => "UNRESOLVED",
        RealitySeverity::AmbiguousPath => "AMBIGUOUS",
        RealitySeverity::LineOutOfRange => "LINE",
        RealitySeverity::UnknownScript => "SCRIPT",
        RealitySeverity::UnknownSymbol => "SYMBOL",
    }
}

fn print_check_text(rel_path: &str, triage: &md_core::TriageResult, report: &RealityReport) {
    let warnings = report.missing_paths + report.unknown_scripts;
    println!(
        "{rel_path}  [warnings={warnings} missing={} bare={} ambiguous={} line={} script={} symbol={} triage={:?}]",
        report.missing_paths,
        report.unresolved_names,
        report.ambiguous_paths,
        report.line_errors,
        report.unknown_scripts,
        report.unknown_symbols,
        triage.level,
    );
    if let Some(reason) = &triage.reason {
        println!("  triage: {reason}");
    }
    for f in &report.findings {
        let sugg = f
            .suggestion
            .as_deref()
            .map(|s| format!(" (did you mean `{s}`?)"))
            .unwrap_or_default();
        println!(
            "  L{:<4} {:<11} `{}` — {}{sugg}",
            f.line,
            severity_tag(f.severity),
            f.token,
            f.message
        );
    }
}

fn collect_markdown_files_in_dir(dir: &Path, out: &mut Vec<PathBuf>, max_seen: usize) {
    if out.len() >= max_seen {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        if out.len() >= max_seen {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let skip = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| IGNORED_DIRS.contains(&n) || n == ".svelte-kit");
            if !skip {
                collect_markdown_files_in_dir(&path, out, max_seen);
            }
        } else if meta.is_file() && is_markdown_path(&path) {
            out.push(path);
        }
    }
}

fn cmd_open_dir(args: &[String]) -> Result<i32, client::ClientError> {
    let mut dir_arg: Option<String> = None;
    let mut max_open: usize = 15;
    let mut allow_launch = true;
    let mut prov = IpcProvenance::default();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--max" => {
                i += 1;
                let raw = require_arg(args, i, "--max")?;
                max_open = raw.parse::<usize>().unwrap_or(15).clamp(1, 15);
            }
            "--no-launch" => allow_launch = false,
            "--agent" => {
                i += 1;
                prov.agent = Some(require_arg(args, i, "--agent")?);
            }
            "--session" => {
                i += 1;
                prov.session_id = Some(require_arg(args, i, "--session")?);
            }
            "--prompt" => {
                i += 1;
                prov.prompt_summary = Some(require_arg(args, i, "--prompt")?);
            }
            other if other.starts_with('-') => {
                return Err(client::ClientError::new(
                    EXIT_ERROR,
                    format!("Unknown flag '{other}'."),
                ));
            }
            pos => {
                if dir_arg.is_none() {
                    dir_arg = Some(pos.to_string());
                } else {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        format!("Unexpected argument '{pos}'."),
                    ));
                }
            }
        }
        i += 1;
    }

    let raw_dir =
        dir_arg.ok_or_else(|| client::ClientError::new(EXIT_ERROR, "Missing directory path."))?;
    let canon_dir = fs::canonicalize(&raw_dir).map_err(|err| {
        client::ClientError::new(EXIT_ERROR, format!("Cannot access '{raw_dir}': {err}"))
    })?;
    if !canon_dir.is_dir() {
        return Err(client::ClientError::new(
            EXIT_ERROR,
            format!("'{raw_dir}' is not a directory."),
        ));
    }

    let mut files = Vec::new();
    collect_markdown_files_in_dir(&canon_dir, &mut files, 500);
    if files.is_empty() {
        println!("No Markdown files found in {}", canon_dir.display());
        return Ok(EXIT_OK);
    }

    let has_prov =
        prov.agent.is_some() || prov.session_id.is_some() || prov.prompt_summary.is_some();
    let paths = client::IpcPaths::default_platform()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;

    let mut opened = 0usize;
    let total = files.len();
    for (idx, file) in files.iter().take(max_open).enumerate() {
        let params = OpenParams {
            path: file.to_string_lossy().into_owned(),
            beside: idx > 0,
            wait: false,
            provenance: has_prov.then(|| prov.sanitized()),
            triage_hint: None,
        };
        let params_val = serde_json::to_value(&params)
            .map_err(|err| client::ClientError::new(EXIT_ERROR, err.to_string()))?;
        client::send_request_once(&paths, "open", params_val, allow_launch && idx == 0)?;
        opened += 1;
        println!("opened: {}", file.display());
    }
    if total > opened {
        println!("note: {total} Markdown files found; opened first {opened} (pane cap = 15).");
    }
    Ok(EXIT_OK)
}

fn cmd_check_dir(args: &[String]) -> Result<i32, client::ClientError> {
    let mut dir_arg: Option<String> = None;
    let mut root_arg: Option<String> = None;
    let mut strict = false;
    let mut include_bare = false;
    let mut with_symbols = false;
    let mut format = "text".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root_arg = Some(require_arg(args, i, "--root")?);
            }
            "--strict" => strict = true,
            "--include-bare" => include_bare = true,
            "--symbols" => with_symbols = true,
            "--no-symbols" => with_symbols = false,
            "--format" => {
                i += 1;
                let raw = require_arg(args, i, "--format")?;
                if raw != "json" && raw != "text" {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        "Expected --format json|text.",
                    ));
                }
                format = raw;
            }
            other if other.starts_with('-') => {
                return Err(client::ClientError::new(
                    EXIT_ERROR,
                    format!("Unknown flag '{other}'."),
                ));
            }
            pos => {
                if dir_arg.is_none() {
                    dir_arg = Some(pos.to_string());
                } else {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        format!("Unexpected argument '{pos}'."),
                    ));
                }
            }
        }
        i += 1;
    }

    let raw_dir =
        dir_arg.ok_or_else(|| client::ClientError::new(EXIT_ERROR, "Missing directory path."))?;
    let canon_dir = fs::canonicalize(&raw_dir).map_err(|err| {
        client::ClientError::new(EXIT_ERROR, format!("Cannot access '{raw_dir}': {err}"))
    })?;
    if !canon_dir.is_dir() {
        return Err(client::ClientError::new(
            EXIT_ERROR,
            format!("'{raw_dir}' is not a directory."),
        ));
    }
    let root = match root_arg {
        Some(r) => fs::canonicalize(&r).map_err(|err| {
            client::ClientError::new(EXIT_ERROR, format!("Cannot access root '{r}': {err}"))
        })?,
        None => find_nearest_repo_root(&canon_dir.join("README.md"))
            .unwrap_or_else(|| canon_dir.clone()),
    };

    let mut files = Vec::new();
    collect_markdown_files_in_dir(&canon_dir, &mut files, 500);
    let sym_idx = with_symbols.then(|| SymbolIndex::build(&root));
    // Build repository context once and reuse file index, manifests, and line cache across all docs.
    let mut ctx = RealityContext::new(&root, sym_idx.as_ref());

    let mut total_warnings = 0usize;
    let mut total_unresolved = 0usize;
    let mut total_ambiguous = 0usize;
    let mut total_symbols = 0usize;
    let mut json_rows = Vec::new();

    for file in &files {
        let Ok(bytes) = fs::read(file) else {
            continue;
        };
        let hash = blake3_hex(&bytes);
        let md = String::from_utf8_lossy(&bytes);
        let rel_path = file
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| file.to_string_lossy().into_owned());
        let report = ctx.check(&rel_path, &md, &hash);
        let triage = classify_document(&rel_path, &md, None);
        total_warnings += report.missing_paths + report.unknown_scripts;
        total_unresolved += report.unresolved_names;
        total_ambiguous += report.ambiguous_paths;
        total_symbols += report.unknown_symbols;

        if format == "text" {
            if !report.findings.is_empty() || triage.level == TriageLevel::Decision {
                print_check_text(&rel_path, &triage, &report);
            }
        } else {
            json_rows.push(serde_json::json!({
                "relativePath": rel_path,
                "triage": triage,
                "reality": report,
            }));
        }
    }

    if format == "text" {
        println!(
            "summary: files={} warnings={} bare={} ambiguous={} symbols={}",
            files.len(),
            total_warnings,
            total_unresolved,
            total_ambiguous,
            total_symbols
        );
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "directory": canon_dir.to_string_lossy(),
                "root": root.to_string_lossy(),
                "fileCount": files.len(),
                "totalWarnings": total_warnings,
                "totalUnresolved": total_unresolved,
                "totalAmbiguous": total_ambiguous,
                "totalSymbols": total_symbols,
                "files": json_rows,
            }))
            .unwrap_or_default()
        );
    }

    let strict_hits = total_warnings + if include_bare { total_unresolved } else { 0 };
    if strict && strict_hits > 0 {
        Ok(EXIT_CHANGES_REQUESTED)
    } else {
        Ok(EXIT_OK)
    }
}

fn cmd_debug() -> Result<i32, client::ClientError> {
    let rc = cmd_doctor()?;
    #[cfg(unix)]
    if let Some(home) = std::env::var_os("HOME") {
        let symlink_path = PathBuf::from(home)
            .join(".local")
            .join("bin")
            .join("unskim");
        match fs::symlink_metadata(&symlink_path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let target = fs::read_link(&symlink_path)
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "unreadable".to_string());
                println!("symlink : {} -> {target}", symlink_path.display());
            }
            Ok(_) => println!(
                "symlink : {} (regular file, not symlink)",
                symlink_path.display()
            ),
            Err(_) => println!("symlink : not installed at {}", symlink_path.display()),
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let bin_dir = PathBuf::from(local).join("Unskim").join("bin");
        println!("cli_bin : {}", bin_dir.display());
    }
    let paths = client::IpcPaths::default_platform()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;
    if let Ok(evt) = client::send_request_once(&paths, "status", serde_json::json!({}), false)
        && let Some(payload) = evt.payload
    {
        println!("status  : {payload}");
    }
    if let Ok(evt) = client::send_request_once(
        &paths,
        "inbox",
        serde_json::json!({ "filter": "all" }),
        false,
    ) && let Some(payload) = evt.payload
    {
        let u = payload
            .get("unreadCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let c = payload
            .get("changedCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let d = payload
            .get("decisionCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let a = payload
            .get("awaitingCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        println!("inbox   : unread={u} changed={c} decision={d} awaiting={a}");
    }
    Ok(rc)
}

fn find_nearest_repo_root(file: &Path) -> Option<PathBuf> {
    let mut cur = file.parent()?;
    loop {
        if cur.join(".git").exists()
            || cur.join("Cargo.toml").exists()
            || cur.join("package.json").exists()
        {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
}

fn cmd_hook(args: &[String]) -> Result<i32, client::ClientError> {
    let Some(kind) = args.first().map(String::as_str) else {
        return Err(client::ClientError::new(EXIT_ERROR, "Missing hook kind."));
    };
    let mut wait = false;
    let mut best_effort = false;
    let mut allow_launch = true;
    let mut timeout_secs: u64 = 0;
    let mut format = "markdown".to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--wait" => wait = true,
            "--best-effort" => best_effort = true,
            "--no-launch" => allow_launch = false,
            "--timeout" => {
                i += 1;
                let raw = require_arg(args, i, "--timeout")?;
                timeout_secs = raw.parse::<u64>().map_err(|_| {
                    client::ClientError::new(EXIT_ERROR, "Invalid --timeout value.")
                })?;
            }
            "--format" => {
                i += 1;
                let raw = require_arg(args, i, "--format")?;
                if raw != "json" && raw != "markdown" {
                    return Err(client::ClientError::new(
                        EXIT_ERROR,
                        "Expected --format json|markdown.",
                    ));
                }
                format = raw;
            }
            other => {
                return Err(client::ClientError::new(
                    EXIT_ERROR,
                    format!("Unknown hook flag '{other}'."),
                ));
            }
        }
        i += 1;
    }

    let mut stdin_buf = String::new();
    io::stdin()
        .take(256 * 1024)
        .read_to_string(&mut stdin_buf)
        .map_err(|err| client::ClientError::new(EXIT_ERROR, err.to_string()))?;

    let payload = match hooks::parse_hook_stdin(kind, &stdin_buf) {
        Ok(p) => p,
        Err(msg) => {
            if best_effort {
                eprintln!("unskim: {msg}");
                return Ok(EXIT_OK);
            }
            return Err(client::ClientError::new(EXIT_ERROR, msg));
        }
    };

    if payload.paths.is_empty() {
        return Ok(EXIT_OK);
    }

    let paths = client::IpcPaths::default_platform()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;

    let prov = IpcProvenance {
        agent: Some(payload.agent),
        session_id: payload.session_id,
        prompt_summary: payload.prompt,
        ..Default::default()
    }
    .sanitized();

    let mut final_code = EXIT_OK;
    for path in payload.paths {
        let Ok(canon) = fs::canonicalize(&path) else {
            continue;
        };
        if !canon.is_file() {
            continue;
        }
        let params = OpenParams {
            path: canon.to_string_lossy().into_owned(),
            beside: false,
            wait,
            provenance: Some(prov.clone()),
            triage_hint: None,
        };
        let params_val = serde_json::to_value(&params)
            .map_err(|err| client::ClientError::new(EXIT_ERROR, err.to_string()))?;
        let res = if wait {
            client::send_review_and_wait(
                &paths,
                params_val,
                allow_launch,
                timeout_secs,
                &INTERRUPTED,
            )
        } else {
            client::send_request_once(&paths, "open", params_val, allow_launch)
        };
        match res {
            Ok(evt) if wait => {
                if let Some(val) = evt.payload
                    && let Ok(rr) = serde_json::from_value::<ReviewResultPayload>(val)
                {
                    let rendered = if format == "markdown" {
                        format_review_markdown(&rr)
                    } else {
                        serde_json::to_string_pretty(&rr).unwrap_or_default()
                    };
                    if kind == "claude-stop" && rr.decision.exit_code() == EXIT_CHANGES_REQUESTED {
                        eprint!("{rendered}");
                    } else {
                        print!("{rendered}");
                    }
                    final_code = rr.decision.exit_code();
                }
            }
            Ok(_) => {}
            Err(err) if best_effort => {
                eprintln!("unskim: {}", err.message);
            }
            Err(err) => return Err(err),
        }
    }

    Ok(final_code)
}

fn cmd_status() -> Result<i32, client::ClientError> {
    let paths = client::IpcPaths::default_platform()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;
    let evt = client::send_request_once(&paths, "status", serde_json::json!({}), false)?;
    if let Some(payload) = evt.payload {
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    }
    Ok(EXIT_OK)
}

fn cmd_doctor() -> Result<i32, client::ClientError> {
    let paths = client::IpcPaths::default_platform()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    println!("binary:   {exe}");
    println!("protocol: {IPC_PROTOCOL_VERSION}");
    println!("ipc_dir:  {}", paths.dir.display());
    for (label, p) in [
        ("dir", &paths.dir),
        ("sock", &paths.sock),
        ("token", &paths.token),
        ("pid", &paths.pid),
    ] {
        match fs::symlink_metadata(p) {
            Ok(m) => {
                let kind = if m.file_type().is_symlink() {
                    "SYMLINK (UNSAFE)"
                } else if m.is_dir() {
                    "dir"
                } else if m.is_file() {
                    "file"
                } else {
                    "socket"
                };
                #[cfg(unix)]
                println!(
                    "{label:8}: {kind} mode={:04o} uid={}",
                    m.mode() & 0o7777,
                    m.uid()
                );
                #[cfg(not(unix))]
                println!("{label:8}: {kind}");
            }
            Err(_) => println!("{label:8}: missing"),
        }
    }
    match client::validate_ipc_security(&paths) {
        Ok(()) => {
            println!("security: OK");
            match client::send_request_once(&paths, "status", serde_json::json!({}), false) {
                Ok(_) => {
                    println!("app:      reachable");
                    Ok(EXIT_OK)
                }
                Err(err) => {
                    println!("app:      unreachable ({})", err.message);
                    Ok(EXIT_APP_UNREACHABLE)
                }
            }
        }
        Err(err) => {
            println!("security: FAIL ({})", err.message);
            Ok(err.code)
        }
    }
}

fn require_arg(args: &[String], idx: usize, flag: &str) -> Result<String, client::ClientError> {
    args.get(idx)
        .cloned()
        .ok_or_else(|| client::ClientError::new(EXIT_ERROR, format!("Missing value for {flag}.")))
}
