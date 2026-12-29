//! Local authenticated Unix domain socket IPC server (zero TCP ports).

#[cfg(unix)]
mod unix {
    use std::collections::HashMap;
    use std::fs::{self, File, OpenOptions};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::os::unix::io::AsRawFd;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use md_core::ipc_proto::{
        EXIT_AUTH_ERROR, EXIT_ERROR, IPC_PROTOCOL_VERSION, InboxItemSummary, InboxParams,
        InboxSummaryPayload, IpcComment, IpcEvent, IpcProvenance, IpcRealitySummary, IpcRequest,
        MAX_IPC_FRAME_BYTES, OpenParams, ReviewDecision, ReviewResultPayload, StatusPayload,
        constant_time_eq, decode_ndjson_line, encode_ndjson_line,
    };
    use md_core::{
        FileId, ProvenanceInput, ProvenanceSource, ReviewState, TriageLevel, blake3_hex,
        check_document_reality, classify_document, is_markdown_path, read_file_bytes_contained,
    };
    use serde::Serialize;
    use tauri::{AppHandle, Emitter, Manager};

    use crate::{AppState, sync_dock_badge};

    const NON_WAIT_TIMEOUT: Duration = Duration::from_secs(5);
    const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(25);

    #[derive(Debug, Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ActiveReviewInfo {
        pub request_id: String,
        pub file_id: i64,
        pub agent: Option<String>,
        pub prompt_summary: Option<String>,
    }

    struct WaiterEntry {
        file_id: i64,
        abs_path: PathBuf,
        rel_path: String,
        info: ActiveReviewInfo,
        tx: Sender<ReviewResultPayload>,
    }

    #[derive(Default)]
    pub struct ReviewRegistry {
        by_request: HashMap<String, WaiterEntry>,
        by_file: HashMap<i64, String>,
    }

    impl ReviewRegistry {
        pub fn active_count(&self) -> usize {
            self.by_request.len()
        }

        pub fn active_for_file(&self, file_id: i64) -> Option<ActiveReviewInfo> {
            let req_id = self.by_file.get(&file_id)?;
            self.by_request.get(req_id).map(|w| w.info.clone())
        }
    }

    pub struct IpcServerState {
        pub socket_path: PathBuf,
        pub token: String,
        pub reviews: Mutex<ReviewRegistry>,
    }

    #[derive(Debug, Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct IpcOpenEventPayload {
        file_id: i64,
        beside: bool,
        review: Option<ActiveReviewInfo>,
    }

    pub fn start(app: AppHandle, app_data_dir: PathBuf) -> Result<Arc<IpcServerState>, String> {
        let ipc_dir = app_data_dir.join("ipc");
        ensure_owner_dir(&ipc_dir)?;

        let sock_path = ipc_dir.join("unskim.sock");
        let token_path = ipc_dir.join("unskim.token");
        let pid_path = ipc_dir.join("unskim.pid");

        prepare_stale_socket(&sock_path)?;
        let token = generate_hex_token()?;
        write_secret_file(&token_path, format!("{token}\n").as_bytes())?;
        write_secret_file(&pid_path, format!("{}\n", std::process::id()).as_bytes())?;

        let listener = UnixListener::bind(&sock_path)
            .map_err(|err| format!("Could not bind IPC socket: {err}"))?;
        fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o600))
            .map_err(|err| format!("Could not secure IPC socket perms: {err}"))?;

        let state = Arc::new(IpcServerState {
            socket_path: sock_path,
            token,
            reviews: Mutex::new(ReviewRegistry::default()),
        });

        let server_state = Arc::clone(&state);
        thread::Builder::new()
            .name("ipc-listener".to_string())
            .spawn(move || {
                for incoming in listener.incoming() {
                    let Ok(stream) = incoming else {
                        continue;
                    };
                    let app_conn = app.clone();
                    let st_conn = Arc::clone(&server_state);
                    let _ = thread::Builder::new()
                        .name("ipc-conn".to_string())
                        .spawn(move || handle_connection(app_conn, st_conn, stream));
                }
            })
            .map_err(|err| format!("Could not start IPC listener thread: {err}"))?;

        Ok(state)
    }

    pub fn submit_decision(
        app: &AppHandle,
        ipc: &IpcServerState,
        file_id: i64,
        decision: ReviewDecision,
        note: Option<String>,
    ) -> Result<(), String> {
        let entry = {
            let mut reg = ipc
                .reviews
                .lock()
                .map_err(|_| "Review registry lock failed.".to_string())?;
            let Some(req_id) = reg.by_file.remove(&file_id) else {
                return Err("No active review request for this file.".to_string());
            };
            reg.by_request
                .remove(&req_id)
                .ok_or_else(|| "Review request already completed.".to_string())?
        };

        let (content_hash, comments, reality_summary) = build_review_snapshot(app, file_id, &entry);
        let review_state = match decision {
            ReviewDecision::Approved => ReviewState::Approved,
            ReviewDecision::ChangesRequested => ReviewState::ChangesRequested,
            ReviewDecision::Dismissed | ReviewDecision::Cancelled => ReviewState::None,
        };

        if let Ok(db) = app.state::<AppState>().db.lock() {
            let _ = db.set_file_review_state(file_id, review_state);
        }

        let clean_note = note
            .as_deref()
            .and_then(|s| md_core::ipc_proto::sanitize_ipc_text(s, 2000));

        let payload = ReviewResultPayload {
            protocol: IPC_PROTOCOL_VERSION,
            request_id: entry.info.request_id.clone(),
            decision,
            file: entry.abs_path.to_string_lossy().into_owned(),
            relative_path: entry.rel_path.clone(),
            content_hash,
            note: clean_note,
            comments,
            reality_summary,
            decided_at: now_unix(),
        };

        let _ = entry.tx.send(payload);
        let _ = app.emit("review-cleared", serde_json::json!({ "fileId": file_id }));
        let _ = app.emit("inbox-updated", ());
        Ok(())
    }

    fn build_review_snapshot(
        app: &AppHandle,
        file_id: i64,
        entry: &WaiterEntry,
    ) -> (String, Vec<IpcComment>, Option<IpcRealitySummary>) {
        let state = app.state::<AppState>();
        let (target_opt, comments) = match state.db.lock() {
            Ok(db) => {
                let t = db.get_file_target(file_id).ok().flatten();
                let c = db
                    .list_comments(file_id)
                    .unwrap_or_default()
                    .iter()
                    .map(IpcComment::from)
                    .collect::<Vec<_>>();
                (t, c)
            }
            Err(_) => (None, Vec::new()),
        };

        let Some(target) = target_opt else {
            return (String::new(), comments, None);
        };
        let bytes = read_file_bytes_contained(
            &target.canonical_path,
            Some(&target.project_root),
            true,
            md_core::MAX_RENDER_BYTES as u64,
        )
        .ok()
        .flatten()
        .map(|(_, b)| b)
        .unwrap_or_default();
        let hash = blake3_hex(&bytes);
        let md = String::from_utf8_lossy(&bytes);
        let report =
            check_document_reality(&target.project_root, &entry.rel_path, &md, &hash, None);
        let summary = IpcRealitySummary {
            missing_paths: report.missing_paths,
            unresolved_names: report.unresolved_names,
            ambiguous_paths: report.ambiguous_paths,
            unknown_scripts: report.unknown_scripts,
            unknown_symbols: report.unknown_symbols,
        };
        (format!("blake3:{hash}"), comments, Some(summary))
    }

    fn handle_connection(app: AppHandle, ipc: Arc<IpcServerState>, stream: UnixStream) {
        if !verify_peer_uid(&stream) {
            let _ = write_event(
                &stream,
                &IpcEvent {
                    protocol: IPC_PROTOCOL_VERSION,
                    id: String::new(),
                    event: "error".to_string(),
                    file_id: None,
                    ok: Some(false),
                    error: Some("Peer UID mismatch.".to_string()),
                    error_code: Some(EXIT_AUTH_ERROR),
                    payload: None,
                },
            );
            return;
        }

        let _ = stream.set_read_timeout(Some(NON_WAIT_TIMEOUT));
        let _ = stream.set_write_timeout(Some(NON_WAIT_TIMEOUT));

        let Ok(cloned) = stream.try_clone() else {
            return;
        };
        let mut reader = BufReader::new(cloned);
        let mut raw = Vec::new();
        let mut limited = (&mut reader).take((MAX_IPC_FRAME_BYTES + 1) as u64);
        if limited.read_until(b'\n', &mut raw).is_err()
            || raw.is_empty()
            || raw.len() > MAX_IPC_FRAME_BYTES
        {
            return;
        }

        let Ok(req) = decode_ndjson_line::<IpcRequest>(&raw) else {
            let _ = write_error(&stream, "", "Malformed IPC request.", EXIT_ERROR);
            return;
        };
        if req.protocol != IPC_PROTOCOL_VERSION {
            let _ = write_error(
                &stream,
                &req.id,
                "IPC protocol version mismatch.",
                EXIT_ERROR,
            );
            return;
        }
        if !constant_time_eq(req.token.as_bytes(), ipc.token.as_bytes()) {
            let _ = write_error(&stream, &req.id, "Invalid IPC token.", EXIT_AUTH_ERROR);
            return;
        }

        match req.cmd.as_str() {
            "status" => {
                let active = ipc.reviews.lock().map(|r| r.active_count()).unwrap_or(0);
                let payload = StatusPayload {
                    running: true,
                    protocol: IPC_PROTOCOL_VERSION,
                    app_version: env!("CARGO_PKG_VERSION").to_string(),
                    pid: std::process::id(),
                    active_reviews: active,
                };
                let _ = write_event(
                    &stream,
                    &IpcEvent {
                        protocol: IPC_PROTOCOL_VERSION,
                        id: req.id,
                        event: "result".to_string(),
                        file_id: None,
                        ok: Some(true),
                        error: None,
                        error_code: None,
                        payload: serde_json::to_value(payload).ok(),
                    },
                );
            }
            "inbox" => handle_inbox(&app, &stream, &req),
            "cancel" => handle_cancel(&app, &ipc, &stream, &req),
            "open" | "review" => {
                let is_review = req.cmd == "review";
                handle_open_or_review(&app, &ipc, &stream, &req, is_review);
            }
            other => {
                let _ = write_error(
                    &stream,
                    &req.id,
                    &format!("Unknown IPC command '{other}'."),
                    EXIT_ERROR,
                );
            }
        }
    }

    fn triage_str(t: TriageLevel) -> &'static str {
        match t {
            TriageLevel::None => "none",
            TriageLevel::Fyi => "fyi",
            TriageLevel::Decision => "decision",
        }
    }

    fn review_str(r: ReviewState) -> &'static str {
        match r {
            ReviewState::None => "none",
            ReviewState::Awaiting => "awaiting",
            ReviewState::Approved => "approved",
            ReviewState::ChangesRequested => "changes_requested",
        }
    }

    fn handle_inbox(app: &AppHandle, stream: &UnixStream, req: &IpcRequest) {
        let params: InboxParams = serde_json::from_value(req.params.clone()).unwrap_or_default();
        let filter = params.filter.as_deref().unwrap_or("all");
        let state = app.state::<AppState>();
        let Ok(db) = state.db.lock() else {
            let _ = write_error(stream, &req.id, "Database lock failed.", EXIT_ERROR);
            return;
        };
        let rows = db.list_all_files().unwrap_or_default();
        let mut unread_count = 0usize;
        let mut changed_count = 0usize;
        let mut decision_count = 0usize;
        let mut awaiting_count = 0usize;
        let mut items = Vec::new();
        for row in rows {
            let eff_triage = row
                .triage_override
                .filter(|t| *t != TriageLevel::None)
                .unwrap_or(row.triage_level);
            if !row.archived {
                match row.status {
                    md_core::FileStatus::Unread => unread_count += 1,
                    md_core::FileStatus::Changed => changed_count += 1,
                    md_core::FileStatus::Read => {}
                }
                if eff_triage == TriageLevel::Decision {
                    decision_count += 1;
                }
                if row.review_state == ReviewState::Awaiting {
                    awaiting_count += 1;
                }
            }
            let include = match filter {
                "decision" => !row.archived && eff_triage == TriageLevel::Decision,
                "fyi" => !row.archived && eff_triage == TriageLevel::Fyi,
                "pinned" => row.pinned,
                "archived" => row.archived,
                "awaiting" => row.review_state == ReviewState::Awaiting,
                _ => !row.archived,
            };
            if include && items.len() < 100 {
                items.push(InboxItemSummary {
                    file_id: row.id,
                    project_name: row.project_name,
                    rel_path: row.rel_path,
                    file_name: row.file_name,
                    status: format!("{:?}", row.status).to_lowercase(),
                    triage_level: triage_str(eff_triage).to_string(),
                    review_state: review_str(row.review_state).to_string(),
                    modified_at: row.modified_at,
                });
            }
        }
        let payload = InboxSummaryPayload {
            unread_count,
            changed_count,
            decision_count,
            awaiting_count,
            items,
        };
        let _ = write_event(
            stream,
            &IpcEvent {
                protocol: IPC_PROTOCOL_VERSION,
                id: req.id.clone(),
                event: "result".to_string(),
                file_id: None,
                ok: Some(true),
                error: None,
                error_code: None,
                payload: serde_json::to_value(payload).ok(),
            },
        );
    }

    fn handle_cancel(
        app: &AppHandle,
        ipc: &Arc<IpcServerState>,
        stream: &UnixStream,
        req: &IpcRequest,
    ) {
        let removed = ipc.reviews.lock().ok().and_then(|mut reg| {
            let entry = reg.by_request.remove(&req.id)?;
            reg.by_file.remove(&entry.file_id);
            Some(entry)
        });
        if let Some(entry) = removed {
            if let Ok(db) = app.state::<AppState>().db.lock() {
                let _ = db.set_file_review_state(entry.file_id, ReviewState::None);
            }
            let payload = ReviewResultPayload {
                protocol: IPC_PROTOCOL_VERSION,
                request_id: entry.info.request_id,
                decision: ReviewDecision::Cancelled,
                file: entry.abs_path.to_string_lossy().into_owned(),
                relative_path: entry.rel_path,
                content_hash: String::new(),
                note: None,
                comments: Vec::new(),
                reality_summary: None,
                decided_at: now_unix(),
            };
            let _ = entry.tx.send(payload);
            let _ = app.emit(
                "review-cleared",
                serde_json::json!({ "fileId": entry.file_id }),
            );
            let _ = app.emit("inbox-updated", ());
        }
        let _ = write_event(
            stream,
            &IpcEvent {
                protocol: IPC_PROTOCOL_VERSION,
                id: req.id.clone(),
                event: "result".to_string(),
                file_id: None,
                ok: Some(true),
                error: None,
                error_code: None,
                payload: Some(serde_json::json!({ "cancelled": true })),
            },
        );
    }

    fn handle_open_or_review(
        app: &AppHandle,
        ipc: &Arc<IpcServerState>,
        stream: &UnixStream,
        req: &IpcRequest,
        force_review: bool,
    ) {
        let Ok(params) = serde_json::from_value::<OpenParams>(req.params.clone()) else {
            let _ = write_error(stream, &req.id, "Invalid open/review params.", EXIT_ERROR);
            return;
        };
        if params.path.contains('\0') {
            let _ = write_error(stream, &req.id, "Path contains NUL byte.", EXIT_ERROR);
            return;
        }
        let Ok(canon_path) = fs::canonicalize(&params.path) else {
            let _ = write_error(stream, &req.id, "File does not exist.", EXIT_ERROR);
            return;
        };
        if !canon_path.is_file() || !is_markdown_path(&canon_path) {
            let _ = write_error(
                stream,
                &req.id,
                "Target must be a Markdown file.",
                EXIT_ERROR,
            );
            return;
        }

        let wait = force_review || params.wait;
        let state = app.state::<AppState>();

        // Look up inside watched projects (never auto-adds folders or modifies watched files).
        let indexed_match = state.db.lock().ok().and_then(|db| {
            let projects = db.list_project_records().ok()?;
            let mut best: Option<(usize, i64, String, PathBuf)> = None;
            for p in projects {
                let Ok(croot) = fs::canonicalize(&p.root) else {
                    continue;
                };
                if let Ok(rel) = canon_path.strip_prefix(&croot) {
                    let depth = croot.components().count();
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    if best.as_ref().is_none_or(|(d, _, _, _)| depth > *d) {
                        best = Some((depth, p.id, rel_str, croot));
                    }
                }
            }
            let (_, proj_id, rel_str, croot) = best?;
            if let Ok(Some(fid)) = db.find_file_id_by_path(proj_id, &canon_path) {
                return Some((fid, rel_str, croot));
            }
            // Index this single file read-only into Unskim's DB if it already sits under a watched root.
            if let Ok(Some(entry)) = md_core::scan_single_file(&croot, &canon_path, None)
                && let Ok((fid, _)) = db.upsert_watched_file(proj_id, &entry, false)
            {
                return Some((fid, entry.rel_path, croot));
            }
            None
        });

        let Some((file_id, rel_path, project_root)) = indexed_match else {
            if wait {
                let _ = write_error(
                    stream,
                    &req.id,
                    "Add the file's folder to Unskim before requesting a blocking review.",
                    EXIT_ERROR,
                );
                return;
            }
            // Session read-only open outside watched folders.
            let registered = state
                .registry
                .lock()
                .ok()
                .and_then(|mut reg| reg.register_path(&canon_path).ok());
            if let Some(FileId(sid)) = registered {
                let _ = app.emit(
                    "cli-open-session",
                    serde_json::json!({ "sessionFileId": sid }),
                );
                let _ = write_event(
                    stream,
                    &IpcEvent {
                        protocol: IPC_PROTOCOL_VERSION,
                        id: req.id.clone(),
                        event: "result".to_string(),
                        file_id: None,
                        ok: Some(true),
                        error: None,
                        error_code: None,
                        payload: Some(serde_json::json!({ "opened": true, "session": true })),
                    },
                );
            } else {
                let _ = write_error(stream, &req.id, "Could not open file.", EXIT_ERROR);
            }
            return;
        };

        let clean_prov = params.provenance.as_ref().map(IpcProvenance::sanitized);
        let shared_bytes = if clean_prov.is_some() || params.triage_hint.is_some() {
            read_file_bytes_contained(
                &canon_path,
                Some(&project_root),
                true,
                md_core::MAX_RENDER_BYTES as u64,
            )
            .ok()
            .flatten()
            .map(|(_, b)| b)
        } else {
            None
        };

        if let Some(ref prov) = clean_prov
            && let Ok(db) = state.db.lock()
        {
            let content_hash = shared_bytes.as_deref().map(blake3_hex);
            let _ = db.upsert_provenance(
                file_id,
                &ProvenanceInput {
                    agent: prov.agent.clone(),
                    repo_name: prov.repo_name.clone(),
                    git_branch: prov.git_branch.clone(),
                    session_id: prov.session_id.clone(),
                    prompt_summary: prov.prompt_summary.clone(),
                    source: ProvenanceSource::Cli,
                },
                content_hash.as_deref(),
            );
        }

        if let Some(hint) = params.triage_hint
            && let Ok(db) = state.db.lock()
        {
            let md = shared_bytes
                .as_deref()
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            let auto = classify_document(&rel_path, &md, None);
            let reason = if hint == auto.level {
                auto.reason.as_deref()
            } else {
                Some("Requested via CLI")
            };
            let _ = db.set_file_triage_auto(file_id, hint, reason);
        }

        if !wait {
            let _ = app.emit(
                "review-requested",
                IpcOpenEventPayload {
                    file_id,
                    beside: params.beside,
                    review: None,
                },
            );
            let _ = app.emit("inbox-updated", ());
            sync_dock_badge(app);
            let _ = write_event(
                stream,
                &IpcEvent {
                    protocol: IPC_PROTOCOL_VERSION,
                    id: req.id.clone(),
                    event: "result".to_string(),
                    file_id: Some(file_id),
                    ok: Some(true),
                    error: None,
                    error_code: None,
                    payload: Some(serde_json::json!({ "opened": true, "fileId": file_id })),
                },
            );
            return;
        }

        // Register waiter (superseding any existing waiter for the same file cleanly).
        let (tx, rx) = mpsc::channel::<ReviewResultPayload>();
        let info = ActiveReviewInfo {
            request_id: req.id.clone(),
            file_id,
            agent: clean_prov.as_ref().and_then(|p| p.agent.clone()),
            prompt_summary: clean_prov.as_ref().and_then(|p| p.prompt_summary.clone()),
        };

        let superseded = ipc.reviews.lock().ok().and_then(|mut reg| {
            let prev = reg
                .by_file
                .insert(file_id, req.id.clone())
                .and_then(|old_id| reg.by_request.remove(&old_id));
            reg.by_request.insert(
                req.id.clone(),
                WaiterEntry {
                    file_id,
                    abs_path: canon_path.clone(),
                    rel_path: rel_path.clone(),
                    info: info.clone(),
                    tx,
                },
            );
            prev
        });
        if let Some(old) = superseded {
            let _ = old.tx.send(ReviewResultPayload {
                protocol: IPC_PROTOCOL_VERSION,
                request_id: old.info.request_id,
                decision: ReviewDecision::Cancelled,
                file: old.abs_path.to_string_lossy().into_owned(),
                relative_path: old.rel_path,
                content_hash: String::new(),
                note: Some("Superseded by a newer review request.".to_string()),
                comments: Vec::new(),
                reality_summary: None,
                decided_at: now_unix(),
            });
        }

        if let Ok(db) = state.db.lock() {
            let _ = db.set_file_review_state(file_id, ReviewState::Awaiting);
        }

        let _ = write_event(
            stream,
            &IpcEvent {
                protocol: IPC_PROTOCOL_VERSION,
                id: req.id.clone(),
                event: "accepted".to_string(),
                file_id: Some(file_id),
                ok: Some(true),
                error: None,
                error_code: None,
                payload: None,
            },
        );
        let _ = app.emit(
            "review-requested",
            IpcOpenEventPayload {
                file_id,
                beside: params.beside,
                review: Some(info),
            },
        );
        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(app);

        loop {
            match rx.recv_timeout(HEARTBEAT_INTERVAL) {
                Ok(result) => {
                    let _ = write_event(
                        stream,
                        &IpcEvent {
                            protocol: IPC_PROTOCOL_VERSION,
                            id: req.id.clone(),
                            event: "result".to_string(),
                            file_id: Some(file_id),
                            ok: Some(true),
                            error: None,
                            error_code: None,
                            payload: serde_json::to_value(result).ok(),
                        },
                    );
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {
                    let hb = write_event(
                        stream,
                        &IpcEvent {
                            protocol: IPC_PROTOCOL_VERSION,
                            id: req.id.clone(),
                            event: "heartbeat".to_string(),
                            file_id: Some(file_id),
                            ok: None,
                            error: None,
                            error_code: None,
                            payload: None,
                        },
                    );
                    if hb.is_err() {
                        // CLI died abruptly — clear active review bar cleanly.
                        if let Ok(mut reg) = ipc.reviews.lock()
                            && reg.by_file.get(&file_id).map(String::as_str) == Some(&req.id)
                        {
                            reg.by_file.remove(&file_id);
                            reg.by_request.remove(&req.id);
                        }
                        if let Ok(db) = state.db.lock() {
                            let _ = db.set_file_review_state(file_id, ReviewState::None);
                        }
                        let _ =
                            app.emit("review-cleared", serde_json::json!({ "fileId": file_id }));
                        let _ = app.emit("inbox-updated", ());
                        return;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn write_error(stream: &UnixStream, id: &str, msg: &str, code: i32) -> std::io::Result<()> {
        write_event(
            stream,
            &IpcEvent {
                protocol: IPC_PROTOCOL_VERSION,
                id: id.to_string(),
                event: "error".to_string(),
                file_id: None,
                ok: Some(false),
                error: Some(msg.to_string()),
                error_code: Some(code),
                payload: None,
            },
        )
    }

    fn write_event(mut stream: &UnixStream, evt: &IpcEvent) -> std::io::Result<()> {
        let bytes = encode_ndjson_line(evt)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        stream.write_all(&bytes)?;
        stream.flush()
    }

    fn ensure_owner_dir(dir: &Path) -> Result<(), String> {
        if let Ok(meta) = fs::symlink_metadata(dir) {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err("IPC directory is a symlink or non-directory.".to_string());
            }
            if meta.uid() != current_uid() {
                return Err("IPC directory is owned by another user.".to_string());
            }
        } else {
            fs::create_dir_all(dir)
                .map_err(|err| format!("Could not create IPC directory: {err}"))?;
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|err| format!("Could not secure IPC directory permissions: {err}"))?;
        Ok(())
    }

    fn prepare_stale_socket(sock_path: &Path) -> Result<(), String> {
        let Ok(meta) = fs::symlink_metadata(sock_path) else {
            return Ok(());
        };
        if meta.file_type().is_symlink() || (meta.mode() & 0o170000) != 0o140000 {
            return Err("IPC socket path exists and is not a socket.".to_string());
        }
        if meta.uid() != current_uid() {
            return Err("IPC socket is owned by another user.".to_string());
        }
        match UnixStream::connect(sock_path) {
            Ok(_) => Err("Another Unskim instance is already listening on IPC socket.".to_string()),
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) =>
            {
                fs::remove_file(sock_path)
                    .map_err(|e| format!("Could not remove stale socket: {e}"))
            }
            Err(err) => Err(format!("Could not verify existing IPC socket: {err}")),
        }
    }

    fn write_secret_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err("Refusing to overwrite symlinked IPC file.".to_string());
            }
            let _ = fs::remove_file(path);
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|err| format!("Could not create IPC file: {err}"))?;
        f.write_all(bytes)
            .map_err(|err| format!("Could not write IPC file: {err}"))?;
        f.sync_all().ok();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).ok();
        Ok(())
    }

    fn generate_hex_token() -> Result<String, String> {
        let mut buf = [0u8; 32];
        let mut f = File::open("/dev/urandom")
            .map_err(|err| format!("Could not open /dev/urandom: {err}"))?;
        f.read_exact(&mut buf)
            .map_err(|err| format!("Could not read random IPC token: {err}"))?;
        Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
    }

    fn current_uid() -> u32 {
        unsafe { getuid() }
    }

    fn verify_peer_uid(stream: &UnixStream) -> bool {
        let mut euid: u32 = 0;
        let mut egid: u32 = 0;
        let rc = unsafe { getpeereid(stream.as_raw_fd(), &mut euid, &mut egid) };
        rc == 0 && euid == current_uid()
    }

    fn now_unix() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }

    unsafe extern "C" {
        fn getuid() -> u32;
        fn getpeereid(socket: i32, euid: *mut u32, egid: *mut u32) -> i32;
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct ScratchDir(PathBuf);
        impl ScratchDir {
            fn new(tag: &str) -> Self {
                let p = std::env::temp_dir().join(format!(
                    "md-ipc-test-{}-{}-{tag}",
                    std::process::id(),
                    now_unix()
                ));
                let _ = fs::remove_dir_all(&p);
                fs::create_dir_all(&p).unwrap();
                Self(p)
            }
            fn path(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for ScratchDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn secret_file_and_dir_enforce_owner_only_perms_and_reject_symlinks() {
            let dir = ScratchDir::new("perms");
            let ipc = dir.path().join("ipc");
            ensure_owner_dir(&ipc).unwrap();
            assert_eq!(fs::symlink_metadata(&ipc).unwrap().mode() & 0o777, 0o700);

            let tok = ipc.join("unskim.token");
            write_secret_file(&tok, b"deadbeef\n").unwrap();
            assert_eq!(fs::symlink_metadata(&tok).unwrap().mode() & 0o777, 0o600);

            let link = ipc.join("evil.sock");
            std::os::unix::fs::symlink(dir.path().join("target"), &link).unwrap();
            assert!(prepare_stale_socket(&link).is_err());

            let link_tok = ipc.join("evil.token");
            std::os::unix::fs::symlink(dir.path().join("target"), &link_tok).unwrap();
            assert!(write_secret_file(&link_tok, b"x").is_err());
        }

        #[test]
        fn token_is_64_lowercase_hex_chars() {
            let t1 = generate_hex_token().unwrap();
            let t2 = generate_hex_token().unwrap();
            assert_eq!(t1.len(), 64);
            assert!(t1.bytes().all(|b| b.is_ascii_hexdigit()));
            assert_ne!(t1, t2);
        }
    }
}

#[cfg(unix)]
pub use unix::{ActiveReviewInfo, IpcServerState, start, submit_decision};

#[cfg(not(unix))]
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveReviewInfo {
    pub request_id: String,
    pub agent: Option<String>,
    pub prompt_summary: Option<String>,
    pub requested_at: i64,
}
