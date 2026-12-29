mod client;
mod hooks;

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use md_core::ipc_proto::{
    EXIT_APP_UNREACHABLE, EXIT_CHANGES_REQUESTED, EXIT_ERROR, EXIT_OK, IPC_PROTOCOL_VERSION,
    InboxParams, IpcProvenance, OpenParams, ReviewResultPayload, format_review_markdown,
};
use md_core::{
    SymbolIndex, TriageLevel, blake3_hex, check_document_reality, classify_document,
    is_markdown_path,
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

fn main() {
    #[cfg(unix)]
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
        "review" => cmd_open_or_review(rest, true),
        "inbox" => cmd_inbox(rest),
        "check" => cmd_check(rest),
        "hook" => cmd_hook(rest),
        "status" => cmd_status(),
        "doctor" => cmd_doctor(),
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
  unskim review <file.md> [same flags as open --wait]
  unskim inbox [--filter all|decision|fyi|pinned|archived|awaiting]
  unskim check <file.md> [--root <dir>] [--strict] [--symbols]
  unskim hook <claude-post-tool|claude-stop|codex-notify|cursor>
              [--wait] [--best-effort] [--format json|markdown] [--timeout <sec>]
  unskim status
  unskim doctor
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

    let paths = client::IpcPaths::default_macos()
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
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--filter" => {
                i += 1;
                filter = Some(require_arg(args, i, "--filter")?);
            }
            "--format" => {
                i += 1;
                let _ = require_arg(args, i, "--format")?;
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
    let paths = client::IpcPaths::default_macos()
        .map_err(|msg| client::ClientError::new(EXIT_ERROR, msg))?;
    let params = serde_json::to_value(InboxParams { filter })
        .map_err(|err| client::ClientError::new(EXIT_ERROR, err.to_string()))?;
    let evt = client::send_request_once(&paths, "inbox", params, false)?;
    if let Some(payload) = evt.payload {
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    }
    Ok(EXIT_OK)
}

fn cmd_check(args: &[String]) -> Result<i32, client::ClientError> {
    let mut file_arg: Option<String> = None;
    let mut root_arg: Option<String> = None;
    let mut strict = false;
    let mut with_symbols = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root_arg = Some(require_arg(args, i, "--root")?);
            }
            "--strict" => strict = true,
            "--symbols" => with_symbols = true,
            "--no-symbols" => with_symbols = false,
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
    let report = check_document_reality(&root, &rel_path, &md, &hash, sym_idx.as_ref());
    let triage = classify_document(&rel_path, &md, None);

    let out = serde_json::json!({
        "file": canon_file.to_string_lossy(),
        "relativePath": rel_path,
        "triage": triage,
        "reality": report,
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());

    if strict && (report.missing_paths > 0 || report.unknown_scripts > 0) {
        Ok(EXIT_CHANGES_REQUESTED)
    } else {
        Ok(EXIT_OK)
    }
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
    let mut timeout_secs: u64 = 0;
    let mut format = "markdown".to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--wait" => wait = true,
            "--best-effort" => best_effort = true,
            "--timeout" => {
                i += 1;
                let raw = require_arg(args, i, "--timeout")?;
                timeout_secs = raw.parse::<u64>().unwrap_or(0);
            }
            "--format" => {
                i += 1;
                let raw = require_arg(args, i, "--format")?;
                if raw == "json" || raw == "markdown" {
                    format = raw;
                }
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

    let paths = client::IpcPaths::default_macos()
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
            client::send_review_and_wait(&paths, params_val, true, timeout_secs, &INTERRUPTED)
        } else {
            client::send_request_once(&paths, "open", params_val, true)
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
    let paths = client::IpcPaths::default_macos()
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
    let paths = client::IpcPaths::default_macos()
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
                println!(
                    "{label:8}: {kind} mode={:04o} uid={}",
                    m.mode() & 0o7777,
                    m.uid()
                );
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
