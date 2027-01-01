mod compare;
mod context_menu;
mod import_queue;
mod ipc_server;
mod pdf_export;
mod platform;
mod window_blur;

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use compare::{
    ComparePayload, RestoreResult, SaveFileResponse, build_compare_payload, consume_if_self_write,
    write_and_sync_file,
};
use import_queue::{
    DiscoverProjectsResponse, ImportItemOutcome, ImportQueueState, discover_parent_candidates,
    spawn_import_worker,
};
use md_core::history::{HistoryStatus, HistoryStore, VersionMeta, VersionSource};
use md_core::ipc_proto::ReviewDecision;
use md_core::links::{ExternalUrlInfo, validate_external_url, validate_external_url_info};
use md_core::writer::{EditableSource, LineEnding, load_editable_source, reconstruct_bytes};
use md_core::{
    AppSettings, CommentRow, CommentStatus, DEFAULT_DEBOUNCE, Database, DocumentDiff, FileId,
    FileRegistry, FileRow, MAX_RENDER_BYTES, ProjectFsEvent, ProjectSummary, ProjectWatcher,
    ProvenanceRecord, RealityReport, ReloadResult, RenderedDocument, SearchHit, SectionDiffReport,
    SingleFileWatcher, SymbolIndex, TriageLevel, apply_hunk_revert, blake3_hex,
    check_document_reality, check_folder_conflict, classify_document, collect_scan_entries,
    compute_diff, compute_directory_stacks, compute_repo_stamp, compute_section_diff, diff_stats,
    find_quote_anchor, folder_display_name, format_comments_for_agent, infer_provenance_for_file,
    is_markdown_path, open_contained_regular_file, read_file_bytes_contained,
    render_document_bytes, scan_single_file,
};
use platform::{
    HostPlatform, PlatformAppearance, PlatformIpcTransport, PlatformPdfExporter, PlatformReveal,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{
    AboutMetadata, HELP_SUBMENU_ID, Menu, MenuItem, PredefinedMenuItem, Submenu, WINDOW_SUBMENU_ID,
};
use tauri::{AppHandle, DragDropEvent, Emitter, LogicalSize, Manager, WindowEvent};
use tauri_plugin_dialog::DialogExt;

const MAX_PENDING_ITEMS: usize = 100;
const MAX_SESSION_BASELINES: usize = 8;
const MAX_COMMENT_TEXT_BYTES: usize = 16 * 1024;
const MAX_OPEN_PANES: usize = 15;
const OPEN_PANES_SETTING_KEY: &str = "open_panes_v1";

#[derive(Default)]
struct ScanCoord {
    scanning: HashSet<i64>,
    buffered: HashMap<i64, Vec<PathBuf>>,
}

#[derive(Default)]
struct BaselineCache {
    order: VecDeque<i64>,
    entries: HashMap<i64, Vec<u8>>,
}

impl BaselineCache {
    fn get(&self, file_id: i64) -> Option<Vec<u8>> {
        self.entries.get(&file_id).cloned()
    }

    fn insert(&mut self, file_id: i64, bytes: Vec<u8>) {
        self.order.retain(|&id| id != file_id);
        self.order.push_back(file_id);
        self.entries.insert(file_id, bytes);
        while self.order.len() > MAX_SESSION_BASELINES {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            }
        }
    }

    fn remove(&mut self, file_id: i64) {
        self.order.retain(|&id| id != file_id);
        self.entries.remove(&file_id);
    }

    fn remove_many(&mut self, file_ids: &[i64]) {
        if file_ids.is_empty() {
            return;
        }
        let drop_set: HashSet<i64> = file_ids.iter().copied().collect();
        self.order.retain(|id| !drop_set.contains(id));
        self.entries.retain(|id, _| !drop_set.contains(id));
    }
}

type SymbolIndexCache = Arc<Mutex<HashMap<i64, (String, Arc<SymbolIndex>)>>>;

struct AppState {
    // Watchers are declared before `db` so they stop before DB teardown.
    single_watcher: Mutex<Option<SingleFileWatcher>>,
    project_watcher: Mutex<Option<ProjectWatcher>>,
    db: Arc<Mutex<Database>>,
    history: Mutex<Option<HistoryStore>>,
    history_error: Mutex<Option<String>>,
    last_app_written_hash: Mutex<HashMap<PathBuf, String>>,
    registry: Mutex<FileRegistry>,
    pending_opens: Mutex<Vec<u64>>,
    pending_errors: Mutex<Vec<String>>,
    frontend_ready: AtomicBool,
    active_session_file: Mutex<Option<FileId>>,
    active_indexed_file: Mutex<Option<i64>>,
    scan_coord: Mutex<ScanCoord>,
    import_queue: Arc<Mutex<ImportQueueState>>,
    import_cancel: Arc<AtomicBool>,
    /// Last-read snapshot bytes for recent viewing sessions so `d` toggle and live reload
    /// keep diffing against the version the user actually last read.
    session_baselines: Mutex<BaselineCache>,
    /// Lazy per-project symbol index cached alongside its `repo_stamp`.
    symbol_indexes: SymbolIndexCache,
    /// Per-file generation counter so stale Reality Check jobs discard outdated results.
    reality_gen: Arc<Mutex<HashMap<i64, u64>>>,
    /// Authenticated local Unix domain socket IPC server (`unskim` CLI companion).
    #[cfg(unix)]
    ipc_server: Mutex<Option<Arc<ipc_server::IpcServerState>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingStartup {
    file_ids: Vec<u64>,
    errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileEventPayload {
    file_id: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct IndexedFileChangedPayload {
    file_id: i64,
    missing: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenPanesState {
    #[serde(default)]
    pub file_ids: Vec<i64>,
    #[serde(default)]
    pub focused_file_id: Option<i64>,
    #[serde(default)]
    pub minimized_file_ids: Vec<i64>,
}

fn sanitize_open_panes(raw: OpenPanesState, valid_ids: &HashSet<i64>) -> OpenPanesState {
    let mut seen = HashSet::new();
    let mut file_ids = Vec::with_capacity(raw.file_ids.len().min(MAX_OPEN_PANES));
    for id in raw.file_ids {
        if file_ids.len() >= MAX_OPEN_PANES {
            break;
        }
        if valid_ids.contains(&id) && seen.insert(id) {
            file_ids.push(id);
        }
    }

    let focused_file_id = raw
        .focused_file_id
        .filter(|id| seen.contains(id))
        .or_else(|| file_ids.first().copied());

    let mut seen_min = HashSet::new();
    let mut minimized_file_ids = Vec::new();
    for id in raw.minimized_file_ids {
        if seen.contains(&id) && seen_min.insert(id) {
            minimized_file_ids.push(id);
        }
    }

    OpenPanesState {
        file_ids,
        focused_file_id,
        minimized_file_ids,
    }
}

fn build_diff_with_notices(
    previous: Option<&[u8]>,
    current: Option<&[u8]>,
    history_enabled: bool,
    file_size_bytes: u64,
) -> Option<DocumentDiff> {
    if file_size_bytes > md_core::MAX_RENDER_BYTES as u64 {
        return Some(DocumentDiff::notice_only(
            "File is too large to diff (over 2 MB).",
        ));
    }
    let old_bytes = previous?;
    let Some(new_bytes) = current else {
        return Some(DocumentDiff::notice_only(
            "File is too large to diff (over 2 MB).",
        ));
    };
    if old_bytes == new_bytes {
        return None;
    }
    let mut diff = match compute_diff(old_bytes, new_bytes) {
        Some(d) => d,
        None => {
            return Some(DocumentDiff::notice_only(
                "File is too large to diff (over 2 MB).",
            ));
        }
    };
    if diff.hunk_count == 0 && diff.notice.is_none() {
        diff.whitespace_only = true;
        diff.notice = Some("Only spacing or line endings changed".to_string());
    }
    if !history_enabled {
        let suffix = "Version history is off.";
        diff.notice = Some(match diff.notice.take() {
            Some(existing) => format!("{existing} · {suffix}"),
            None => suffix.to_string(),
        });
    }
    Some(diff)
}

fn apply_open_read_state(
    db: &Database,
    file_id: i64,
    previous: Option<&[u8]>,
    current_bytes: Option<&[u8]>,
    computed_diff: Option<&DocumentDiff>,
    should_mark_read: bool,
    has_unreviewed_hash_change: bool,
) -> Result<(), String> {
    match (previous, computed_diff) {
        (None, _) => {
            if should_mark_read && !has_unreviewed_hash_change {
                // Brand-new file: mark read and save the first snapshot (no diff).
                db.mark_read_with_snapshot(file_id, current_bytes)
                    .map_err(|err| format!("Could not mark file read: {err}"))?;
                if current_bytes.is_none() {
                    let _ = db.clear_snapshot(file_id);
                }
            }
        }
        (Some(_), Some(d)) => {
            // Changed file: keep old snapshot and changed status until Mark reviewed.
            let _ = db.set_file_diff_counts(file_id, d.added_lines, d.removed_lines);
        }
        (Some(_), None) => {
            // Only mark read when bytes are actually unchanged (never clear changed >2MB files).
            if should_mark_read && current_bytes.is_some() && !has_unreviewed_hash_change {
                db.mark_read_with_snapshot(file_id, None)
                    .map_err(|err| format!("Could not mark file read: {err}"))?;
            }
        }
    }
    Ok(())
}

fn mark_pane_visible_read_in_db(
    db: &Database,
    file_id: i64,
    current_bytes: Option<&[u8]>,
) -> Result<bool, String> {
    let previous = db
        .get_snapshot(file_id)
        .map_err(|err| format!("Could not read previous snapshot: {err}"))?;
    match (previous.as_deref(), current_bytes) {
        (None, _) => {
            db.mark_read_with_snapshot(file_id, current_bytes)
                .map_err(|err| format!("Could not mark file read: {err}"))?;
            if current_bytes.is_none() {
                let _ = db.clear_snapshot(file_id);
            }
            Ok(true)
        }
        (Some(old_bytes), Some(cur_bytes)) if old_bytes == cur_bytes => {
            db.mark_read_with_snapshot(file_id, None)
                .map_err(|err| format!("Could not mark file read: {err}"))?;
            Ok(true)
        }
        (Some(_), _) => Ok(false),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexedOpenResult {
    indexed_file_id: i64,
    document: RenderedDocument,
    diff: Option<DocumentDiff>,
    disk_hash: Option<String>,
    provenance: Vec<ProvenanceRecord>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexedReloadResult {
    status: &'static str,
    document: Option<RenderedDocument>,
    diff: Option<DocumentDiff>,
    disk_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LastFileMeta {
    file_id: i64,
    project_name: String,
    rel_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CopiedFeedback {
    count: usize,
    text: String,
}

const DEMO_DIR_NAME: &str = "sample-demo";
const DEMO_FILE_NAME: &str = "plan.md";
const DEMO_V1: &str = "# Plan: add login\n\n- add a users table\n- store hashed passwords\n- issue short-lived session tokens\n";
const DEMO_V2: &str = "# Plan: add login\n\n- add a users table\n- store argon2id password hashes\n- issue short-lived session tokens\n- rotate refresh tokens on wake\n- also drop the old users table\n";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DemoState {
    exists: bool,
    edited: bool,
    project_id: Option<i64>,
    file_id: Option<i64>,
}

fn demo_dir_path(app: &AppHandle) -> Result<PathBuf, String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Could not locate app data folder: {err}"))?;
    Ok(data_dir.join(DEMO_DIR_NAME))
}

fn inspect_demo_state(app: &AppHandle) -> DemoState {
    let Ok(dir) = demo_dir_path(app) else {
        return DemoState {
            exists: false,
            edited: false,
            project_id: None,
            file_id: None,
        };
    };
    let file_path = dir.join(DEMO_FILE_NAME);
    if !file_path.is_file() {
        return DemoState {
            exists: false,
            edited: false,
            project_id: None,
            file_id: None,
        };
    }
    let edited = std::fs::read_to_string(&file_path)
        .map(|text| text.contains("argon2id"))
        .unwrap_or(false);
    let canon_dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    let canon_file = std::fs::canonicalize(&file_path).unwrap_or(file_path);

    let (project_id, file_id) = app
        .state::<AppState>()
        .db
        .lock()
        .ok()
        .map(|db| {
            let pid = db
                .list_project_records()
                .ok()
                .and_then(|list| list.into_iter().find(|p| p.root == canon_dir).map(|p| p.id));
            let fid = pid.and_then(|id| db.find_file_id_by_path(id, &canon_file).ok().flatten());
            (pid, fid)
        })
        .unwrap_or((None, None));

    DemoState {
        exists: true,
        edited,
        project_id,
        file_id,
    }
}

#[tauri::command]
async fn get_demo_state(app: AppHandle) -> Result<DemoState, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(inspect_demo_state(&app)))
        .await
        .map_err(|err| format!("Could not check demo state: {err}"))?
}

#[tauri::command]
async fn try_demo(app: AppHandle) -> Result<DemoState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = demo_dir_path(&app)?;
        let file_path = dir.join(DEMO_FILE_NAME);
        let state = app.state::<AppState>();

        if !file_path.is_file() {
            // First click: create isolated sample project inside app data dir (never user folders).
            std::fs::create_dir_all(&dir)
                .map_err(|err| format!("Could not create demo folder: {err}"))?;
            std::fs::write(&file_path, DEMO_V1)
                .map_err(|err| format!("Could not write demo file: {err}"))?;

            let summary = add_folder_inner(&app, &dir)?;
            let canon_file = std::fs::canonicalize(&file_path).unwrap_or(file_path.clone());
            let existing = HashMap::new();
            let entries = collect_scan_entries(&dir, &existing)
                .map_err(|err| format!("Could not index demo file: {err}"))?;
            let fid = {
                let mut db = state
                    .db
                    .lock()
                    .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
                let _ = db.apply_scan_batch_with_existing(
                    summary.id, &existing, &entries, true, true, true,
                );
                let fid = db
                    .find_file_id_by_path(summary.id, &canon_file)
                    .ok()
                    .flatten();
                if let Some(id) = fid {
                    let _ = db.mark_read_with_snapshot(id, Some(DEMO_V1.as_bytes()));
                }
                fid
            };
            if let Some(id) = fid
                && let Ok(mut baselines) = state.session_baselines.lock()
            {
                baselines.insert(id, DEMO_V1.as_bytes().to_vec());
            }
        } else {
            // Second click: edit the sample file inside app data dir so diff lights up.
            std::fs::write(&file_path, DEMO_V2)
                .map_err(|err| format!("Could not update demo file: {err}"))?;

            let canon_dir = std::fs::canonicalize(&dir).unwrap_or(dir.clone());
            let canon_file = std::fs::canonicalize(&file_path).unwrap_or(file_path.clone());
            let project_id = {
                let db = state
                    .db
                    .lock()
                    .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
                db.list_project_records()
                    .ok()
                    .and_then(|list| list.into_iter().find(|p| p.root == canon_dir).map(|p| p.id))
            };
            let pid = match project_id {
                Some(id) => id,
                None => add_folder_inner(&app, &dir)?.id,
            };
            let existing = state
                .db
                .lock()
                .ok()
                .and_then(|db| db.find_existing_file_meta(pid, &canon_file).ok().flatten());
            if let Ok(Some(entry)) = scan_single_file(&canon_dir, &canon_file, existing.as_ref()) {
                let (added, removed) = diff_stats(DEMO_V1.as_bytes(), DEMO_V2.as_bytes());
                if let Ok(db) = state.db.lock()
                    && let Ok((fid, _)) = db.upsert_watched_file(pid, &entry, false)
                {
                    let _ = db.set_file_diff_counts(fid, added, removed);
                    let _ = db.upsert_search_doc(fid, &entry.file_name, &entry.rel_path, DEMO_V2);
                }
            }
        }

        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(inspect_demo_state(&app))
    })
    .await
    .map_err(|err| format!("Could not run demo: {err}"))?
}

#[tauri::command]
async fn remove_demo(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = demo_dir_path(&app)?;
        let canon_dir = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        let state = app.state::<AppState>();

        let project_id = state.db.lock().ok().and_then(|db| {
            db.list_project_records()
                .ok()
                .and_then(|list| list.into_iter().find(|p| p.root == canon_dir).map(|p| p.id))
        });

        if let Some(pid) = project_id {
            if let Ok(mut guard) = state.project_watcher.lock()
                && let Some(watcher) = guard.as_mut()
            {
                watcher.remove_root(pid);
            }
            let removed_ids = state
                .db
                .lock()
                .ok()
                .map(|db| {
                    let ids = db.list_file_ids_for_project(pid).unwrap_or_default();
                    let _ = db.remove_project(pid);
                    ids
                })
                .unwrap_or_default();
            if let Ok(mut baselines) = state.session_baselines.lock() {
                baselines.remove_many(&removed_ids);
            }
        }

        // Only ever delete app_data_dir()/sample-demo.
        if dir.is_dir() && dir.file_name().and_then(|n| n.to_str()) == Some(DEMO_DIR_NAME) {
            let _ = std::fs::remove_dir_all(&dir);
        }

        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not remove demo: {err}"))?
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileHistoryPayload {
    versions: Vec<VersionMeta>,
    file_missing: bool,
    history_healthy: bool,
    history_enabled: bool,
    error_message: Option<String>,
    likely_renamed: bool,
}

fn current_history_status(state: &AppState) -> HistoryStatus {
    let err_msg = state.history_error.lock().ok().and_then(|g| g.clone());
    let Ok(guard) = state.history.lock() else {
        return HistoryStatus {
            enabled: false,
            healthy: false,
            error_message: Some("History lock failed. Restart the app.".to_string()),
            total_versions: 0,
            total_bytes: 0,
        };
    };
    match guard.as_ref() {
        Some(store) => match store.status() {
            Ok(s) => s,
            Err(err) => HistoryStatus {
                enabled: store.is_enabled().unwrap_or(false),
                healthy: false,
                error_message: Some(format!("History database error: {err}")),
                total_versions: 0,
                total_bytes: 0,
            },
        },
        None => HistoryStatus {
            enabled: false,
            healthy: false,
            error_message: err_msg.or_else(|| {
                Some("History database unavailable. Files still open normally.".to_string())
            }),
            total_versions: 0,
            total_bytes: 0,
        },
    }
}

fn spawn_history_backfill(app: AppHandle) {
    thread::Builder::new()
        .name("history-baseline-backfill".to_string())
        .spawn(move || {
            let state = app.state::<AppState>();
            let targets = state
                .db
                .lock()
                .ok()
                .and_then(|db| db.list_all_indexed_targets().ok())
                .unwrap_or_default();
            for (target, is_clean) in targets {
                let needs = state
                    .history
                    .lock()
                    .ok()
                    .and_then(|g| {
                        let store = g.as_ref()?;
                        if !store.is_enabled().unwrap_or(false) {
                            return Some(false);
                        }
                        Some(
                            !store
                                .has_versions_for_file(&target.canonical_path)
                                .unwrap_or(true),
                        )
                    })
                    .unwrap_or(false);
                if !needs {
                    continue;
                }
                if let Some(bytes) =
                    read_contained_bytes_for_diff(&target.canonical_path, &target.project_root)
                    && let Ok(mut g) = state.history.lock()
                    && let Some(store) = g.as_mut()
                {
                    let _ =
                        store.record_baseline_if_missing(&target.canonical_path, &bytes, is_clean);
                }
            }
        })
        .ok();
}

#[tauri::command]
async fn get_file_source(app: AppHandle, file_id: i64) -> Result<EditableSource, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };
        load_editable_source(&target.canonical_path, Some(&target.project_root))
            .map_err(|err| format!("Could not load file source: {err}"))
    })
    .await
    .map_err(|err| format!("Could not load file source: {err}"))?
}

#[tauri::command]
async fn render_preview_markdown(content: String) -> Result<RenderedDocument, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = content.as_bytes();
        let len = bytes.len() as u64;
        Ok(render_document_bytes(
            0,
            "preview.md".to_string(),
            bytes,
            len,
            false,
        ))
    })
    .await
    .map_err(|err| format!("Could not render preview: {err}"))?
}

#[tauri::command]
async fn save_file(
    app: AppHandle,
    file_id: i64,
    content: String,
    expected_hash: String,
    line_ending: LineEnding,
    trailing_newline: bool,
) -> Result<SaveFileResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };

        let bytes = reconstruct_bytes(&content, line_ending, trailing_newline);
        let (resp, updated_baseline) = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let mut hist_guard = state
                .history
                .lock()
                .map_err(|_| "History lock failed. Restart the app.".to_string())?;
            let mut self_writes = state
                .last_app_written_hash
                .lock()
                .map_err(|_| "Internal lock failed. Restart the app.".to_string())?;
            write_and_sync_file(
                &db,
                hist_guard.as_mut(),
                &mut self_writes,
                file_id,
                target.project_id,
                &target.project_root,
                &target.canonical_path,
                &bytes,
                Some(&expected_hash),
                false,
            )
            .map_err(|err| format!("Could not save file: {err}"))?
        };

        if let Some(baseline) = updated_baseline
            && let Ok(mut baselines) = state.session_baselines.lock()
        {
            baselines.insert(file_id, baseline);
        }

        if matches!(resp, SaveFileResponse::Saved { .. }) {
            let _ = app.emit("inbox-updated", ());
            sync_dock_badge(&app);
        }
        Ok(resp)
    })
    .await
    .map_err(|err| format!("Could not save file: {err}"))?
}

#[tauri::command]
async fn get_history_status(app: AppHandle) -> Result<HistoryStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(current_history_status(&app.state::<AppState>()))
    })
    .await
    .map_err(|err| format!("Could not check history status: {err}"))?
}

#[tauri::command]
async fn set_history_enabled(app: AppHandle, enabled: bool) -> Result<HistoryStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let was_enabled = {
            let state = app.state::<AppState>();
            let mut guard = state
                .history
                .lock()
                .map_err(|_| "History lock failed. Restart the app.".to_string())?;
            let store = guard.as_mut().ok_or_else(|| {
                "History database is unavailable. Restart the app or inspect app data.".to_string()
            })?;
            let prev = store.is_enabled().unwrap_or(false);
            store
                .set_enabled(enabled)
                .map_err(|err| format!("Could not update history setting: {err}"))?;
            prev
        };

        if !was_enabled && enabled {
            // Change #4: backfill baselines for indexed files with no versions yet.
            let app_for_backfill = app.clone();
            spawn_history_backfill(app_for_backfill);
        }
        Ok(current_history_status(&app.state::<AppState>()))
    })
    .await
    .map_err(|err| format!("Could not update history setting: {err}"))?
}

#[tauri::command]
async fn list_file_versions(app: AppHandle, file_id: i64) -> Result<FileHistoryPayload, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };

        let (file_missing, disk_hash) = match read_file_bytes_contained(
            &target.canonical_path,
            Some(&target.project_root),
            true,
            MAX_RENDER_BYTES as u64,
        ) {
            Ok(Some((_, bytes))) => (false, Some(blake3_hex(&bytes))),
            Ok(None) => (false, None),
            Err(md_core::CoreError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                (true, None)
            }
            Err(_) => (true, None),
        };

        let status = current_history_status(&state);
        if !status.healthy {
            return Ok(FileHistoryPayload {
                versions: Vec::new(),
                file_missing,
                history_healthy: false,
                history_enabled: status.enabled,
                error_message: status.error_message,
                likely_renamed: false,
            });
        }

        let (mut versions, likely_renamed) = {
            let guard = state
                .history
                .lock()
                .map_err(|_| "History lock failed. Restart the app.".to_string())?;
            let Some(store) = guard.as_ref() else {
                return Ok(FileHistoryPayload {
                    versions: Vec::new(),
                    file_missing,
                    history_healthy: false,
                    history_enabled: false,
                    error_message: status.error_message,
                    likely_renamed: false,
                });
            };
            let list = store
                .list_versions(&target.canonical_path)
                .map_err(|err| format!("Could not read versions: {err}"))?;
            let renamed = if list.len() == 1 {
                store
                    .has_any_version_with_hash(&list[0].hash, &target.canonical_path)
                    .unwrap_or(false)
            } else {
                false
            };
            (list, renamed)
        };

        // Reconcile is_current accurately against live disk hash.
        if let Some(ref current_disk) = disk_hash {
            let mut matched = false;
            for v in versions.iter_mut().rev() {
                if !matched && &v.hash == current_disk {
                    v.is_current = true;
                    matched = true;
                } else {
                    v.is_current = false;
                }
            }
        } else if file_missing {
            for v in &mut versions {
                v.is_current = false;
            }
        }

        Ok(FileHistoryPayload {
            versions,
            file_missing,
            history_healthy: true,
            history_enabled: status.enabled,
            error_message: None,
            likely_renamed,
        })
    })
    .await
    .map_err(|err| format!("Could not load version history: {err}"))?
}

#[tauri::command]
async fn delete_file_history(app: AppHandle, file_id: i64) -> Result<HistoryStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };
        let mut guard = state
            .history
            .lock()
            .map_err(|_| "History lock failed. Restart the app.".to_string())?;
        if let Some(store) = guard.as_mut() {
            store
                .delete_file_history(&target.canonical_path)
                .map_err(|err| format!("Could not delete file history: {err}"))?;
        }
        drop(guard);
        Ok(current_history_status(&state))
    })
    .await
    .map_err(|err| format!("Could not delete file history: {err}"))?
}

#[tauri::command]
async fn delete_all_history(app: AppHandle) -> Result<HistoryStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state
            .history
            .lock()
            .map_err(|_| "History lock failed. Restart the app.".to_string())?;
        if let Some(store) = guard.as_mut() {
            store
                .delete_all_history()
                .map_err(|err| format!("Could not delete all history: {err}"))?;
        }
        drop(guard);
        Ok(current_history_status(&state))
    })
    .await
    .map_err(|err| format!("Could not delete all history: {err}"))?
}

#[tauri::command]
async fn get_version_content(
    app: AppHandle,
    file_id: i64,
    version_id: i64,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };
        let guard = state
            .history
            .lock()
            .map_err(|_| "History lock failed. Restart the app.".to_string())?;
        let store = guard
            .as_ref()
            .ok_or_else(|| "History database is unavailable.".to_string())?;
        let bytes = store
            .get_version_bytes(&target.canonical_path, version_id)
            .map_err(|err| format!("Could not read version: {err}"))?
            .ok_or_else(|| "Version not found for this file.".to_string())?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
    .await
    .map_err(|err| format!("Could not read version: {err}"))?
}

#[tauri::command]
async fn get_compare_cards(
    app: AppHandle,
    file_id: i64,
    version_ids: Vec<i64>,
    chunk_offset: Option<usize>,
    chunk_limit: Option<usize>,
) -> Result<ComparePayload, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };
        let file_name = target
            .canonical_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document.md".to_string());
        let guard = state
            .history
            .lock()
            .map_err(|_| "History lock failed. Restart the app.".to_string())?;
        let store = guard
            .as_ref()
            .ok_or_else(|| "History database is unavailable.".to_string())?;
        build_compare_payload(
            store,
            compare::ComparePayloadRequest {
                file_id,
                file_name,
                canonical_path: &target.canonical_path,
                project_root: &target.project_root,
                version_ids: &version_ids,
                chunk_offset: chunk_offset.unwrap_or(0),
                chunk_limit: chunk_limit.unwrap_or(400),
            },
        )
        .map_err(|err| format!("Could not build comparison: {err}"))
    })
    .await
    .map_err(|err| format!("Could not build comparison: {err}"))?
}

#[tauri::command]
async fn restore_version(
    app: AppHandle,
    file_id: i64,
    version_id: i64,
    expected_hash: Option<String>,
    confirm_recreate: Option<bool>,
) -> Result<RestoreResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };

        let exists = std::fs::symlink_metadata(&target.canonical_path).is_ok();
        let allow_create = confirm_recreate.unwrap_or(false);
        if !exists && !allow_create {
            return Ok(RestoreResult::NeedsConfirmRecreate);
        }

        let version_bytes = {
            let guard = state
                .history
                .lock()
                .map_err(|_| "History lock failed. Restart the app.".to_string())?;
            let store = guard
                .as_ref()
                .ok_or_else(|| "History database is unavailable.".to_string())?;
            store
                .get_version_bytes(&target.canonical_path, version_id)
                .map_err(|err| format!("Could not read version: {err}"))?
                .ok_or_else(|| "Version not found for this file.".to_string())?
        };

        let (resp, updated_baseline) = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let mut hist_guard = state
                .history
                .lock()
                .map_err(|_| "History lock failed. Restart the app.".to_string())?;
            let mut self_writes = state
                .last_app_written_hash
                .lock()
                .map_err(|_| "Internal lock failed. Restart the app.".to_string())?;
            write_and_sync_file(
                &db,
                hist_guard.as_mut(),
                &mut self_writes,
                file_id,
                target.project_id,
                &target.project_root,
                &target.canonical_path,
                &version_bytes,
                if exists {
                    expected_hash.as_deref()
                } else {
                    None
                },
                allow_create,
            )
            .map_err(|err| format!("Could not restore version: {err}"))?
        };

        if let Some(baseline) = updated_baseline
            && let Ok(mut baselines) = state.session_baselines.lock()
        {
            baselines.insert(file_id, baseline);
        }

        let result = match resp {
            SaveFileResponse::Saved {
                new_hash,
                byte_len,
                backup_stored,
            } => {
                let _ = app.emit("inbox-updated", ());
                sync_dock_badge(&app);
                RestoreResult::Restored {
                    new_hash,
                    byte_len,
                    backup_stored,
                }
            }
            SaveFileResponse::Conflict {
                disk_hash,
                disk_content,
            } => RestoreResult::Conflict {
                disk_hash,
                disk_content,
            },
        };
        Ok(result)
    })
    .await
    .map_err(|err| format!("Could not restore version: {err}"))?
}

#[tauri::command]
fn set_app_icon_theme(app: AppHandle, dark: bool) -> Result<(), String> {
    app.run_on_main_thread(move || {
        window_blur::set_app_icon_theme(dark);
    })
    .map_err(|err| format!("Could not update app icon: {err}"))
}

#[tauri::command]
fn get_appearance_capabilities() -> window_blur::AppearanceCapabilities {
    HostPlatform.capabilities()
}

#[tauri::command]
fn toggle_window_zoom(window: tauri::WebviewWindow) {
    window_blur::toggle_window_zoom(&window);
}

#[tauri::command]
async fn set_window_appearance(
    app: AppHandle,
    translucent: bool,
    blur_radius: u32,
    force_reclip: Option<bool>,
) -> Result<window_blur::AppearanceCapabilities, String> {
    let reclip = force_reclip.unwrap_or(false);
    let (tx, rx) = mpsc::channel();
    let app_for_main = app.clone();
    app.run_on_main_thread(move || {
        let caps = if let Some(window) = app_for_main.get_webview_window("main") {
            window_blur::apply_window_blur(&window, translucent, blur_radius, reclip)
        } else {
            window_blur::get_capabilities()
        };
        let _ = tx.send(caps);
    })
    .map_err(|err| format!("Could not update window appearance: {err}"))?;
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|err| format!("Could not update window appearance: {err}"))?
        .map_err(|_| "Could not read window appearance status.".to_string())
}

#[tauri::command]
fn is_dev_mode() -> bool {
    cfg!(debug_assertions)
}

#[tauri::command]
fn has_claude_plans_folder(app: AppHandle) -> bool {
    claude_plans_path(&app).map(|p| p.is_dir()).unwrap_or(false)
}

#[tauri::command]
fn take_pending_opens(app: AppHandle) -> PendingStartup {
    let state = app.state::<AppState>();
    state.frontend_ready.store(true, Ordering::SeqCst);
    let file_ids = state
        .pending_opens
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default();
    let errors = state
        .pending_errors
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default();
    PendingStartup { file_ids, errors }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TimelineVersion {
    id: i64,
    prev_version_id: Option<i64>,
    version_number: usize,
    created_at: i64,
    source: VersionSource,
    added_lines: usize,
    removed_lines: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TimelineEntry {
    file_id: i64,
    project_id: i64,
    project_name: String,
    rel_path: String,
    file_name: String,
    modified_at: i64,
    status: md_core::FileStatus,
    diff_added: usize,
    diff_removed: usize,
    change_count: usize,
    versions: Vec<TimelineVersion>,
}

#[tauri::command]
async fn list_changes_timeline(app: AppHandle) -> Result<Vec<TimelineEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let rows = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.list_inbox()
                .map_err(|err| format!("Could not load inbox timeline: {err}"))?
        };
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let target_path = state
                .db
                .lock()
                .ok()
                .and_then(|db| db.get_file_target(row.id).ok().flatten())
                .map(|t| t.canonical_path);

            let mut chrono_versions = target_path
                .and_then(|p| {
                    state
                        .history
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref()?.list_versions(&p).ok())
                })
                .unwrap_or_default();
            chrono_versions.sort_by_key(|v| (v.version_number, v.created_at, v.id));

            let reviewed_idx = chrono_versions.iter().rposition(|v| v.pinned_reviewed);
            let start_idx = match reviewed_idx {
                Some(idx) => idx + 1,
                None => usize::from(chrono_versions.len() > 1),
            };

            let mut versions = Vec::new();
            if start_idx < chrono_versions.len() {
                for i in (start_idx..chrono_versions.len()).rev() {
                    let v = &chrono_versions[i];
                    let prev_version_id = if i > 0 {
                        Some(chrono_versions[i - 1].id)
                    } else {
                        None
                    };
                    versions.push(TimelineVersion {
                        id: v.id,
                        prev_version_id,
                        version_number: v.version_number,
                        created_at: v.created_at,
                        source: v.source,
                        added_lines: v.added_lines,
                        removed_lines: v.removed_lines,
                    });
                }
            }

            let change_count = versions.len().max(1);
            out.push(TimelineEntry {
                file_id: row.id,
                project_id: row.project_id,
                project_name: row.project_name,
                rel_path: row.rel_path,
                file_name: row.file_name,
                modified_at: row.modified_at,
                status: row.status,
                diff_added: row.diff_added,
                diff_removed: row.diff_removed,
                change_count,
                versions,
            });
        }
        Ok(out)
    })
    .await
    .map_err(|err| format!("Could not load inbox timeline: {err}"))?
}

#[tauri::command]
async fn list_inbox(app: AppHandle) -> Result<Vec<FileRow>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.list_inbox()
            .map_err(|err| format!("Could not load inbox: {err}"))
    })
    .await
    .map_err(|err| format!("Could not load inbox: {err}"))?
}

#[tauri::command]
async fn list_all_files(app: AppHandle) -> Result<Vec<FileRow>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.list_all_files()
            .map_err(|err| format!("Could not load files: {err}"))
    })
    .await
    .map_err(|err| format!("Could not load files: {err}"))?
}

#[tauri::command]
async fn list_projects(app: AppHandle) -> Result<Vec<ProjectSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.list_projects()
            .map_err(|err| format!("Could not load projects: {err}"))
    })
    .await
    .map_err(|err| format!("Could not load projects: {err}"))?
}

#[tauri::command]
async fn list_project_files(app: AppHandle, project_id: i64) -> Result<Vec<FileRow>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.list_project_files(project_id)
            .map_err(|err| format!("Could not load project files: {err}"))
    })
    .await
    .map_err(|err| format!("Could not load project files: {err}"))?
}

#[tauri::command]
async fn add_project_folders(app: AppHandle) -> Result<bool, String> {
    let (tx, rx) = mpsc::channel();
    app.dialog().file().pick_folders(move |picked| {
        let _ = tx.send(picked);
    });

    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|err| format!("Could not open folder picker: {err}. Try again."))?
        .map_err(|_| "Folder picker closed unexpectedly. Try again.".to_string())?;

    let Some(folder_paths) = picked else {
        return Ok(false);
    };
    if folder_paths.is_empty() {
        return Ok(false);
    }

    let mut items = Vec::with_capacity(folder_paths.len());
    for folder_path in folder_paths {
        let path = folder_path.into_path().map_err(|err| {
            format!("Selected item is not a local folder: {err}. Pick local folders.")
        })?;
        items.push((folder_display_name(&path), path));
    }

    enqueue_folder_imports(&app, items)?;
    Ok(true)
}

#[tauri::command]
async fn pick_import_parent(app: AppHandle) -> Result<Option<DiscoverProjectsResponse>, String> {
    let (tx, rx) = mpsc::channel();
    app.dialog().file().pick_folder(move |picked| {
        let _ = tx.send(picked);
    });

    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|err| format!("Could not open folder picker: {err}. Try again."))?
        .map_err(|_| "Folder picker closed unexpectedly. Try again.".to_string())?;

    let Some(folder_path) = picked else {
        return Ok(None);
    };

    let parent_path = folder_path.into_path().map_err(|err| {
        format!("Selected item is not a local folder: {err}. Pick a local folder.")
    })?;

    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let existing_roots = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.list_project_records()
                .map_err(|err| format!("Could not load projects: {err}"))?
                .into_iter()
                .map(|p| (p.root, p.name))
                .collect::<Vec<_>>()
        };
        let mut queue = state
            .import_queue
            .lock()
            .map_err(|_| "Import queue lock failed. Restart the app.".to_string())?;
        discover_parent_candidates(&parent_path, &existing_roots, &mut queue).map(Some)
    })
    .await
    .map_err(|err| format!("Could not scan subfolders: {err}"))?
}

#[tauri::command]
fn cancel_import_discovery(app: AppHandle) {
    if let Ok(mut queue) = app.state::<AppState>().import_queue.lock() {
        queue.clear_discovery();
    }
}

#[tauri::command]
async fn start_folder_import(
    app: AppHandle,
    batch_id: u64,
    candidate_ids: Vec<u64>,
) -> Result<usize, String> {
    let items = {
        let state = app.state::<AppState>();
        let mut queue = state
            .import_queue
            .lock()
            .map_err(|_| "Import queue lock failed. Restart the app.".to_string())?;
        queue.take_discovered_paths(batch_id, &candidate_ids)?
    };
    let count = items.len();
    if count > 0 {
        enqueue_folder_imports(&app, items)?;
    }
    Ok(count)
}

#[tauri::command]
fn cancel_folder_import(app: AppHandle) {
    app.state::<AppState>()
        .import_cancel
        .store(true, Ordering::SeqCst);
}

#[tauri::command]
fn retry_failed_imports(app: AppHandle) -> Result<usize, String> {
    let items = {
        let state = app.state::<AppState>();
        let mut queue = state
            .import_queue
            .lock()
            .map_err(|_| "Import queue lock failed. Restart the app.".to_string())?;
        queue.take_failed_for_retry()
    };
    let count = items.len();
    if count > 0 {
        enqueue_folder_imports(&app, items)?;
    }
    Ok(count)
}

#[tauri::command]
async fn add_claude_plans_folder(app: AppHandle) -> Result<ProjectSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = claude_plans_path(&app).ok_or_else(|| {
            "Could not locate your home folder. Add the folder manually.".to_string()
        })?;
        if !path.is_dir() {
            #[cfg(windows)]
            let msg = r"%USERPROFILE%\.claude\plans does not exist yet. Run Claude Code once or add another folder.";
            #[cfg(not(windows))]
            let msg = "~/.claude/plans does not exist yet. Run Claude Code once or add another folder.";
            return Err(msg.to_string());
        }
        add_folder_inner(&app, &path)
    })
    .await
    .map_err(|err| format!("Could not add folder: {err}"))?
}

#[tauri::command]
async fn toggle_project_muted(app: AppHandle, project_id: i64, muted: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let root = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.set_project_muted(project_id, muted)
                .map_err(|err| format!("Could not update project mute state: {err}"))?;
            db.get_project(project_id)
                .map_err(|err| format!("Could not read project: {err}"))?
                .map(|p| p.root)
        };

        if let Ok(mut guard) = state.project_watcher.lock()
            && let Some(watcher) = guard.as_mut()
        {
            if muted {
                watcher.remove_root(project_id);
            } else if let Some(path) = root {
                let _ = watcher.add_root(project_id, &path);
            }
        }

        if !muted {
            spawn_project_scan(app.clone(), project_id);
        }

        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not update project mute state: {err}"))?
}

#[tauri::command]
async fn remove_project(app: AppHandle, project_id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if let Ok(mut guard) = state.project_watcher.lock()
            && let Some(watcher) = guard.as_mut()
        {
            watcher.remove_root(project_id);
        }

        let removed_file_ids = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let ids = db.list_file_ids_for_project(project_id).unwrap_or_default();
            db.remove_project(project_id)
                .map_err(|err| format!("Could not remove project: {err}"))?;
            ids
        };

        if let Ok(mut coord) = state.scan_coord.lock() {
            coord.scanning.remove(&project_id);
            coord.buffered.remove(&project_id);
        }
        if let Ok(mut baselines) = state.session_baselines.lock() {
            baselines.remove_many(&removed_file_ids);
        }

        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not remove project: {err}"))?
}

#[tauri::command]
async fn toggle_task_checkbox(
    app: AppHandle,
    file_id: i64,
    task_index: usize,
    expected_hash: String,
) -> Result<SaveFileResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };
        let (_, disk_bytes) = md_core::read_file_bytes_contained(
            &target.canonical_path,
            Some(&target.project_root),
            false,
            md_core::MAX_RENDER_BYTES as u64,
        )
        .map_err(|err| format!("Could not read file: {err}"))?
        .ok_or_else(|| "File is missing or unreadable.".to_string())?;
        let disk_hash = md_core::blake3_hex(&disk_bytes);
        if disk_hash != expected_hash {
            return Ok(SaveFileResponse::Conflict {
                disk_hash,
                disk_content: None,
            });
        }
        let Some(next_bytes) = md_core::toggle_markdown_task_checkbox(&disk_bytes, task_index)
        else {
            return Err(
                "Checkbox not found in the current file. Reload and try again.".to_string(),
            );
        };
        let (resp, updated_baseline) = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let mut hist_guard = state
                .history
                .lock()
                .map_err(|_| "History lock failed. Restart the app.".to_string())?;
            let mut self_writes = state
                .last_app_written_hash
                .lock()
                .map_err(|_| "Internal lock failed. Restart the app.".to_string())?;
            write_and_sync_file(
                &db,
                hist_guard.as_mut(),
                &mut self_writes,
                file_id,
                target.project_id,
                &target.project_root,
                &target.canonical_path,
                &next_bytes,
                Some(&expected_hash),
                false,
            )
            .map_err(|err| format!("Could not update checkbox: {err}"))?
        };
        if let Some(bytes) = updated_baseline
            && let Ok(mut baselines) = state.session_baselines.lock()
        {
            baselines.insert(file_id, bytes);
        }
        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(resp)
    })
    .await
    .map_err(|err| format!("Could not update checkbox: {err}"))?
}

fn build_standalone_export_html(title: &str, markdown: &str) -> String {
    let rendered = md_core::render_markdown(markdown);
    let safe_title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let fm_block = rendered
        .front_matter
        .as_deref()
        .map(|fm| {
            let escaped = fm
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            format!(
                "<details class=\"props\"><summary>Properties</summary><pre>{escaped}</pre></details>"
            )
        })
        .unwrap_or_default();
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:;\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{safe_title}</title>\n<style>body{{margin:40px auto;max-width:72ch;padding:0 24px;font:16px/1.6 Charter,ui-serif,Georgia,serif;color:#1d1d1f;background:#fff}}pre,code{{font-family:ui-monospace,Menlo,monospace;font-size:0.9em}}pre{{padding:12px;border:1px solid #e3e3e5;border-radius:6px;background:#fafafa;overflow-x:auto}}table{{border-collapse:collapse;width:100%}}th,td{{border:1px solid #e3e3e5;padding:6px 10px;text-align:left}}.markdown-alert{{margin:16px 0;padding:8px 16px;border-left:3px solid #5f5f66;background:#fafafa}}.props{{margin:0 0 16px;border:1px solid #e3e3e5;border-radius:6px;background:#fafafa;font:12px/1.5 -apple-system,sans-serif}}.props summary{{padding:6px 12px;cursor:pointer;color:#5f5f66}}.props pre{{margin:0;border:0;border-top:1px solid #e3e3e5;border-radius:0}}.footnotes{{margin-top:32px;padding-top:12px;border-top:1px solid #e3e3e5;font-size:0.88em;color:#5f5f66}}</style>\n</head>\n<body>\n{fm_block}\n{}\n</body>\n</html>\n",
        rendered.html
    )
}

#[tauri::command]
async fn export_document_html(
    app: AppHandle,
    indexed_file_id: Option<i64>,
    session_file_id: Option<u64>,
) -> Result<bool, String> {
    let (title, raw_bytes) = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let state = app.state::<AppState>();
            if let Some(fid) = indexed_file_id {
                let target = {
                    let db = state
                        .db
                        .lock()
                        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
                    db.get_file_target(fid)
                        .map_err(|err| format!("Could not look up file: {err}"))?
                        .ok_or_else(|| "File is no longer indexed.".to_string())?
                };
                let (_, bytes) = md_core::read_file_bytes_contained(
                    &target.canonical_path,
                    Some(&target.project_root),
                    false,
                    md_core::MAX_RENDER_BYTES as u64,
                )
                .map_err(|err| format!("Could not read file: {err}"))?
                .ok_or_else(|| "File is missing or unreadable.".to_string())?;
                let name = target
                    .canonical_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "document".to_string());
                Ok::<_, String>((name, bytes))
            } else if let Some(sid) = session_file_id {
                let path = state
                    .registry
                    .lock()
                    .map_err(|_| "Internal lock failed.".to_string())?
                    .canonical_path(FileId(sid))
                    .map(|p| p.to_path_buf())
                    .ok_or_else(|| "File is no longer open.".to_string())?;
                let bytes =
                    std::fs::read(&path).map_err(|err| format!("Could not read file: {err}"))?;
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "document".to_string());
                Ok((name, bytes))
            } else {
                Err("No open document to export.".to_string())
            }
        }
    })
    .await
    .map_err(|err| format!("Export failed: {err}"))??;

    let default_name = format!("{title}.html");
    let app_for_dialog = app.clone();
    let dest = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter("HTML", &["html"])
            .blocking_save_file()
    })
    .await
    .map_err(|err| format!("Save dialog failed: {err}"))?;

    let Some(file_path) = dest else {
        return Ok(false);
    };
    let out_path = file_path
        .into_path()
        .map_err(|_| "Selected export path is not writable.".to_string())?;
    let markdown = String::from_utf8_lossy(&raw_bytes).into_owned();
    let html = build_standalone_export_html(&title, &markdown);
    std::fs::write(&out_path, html).map_err(|err| format!("Could not write HTML export: {err}"))?;
    Ok(true)
}

#[tauri::command]
async fn export_document_pdf(
    app: AppHandle,
    indexed_file_id: Option<i64>,
    session_file_id: Option<u64>,
) -> Result<bool, String> {
    let (title, raw_bytes) = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let state = app.state::<AppState>();
            if let Some(fid) = indexed_file_id {
                let target = {
                    let db = state
                        .db
                        .lock()
                        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
                    db.get_file_target(fid)
                        .map_err(|err| format!("Could not look up file: {err}"))?
                        .ok_or_else(|| "File is no longer indexed.".to_string())?
                };
                let (_, bytes) = md_core::read_file_bytes_contained(
                    &target.canonical_path,
                    Some(&target.project_root),
                    false,
                    md_core::MAX_RENDER_BYTES as u64,
                )
                .map_err(|err| format!("Could not read file: {err}"))?
                .ok_or_else(|| "File is missing or unreadable.".to_string())?;
                let name = target
                    .canonical_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "document".to_string());
                Ok::<_, String>((name, bytes))
            } else if let Some(sid) = session_file_id {
                let path = state
                    .registry
                    .lock()
                    .map_err(|_| "Internal lock failed.".to_string())?
                    .canonical_path(FileId(sid))
                    .map(|p| p.to_path_buf())
                    .ok_or_else(|| "File is no longer open.".to_string())?;
                let bytes =
                    std::fs::read(&path).map_err(|err| format!("Could not read file: {err}"))?;
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "document".to_string());
                Ok((name, bytes))
            } else {
                Err("No open document to export.".to_string())
            }
        }
    })
    .await
    .map_err(|err| format!("PDF export failed: {err}"))??;

    let default_name = format!("{title}.pdf");
    let app_for_dialog = app.clone();
    let dest = tauri::async_runtime::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter("PDF", &["pdf"])
            .blocking_save_file()
    })
    .await
    .map_err(|err| format!("Save dialog failed: {err}"))?;

    let Some(file_path) = dest else {
        return Ok(false);
    };
    let out_path = file_path
        .into_path()
        .map_err(|_| "Selected export path is not writable.".to_string())?;
    let markdown = String::from_utf8_lossy(&raw_bytes).into_owned();
    let html = build_standalone_export_html(&title, &markdown);
    let pdf_bytes =
        tauri::async_runtime::spawn_blocking(move || HostPlatform.render_html_to_pdf(&html))
            .await
            .map_err(|err| format!("PDF render failed: {err}"))??;
    std::fs::write(&out_path, pdf_bytes)
        .map_err(|err| format!("Could not write PDF export: {err}"))?;
    Ok(true)
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum RevertHunkResponse {
    Reverted {
        new_hash: String,
        byte_len: u64,
        backup_stored: bool,
    },
    Conflict {
        disk_hash: String,
        disk_content: Option<String>,
    },
    NeedsConfirmNoBackup,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliStatusInfo {
    running: bool,
    transport: &'static str,
    socket_path: String,
    active_reviews: usize,
    cli_installed: bool,
    install_path: String,
    bundled_cli_found: bool,
}

#[tauri::command]
async fn get_section_diff(
    app: AppHandle,
    file_id: i64,
    include_line_diffs: Option<bool>,
) -> Result<Option<SectionDiffReport>, String> {
    let with_lines = include_line_diffs.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
        };
        let Some(target) = target else {
            return Ok(None);
        };
        let Some(current_bytes) =
            read_contained_bytes_for_diff(&target.canonical_path, &target.project_root)
        else {
            return Ok(None);
        };
        let baseline = state
            .db
            .lock()
            .ok()
            .and_then(|db| db.get_snapshot(file_id).ok().flatten())
            .or_else(|| {
                state
                    .session_baselines
                    .lock()
                    .ok()
                    .and_then(|map| map.get(file_id))
            });
        let Some(old_bytes) = baseline else {
            return Ok(None);
        };
        Ok(compute_section_diff(&old_bytes, &current_bytes, with_lines))
    })
    .await
    .map_err(|err| format!("Could not compute section diff: {err}"))?
}

#[tauri::command]
async fn revert_diff_hunk(
    app: AppHandle,
    file_id: i64,
    hunk_index: usize,
    expected_hash: String,
    confirm_no_backup: Option<bool>,
) -> Result<RevertHunkResponse, String> {
    let allow_no_backup = confirm_no_backup.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed.".to_string())?
        };
        let current_bytes = read_file_bytes_contained(
            &target.canonical_path,
            Some(&target.project_root),
            true,
            MAX_RENDER_BYTES as u64,
        )
        .map_err(|err| format!("Could not read file: {err}"))?
        .map(|(_, b)| b)
        .ok_or_else(|| "File is missing or unreadable.".to_string())?;

        let disk_hash = blake3_hex(&current_bytes);
        if disk_hash != expected_hash {
            return Ok(RevertHunkResponse::Conflict {
                disk_hash,
                disk_content: String::from_utf8(current_bytes).ok(),
            });
        }

        let reviewed_bytes = state
            .db
            .lock()
            .ok()
            .and_then(|db| db.get_snapshot(file_id).ok().flatten())
            .or_else(|| {
                state
                    .session_baselines
                    .lock()
                    .ok()
                    .and_then(|map| map.get(file_id))
            })
            .ok_or_else(|| "No reviewed snapshot found to revert against.".to_string())?;

        let backup_ready = state
            .history
            .lock()
            .ok()
            .and_then(|g| g.as_ref()?.is_enabled().ok())
            .unwrap_or(false);
        if !backup_ready && !allow_no_backup {
            return Ok(RevertHunkResponse::NeedsConfirmNoBackup);
        }

        let reverted_bytes = apply_hunk_revert(&current_bytes, &reviewed_bytes, hunk_index)
            .map_err(|err| format!("Cannot revert hunk: {err}"))?;

        let (resp, updated_baseline) = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let mut hist_guard = state
                .history
                .lock()
                .map_err(|_| "History lock failed. Restart the app.".to_string())?;
            let mut self_writes = state
                .last_app_written_hash
                .lock()
                .map_err(|_| "Internal lock failed. Restart the app.".to_string())?;
            write_and_sync_file(
                &db,
                hist_guard.as_mut(),
                &mut self_writes,
                file_id,
                target.project_id,
                &target.project_root,
                &target.canonical_path,
                &reverted_bytes,
                Some(&expected_hash),
                false,
            )
            .map_err(|err| format!("Could not save reverted hunk: {err}"))?
        };

        if let Some(bytes) = updated_baseline
            && let Ok(mut baselines) = state.session_baselines.lock()
        {
            baselines.insert(file_id, bytes);
        }

        // If reverting made the file match the reviewed snapshot byte-for-byte, clear changed state.
        if matches!(resp, SaveFileResponse::Saved { .. })
            && reverted_bytes == reviewed_bytes
            && let Ok(db) = state.db.lock()
        {
            let _ = db.mark_read_with_snapshot(file_id, Some(&reverted_bytes));
        }

        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);

        match resp {
            SaveFileResponse::Saved {
                new_hash,
                byte_len,
                backup_stored,
            } => Ok(RevertHunkResponse::Reverted {
                new_hash,
                byte_len,
                backup_stored,
            }),
            SaveFileResponse::Conflict {
                disk_hash,
                disk_content,
            } => Ok(RevertHunkResponse::Conflict {
                disk_hash,
                disk_content,
            }),
        }
    })
    .await
    .map_err(|err| format!("Could not revert hunk: {err}"))?
}

#[tauri::command]
async fn get_active_review(
    app: AppHandle,
    file_id: i64,
) -> Result<Option<ipc_server::ActiveReviewInfo>, String> {
    #[cfg(unix)]
    {
        let state = app.state::<AppState>();
        let ipc_opt = state.ipc_server.lock().ok().and_then(|g| g.clone());
        Ok(ipc_opt.and_then(|ipc| ipc.reviews.lock().ok()?.active_for_file(file_id)))
    }
    #[cfg(not(unix))]
    {
        let _ = (app, file_id);
        Ok(None)
    }
}

#[tauri::command]
async fn submit_review_decision(
    app: AppHandle,
    file_id: i64,
    decision: ReviewDecision,
    note: Option<String>,
) -> Result<(), String> {
    #[cfg(unix)]
    {
        let ipc_opt = app
            .state::<AppState>()
            .ipc_server
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let ipc = ipc_opt.ok_or_else(|| "IPC server is not running.".to_string())?;
        ipc_server::submit_decision(&app, &ipc, file_id, decision, note)
    }
    #[cfg(not(unix))]
    {
        let _ = (app, file_id, decision, note);
        Err("CLI review IPC is currently supported on macOS only.".to_string())
    }
}

fn find_bundled_cli_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let bin_name = if cfg!(windows) {
        "unskim.exe"
    } else {
        "unskim"
    };
    let beside = dir.join(bin_name);
    if beside.is_file() {
        return Some(beside);
    }
    // In local dev runs (target/debug or target/release outside an .app bundle),
    // allow one-click install when `unskim` has been built in the sibling target folder.
    let in_bundle = dir
        .components()
        .any(|c| c.as_os_str().to_string_lossy().ends_with(".app"));
    if !in_bundle && let Some(target_dir) = dir.parent() {
        for profile in ["release", "debug"] {
            let candidate = target_dir.join(profile).join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn default_cli_install_path() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| "LOCALAPPDATA environment variable is not set.".to_string())?;
        Ok(PathBuf::from(local)
            .join("Unskim")
            .join("bin")
            .join("unskim.exe"))
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME")
            .ok_or_else(|| "HOME environment variable is not set.".to_string())?;
        Ok(PathBuf::from(home)
            .join(".local")
            .join("bin")
            .join("unskim"))
    }
}

#[tauri::command]
async fn get_cli_status(app: AppHandle) -> Result<CliStatusInfo, String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|err| format!("Could not resolve app data dir: {err}"))?;
    let default_socket_path = HostPlatform.socket_path(&data_dir);
    let install_path_buf =
        default_cli_install_path().unwrap_or_else(|_| PathBuf::from("~/.local/bin/unskim"));
    let cli_installed = std::fs::symlink_metadata(&install_path_buf).is_ok();
    let bundled_cli_found = find_bundled_cli_binary().is_some();

    #[cfg(unix)]
    let (running, active_reviews, socket_path) = app
        .state::<AppState>()
        .ipc_server
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .map(|ipc| {
            (
                true,
                ipc.reviews.lock().map(|r| r.active_count()).unwrap_or(0),
                ipc.socket_path.to_string_lossy().into_owned(),
            )
        })
        .unwrap_or_else(|| (false, 0, default_socket_path.to_string_lossy().into_owned()));
    #[cfg(not(unix))]
    let (running, active_reviews, socket_path) =
        (false, 0, default_socket_path.to_string_lossy().into_owned());

    Ok(CliStatusInfo {
        running,
        transport: HostPlatform.transport_name(),
        socket_path,
        active_reviews,
        cli_installed,
        install_path: install_path_buf.to_string_lossy().into_owned(),
        bundled_cli_found,
    })
}

#[tauri::command]
async fn install_cli_symlink() -> Result<String, String> {
    #[cfg(unix)]
    {
        let target_bin = find_bundled_cli_binary().ok_or_else(|| {
            "Bundled `unskim` CLI binary was not found inside the app bundle. Build the CLI first."
                .to_string()
        })?;
        let dest = default_cli_install_path()?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("Could not create ~/.local/bin: {err}"))?;
        }
        if let Ok(meta) = std::fs::symlink_metadata(&dest) {
            if meta.file_type().is_symlink() {
                std::fs::remove_file(&dest)
                    .map_err(|err| format!("Could not replace existing symlink: {err}"))?;
            } else {
                return Err(format!(
                    "{} already exists and is not a symlink. Remove or rename it first.",
                    dest.display()
                ));
            }
        }
        let target_bin = std::fs::canonicalize(&target_bin).unwrap_or(target_bin);
        std::os::unix::fs::symlink(&target_bin, &dest)
            .map_err(|err| format!("Could not create symlink at {}: {err}", dest.display()))?;
        Ok(dest.to_string_lossy().into_owned())
    }
    #[cfg(windows)]
    {
        let source_bin = find_bundled_cli_binary().ok_or_else(|| {
            "Bundled `unskim.exe` was not found next to Unskim.exe. Reinstall Unskim.".to_string()
        })?;
        let dest = default_cli_install_path()?;
        let bin_dir = dest
            .parent()
            .ok_or_else(|| "Could not determine CLI install folder.".to_string())?;
        std::fs::create_dir_all(bin_dir)
            .map_err(|err| format!("Could not create {}: {err}", bin_dir.display()))?;
        std::fs::copy(&source_bin, &dest)
            .map_err(|err| format!("Could not copy unskim.exe to {}: {err}", dest.display()))?;

        // Best-effort: append `%LOCALAPPDATA%\Unskim\bin` to user-level HKCU\Environment\Path (no Admin prompt).
        let dir_str = bin_dir.to_string_lossy().into_owned();
        if let Err(err) = ensure_windows_user_path_entry(&dir_str) {
            return Ok(format!(
                "{} (copied; add {} to your user PATH manually: {err})",
                dest.display(),
                dir_str
            ));
        }
        Ok(dest.to_string_lossy().into_owned())
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err("CLI install is currently supported on macOS and Windows only.".to_string())
    }
}

#[cfg(windows)]
fn ensure_windows_user_path_entry(dir_str: &str) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_EXPAND_SZ, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    };
    use windows::core::w;

    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Environment"),
            Some(0),
            KEY_READ | KEY_WRITE,
            &mut key,
        )
    };
    if status.is_err() {
        return Err(format!("RegOpenKeyExW failed: {:?}", status));
    }

    let mut buf_bytes = 0u32;
    let _ = unsafe { RegQueryValueExW(key, w!("Path"), None, None, None, Some(&mut buf_bytes)) };
    let mut existing = String::new();
    if buf_bytes > 0 {
        let mut raw = vec![0u8; buf_bytes as usize];
        let q = unsafe {
            RegQueryValueExW(
                key,
                w!("Path"),
                None,
                None,
                Some(raw.as_mut_ptr()),
                Some(&mut buf_bytes),
            )
        };
        if q.is_ok() {
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            existing = String::from_utf16_lossy(&units);
        }
    }

    let already = existing
        .split(';')
        .any(|p| p.trim().eq_ignore_ascii_case(dir_str.trim()));
    if !already {
        let updated = if existing.trim().is_empty() {
            dir_str.to_string()
        } else {
            format!("{};{}", existing.trim_end_matches(';'), dir_str)
        };
        let wide: Vec<u16> = std::ffi::OsStr::new(&updated)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
        let s = unsafe { RegSetValueExW(key, w!("Path"), Some(0), REG_EXPAND_SZ, Some(bytes)) };
        if s.is_err() {
            let _ = unsafe { RegCloseKey(key) };
            return Err(format!("RegSetValueExW failed: {:?}", s));
        }
    }
    let _ = unsafe { RegCloseKey(key) };
    Ok(())
}

#[tauri::command]
async fn print_document(app: AppHandle) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let app_for_main = app.clone();
    app.run_on_main_thread(move || {
        let res = match app_for_main.get_webview_window("main") {
            Some(window) => window.print().map_err(|err| format!("Print failed: {err}")),
            None => Err("Main window is unavailable.".to_string()),
        };
        let _ = tx.send(res);
    })
    .map_err(|err| format!("Could not open print dialog: {err}"))?;
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|err| format!("Could not open print dialog: {err}"))?
        .map_err(|_| "Print dialog interrupted.".to_string())?
}

#[tauri::command]
async fn resolve_relative_link(
    app: AppHandle,
    indexed_file_id: i64,
    raw_target: String,
) -> Result<Option<i64>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        let Some(target) = db
            .get_file_target(indexed_file_id)
            .map_err(|err| format!("Could not resolve link: {err}"))?
        else {
            return Ok(None);
        };
        let Some(canonical) = resolve_relative_markdown_path(
            &target.project_root,
            &target.canonical_path,
            &raw_target,
        ) else {
            return Ok(None);
        };
        db.find_file_id_by_path(target.project_id, &canonical)
            .map_err(|err| format!("Could not resolve link: {err}"))
    })
    .await
    .map_err(|err| format!("Could not resolve link: {err}"))?
}

fn resolve_relative_markdown_path(
    project_root: &std::path::Path,
    source_canonical: &std::path::Path,
    raw_target: &str,
) -> Option<std::path::PathBuf> {
    let trimmed = raw_target.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let path_part = trimmed.split(['#', '?']).next()?.trim();
    if path_part.is_empty() || path_part.starts_with('/') || path_part.starts_with("//") {
        return None;
    }
    if let Some(colon) = path_part.find(':')
        && path_part
            .find(['/', '\\'])
            .map(|sep| colon < sep)
            .unwrap_or(true)
    {
        return None;
    }
    let lower = path_part.to_ascii_lowercase();
    if !(lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx")) {
        return None;
    }
    let canonical_root = std::fs::canonicalize(project_root).ok()?;
    let parent = source_canonical.parent()?;
    let joined = parent.join(path_part);
    let canonical = std::fs::canonicalize(joined).ok()?;
    if !canonical.is_file() || !canonical.starts_with(&canonical_root) {
        return None;
    }
    Some(canonical)
}

#[tauri::command]
async fn open_indexed_file(
    app: AppHandle,
    file_id: i64,
    mark_read: Option<bool>,
) -> Result<IndexedOpenResult, String> {
    let should_mark_read = mark_read.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer in the inbox. Refresh the list.".to_string())?
        };

        // Single-read open with containment enforced before registry mutation.
        let opened = {
            let mut registry = state
                .registry
                .lock()
                .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
            registry
                .open_file_with_root_and_bytes(&target.canonical_path, &target.project_root)
                .map_err(|err| format!("Could not open file: {err}"))?
        };

        // Keep the last-reviewed snapshot intact for changed files until Mark reviewed (r).
        // Brand-new files (no snapshot yet) are marked read only when `mark_read` is true.
        let history_enabled = state
            .history
            .lock()
            .ok()
            .and_then(|g| g.as_ref()?.is_enabled().ok())
            .unwrap_or(false);
        let opened_hash = opened.raw_bytes.as_deref().map(md_core::blake3_hex);
        let project_name_for_prov = state
            .db
            .lock()
            .ok()
            .and_then(|db| db.get_project(target.project_id).ok().flatten())
            .map(|p| p.name)
            .unwrap_or_default();
        let inferred_prov = infer_provenance_for_file(
            &target.project_root,
            &project_name_for_prov,
            &target.canonical_path,
            opened.document.front_matter.as_deref(),
        );
        let (diff, baseline_to_store, provenance) = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let previous = db
                .get_snapshot(file_id)
                .map_err(|err| format!("Could not read previous snapshot: {err}"))?;
            let has_unreviewed_hash_change = !db.is_file_clean(file_id).unwrap_or(true);
            drop(db);

            let current_bytes = opened.raw_bytes;
            let bytes_differ = match (&previous, &current_bytes) {
                (Some(old_bytes), Some(new_bytes)) => old_bytes != new_bytes,
                _ => has_unreviewed_hash_change,
            };
            let computed_diff = build_diff_with_notices(
                previous.as_deref(),
                current_bytes.as_deref(),
                history_enabled,
                opened.document.byte_len,
            );

            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            apply_open_read_state(
                &db,
                file_id,
                previous.as_deref(),
                current_bytes.as_deref(),
                computed_diff.as_ref(),
                should_mark_read,
                bytes_differ,
            )?;
            if let Some(bytes) = &current_bytes {
                let text = String::from_utf8_lossy(bytes);
                let _ = db.reanchor_comments(file_id, &text);
                let triage = classify_document(
                    &target.rel_path,
                    &text,
                    opened.document.front_matter.as_deref(),
                );
                let _ = db.set_file_triage_auto(file_id, triage.level, triage.reason.as_deref());
            }
            if let Some(prov) = &inferred_prov {
                let _ = db.upsert_provenance(file_id, prov, opened_hash.as_deref());
            }
            let provenance_list = db.list_provenance(file_id).unwrap_or_default();
            if should_mark_read {
                let _ = db.set_raw_setting("last_indexed_file_id", &file_id.to_string());
            }
            let baseline = if computed_diff.is_some() || (previous.is_none() && !should_mark_read) {
                previous
            } else {
                current_bytes
            };
            (computed_diff, baseline, provenance_list)
        };

        if let Ok(mut baselines) = state.session_baselines.lock() {
            if let Some(bytes) = baseline_to_store {
                baselines.insert(file_id, bytes);
            } else {
                baselines.remove(file_id);
            }
        }

        if should_mark_read {
            if let Ok(mut active_idx) = state.active_indexed_file.lock() {
                *active_idx = Some(file_id);
            }
            activate_single_watch(
                &app,
                FileId(opened.document.file_id),
                &opened.canonical_path,
            )?;
        }
        if should_mark_read || diff.is_some() {
            let _ = app.emit("inbox-updated", ());
            sync_dock_badge(&app);
        }

        Ok(IndexedOpenResult {
            indexed_file_id: file_id,
            document: opened.document,
            diff,
            disk_hash: opened_hash,
            provenance,
        })
    })
    .await
    .map_err(|err| format!("Could not open file: {err}"))?
}

fn recompute_project_stacks(db: &Database, project_id: i64) {
    let Ok(items) = db.list_project_file_rel_paths(project_id) else {
        return;
    };
    let rel_paths: Vec<String> = items.iter().map(|(_, p)| p.clone()).collect();
    let computed = compute_directory_stacks(&rel_paths);
    let updates: Vec<(i64, Option<String>, i32)> = items
        .into_iter()
        .zip(computed)
        .map(|((fid, _), (key, rank))| (fid, key, rank))
        .collect();
    let _ = db.set_file_stack_batch(&updates);
}

#[tauri::command]
async fn set_file_archived(app: AppHandle, file_id: i64, archived: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.set_file_archived(file_id, archived)
        .map_err(|err| format!("Could not update archive status: {err}"))?;
    drop(db);
    let _ = app.emit("inbox-updated", ());
    sync_dock_badge(&app);
    Ok(())
}

#[tauri::command]
async fn set_file_pinned(app: AppHandle, file_id: i64, pinned: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.set_file_pinned(file_id, pinned)
        .map_err(|err| format!("Could not update pin status: {err}"))?;
    drop(db);
    let _ = app.emit("inbox-updated", ());
    Ok(())
}

#[tauri::command]
async fn set_file_triage_override(
    app: AppHandle,
    file_id: i64,
    level: Option<String>,
) -> Result<(), String> {
    let parsed = match level.as_deref() {
        Some("decision") => Some(TriageLevel::Decision),
        Some("fyi") => Some(TriageLevel::Fyi),
        None | Some("auto") | Some("none") | Some("") => None,
        Some(other) => return Err(format!("Unknown triage level: {other}")),
    };
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.set_file_triage_override(file_id, parsed)
        .map_err(|err| format!("Could not update triage status: {err}"))?;
    drop(db);
    let _ = app.emit("inbox-updated", ());
    Ok(())
}

#[tauri::command]
async fn set_file_tags(
    app: AppHandle,
    file_id: i64,
    tags: Vec<String>,
) -> Result<Vec<String>, String> {
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    let saved = db
        .set_file_tags(file_id, &tags)
        .map_err(|err| format!("Could not save tags: {err}"))?;
    drop(db);
    let _ = app.emit("inbox-updated", ());
    Ok(saved)
}

#[tauri::command]
async fn list_all_tags(app: AppHandle) -> Result<Vec<String>, String> {
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.list_all_tags()
        .map_err(|err| format!("Could not load tags: {err}"))
}

#[tauri::command]
async fn get_file_provenance(
    app: AppHandle,
    file_id: i64,
) -> Result<Vec<ProvenanceRecord>, String> {
    let state = app.state::<AppState>();
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.list_provenance(file_id)
        .map_err(|err| format!("Could not load provenance: {err}"))
}

#[tauri::command]
async fn check_file_reality(
    app: AppHandle,
    file_id: i64,
    include_symbols: Option<bool>,
    force_refresh: Option<bool>,
) -> Result<RealityReport, String> {
    let use_symbols = include_symbols.unwrap_or(false);
    let refresh = force_refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let job_gen = {
            let mut gens = state
                .reality_gen
                .lock()
                .map_err(|_| "Reality check lock failed.".to_string())?;
            let next = gens.get(&file_id).copied().unwrap_or(0).saturating_add(1);
            gens.insert(file_id, next);
            next
        };

        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed.".to_string())?
        };

        let bytes = read_file_bytes_contained(
            &target.canonical_path,
            Some(&target.project_root),
            true,
            MAX_RENDER_BYTES as u64,
        )
        .map_err(|err| format!("Could not read file for reality check: {err}"))?
        .map(|(_, b)| b)
        .unwrap_or_default();
        let content_hash = blake3_hex(&bytes);
        let base_stamp = compute_repo_stamp(&target.project_root);
        let cache_stamp = if use_symbols {
            format!("{base_stamp}:v3:sym")
        } else {
            format!("{base_stamp}:v3:nosym")
        };

        if !refresh
            && let Ok(db) = state.db.lock()
            && let Ok(Some(cached)) = db.get_reality_cache(file_id, &content_hash, &cache_stamp)
        {
            return Ok(cached);
        }

        let symbol_index = if use_symbols {
            let existing = state.symbol_indexes.lock().ok().and_then(|map| {
                map.get(&target.project_id).and_then(|(stamp, idx)| {
                    if !refresh && stamp == &base_stamp {
                        Some(Arc::clone(idx))
                    } else {
                        None
                    }
                })
            });
            match existing {
                Some(idx) => Some(idx),
                None => {
                    let built = Arc::new(SymbolIndex::build(&target.project_root));
                    if let Ok(mut map) = state.symbol_indexes.lock() {
                        map.insert(target.project_id, (base_stamp.clone(), Arc::clone(&built)));
                    }
                    Some(built)
                }
            }
        } else {
            None
        };

        let stale = state
            .reality_gen
            .lock()
            .ok()
            .and_then(|g| g.get(&file_id).copied())
            .is_some_and(|cur| cur != job_gen);
        if stale {
            return Err("Superseded by a newer check.".to_string());
        }

        let markdown = String::from_utf8_lossy(&bytes);
        let mut report = check_document_reality(
            &target.project_root,
            &target.rel_path,
            &markdown,
            &content_hash,
            symbol_index.as_deref(),
        );
        report.repo_stamp = cache_stamp;

        if let Ok(db) = state.db.lock() {
            let _ = db.save_reality_cache(file_id, &report);
        }

        Ok(report)
    })
    .await
    .map_err(|err| format!("Reality check failed: {err}"))?
}

#[tauri::command]
async fn mark_pane_visible_read(app: AppHandle, file_id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer in the inbox. Refresh the list.".to_string())?
        };

        let current_bytes = read_file_bytes_contained(
            &target.canonical_path,
            Some(&target.project_root),
            true,
            MAX_RENDER_BYTES as u64,
        )
        .map_err(|err| format!("Could not read file: {err}"))?
        .map(|(_, bytes)| bytes);

        let marked = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            mark_pane_visible_read_in_db(&db, file_id, current_bytes.as_deref())?
        };

        if marked {
            if let Ok(mut baselines) = state.session_baselines.lock() {
                if let Some(bytes) = current_bytes {
                    baselines.insert(file_id, bytes);
                } else {
                    baselines.remove(file_id);
                }
            }
            let _ = app.emit("inbox-updated", ());
            sync_dock_badge(&app);
        }
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not mark file read: {err}"))?
}

#[tauri::command]
async fn get_open_panes(app: AppHandle) -> Result<OpenPanesState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        let raw = db
            .get_raw_setting(OPEN_PANES_SETTING_KEY)
            .map_err(|err| format!("Could not load open panes: {err}"))?
            .and_then(|json| serde_json::from_str::<OpenPanesState>(&json).ok())
            .unwrap_or_default();
        let valid_ids: HashSet<i64> = db
            .list_all_indexed_targets()
            .map_err(|err| format!("Could not verify open panes: {err}"))?
            .into_iter()
            .map(|(t, _)| t.id)
            .collect();
        Ok(sanitize_open_panes(raw, &valid_ids))
    })
    .await
    .map_err(|err| format!("Could not load open panes: {err}"))?
}

#[tauri::command]
async fn save_open_panes(app: AppHandle, panes: OpenPanesState) -> Result<OpenPanesState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        let valid_ids: HashSet<i64> = db
            .list_all_indexed_targets()
            .map_err(|err| format!("Could not verify open panes: {err}"))?
            .into_iter()
            .map(|(t, _)| t.id)
            .collect();
        let clean = sanitize_open_panes(panes, &valid_ids);
        let json = serde_json::to_string(&clean)
            .map_err(|err| format!("Could not serialize open panes: {err}"))?;
        db.set_raw_setting(OPEN_PANES_SETTING_KEY, &json)
            .map_err(|err| format!("Could not save open panes: {err}"))?;
        Ok(clean)
    })
    .await
    .map_err(|err| format!("Could not save open panes: {err}"))?
}

#[tauri::command]
async fn reveal_in_finder(
    app: AppHandle,
    file_id: Option<i64>,
    project_id: Option<i64>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let reveal_target = if let Some(fid) = file_id {
            let target = {
                let db = state
                    .db
                    .lock()
                    .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
                db.get_file_target(fid)
                    .map_err(|err| format!("Could not look up file: {err}"))?
                    .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
            };
            let meta = match std::fs::symlink_metadata(&target.canonical_path) {
                Ok(m) => m,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    return Err(
                        "File is missing on disk. Reveal the project folder instead.".to_string(),
                    );
                }
                Err(err) => return Err(format!("Could not access file: {err}")),
            };
            if md_core::is_symlink_or_reparse_point(&meta) {
                return Err("Cannot reveal a symlinked path outside the project.".to_string());
            }
            let canon_root = std::fs::canonicalize(&target.project_root)
                .map_err(|err| format!("Project folder is missing on disk: {err}"))?;
            let canon_path = std::fs::canonicalize(&target.canonical_path).map_err(|err| {
                if err.kind() == std::io::ErrorKind::NotFound {
                    "File is missing on disk. Reveal the project folder instead.".to_string()
                } else {
                    format!("Could not resolve file path: {err}")
                }
            })?;
            if !canon_path.starts_with(&canon_root) {
                return Err("File is outside the project folder.".to_string());
            }
            canon_path
        } else if let Some(pid) = project_id {
            let project = {
                let db = state
                    .db
                    .lock()
                    .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
                db.get_project(pid)
                    .map_err(|err| format!("Could not look up project: {err}"))?
                    .ok_or_else(|| "Project is no longer indexed.".to_string())?
            };
            let canon_root = std::fs::canonicalize(&project.root)
                .map_err(|_| "Project folder is missing on disk.".to_string())?;
            if !canon_root.is_dir() {
                return Err("Project folder is missing on disk.".to_string());
            }
            canon_root
        } else {
            return Err("Select a file or folder to reveal in Finder.".to_string());
        };

        HostPlatform.reveal_path(&reveal_target)
    })
    .await
    .map_err(|err| format!("Could not reveal in Finder: {err}"))?
}

#[tauri::command]
async fn copy_path(app: AppHandle, file_id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Refresh the list.".to_string())?
        };
        let meta = match std::fs::symlink_metadata(&target.canonical_path) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err("File is missing on disk.".to_string());
            }
            Err(err) => return Err(format!("Could not access file: {err}")),
        };
        if meta.file_type().is_symlink() {
            return Err("Cannot copy path for a symlinked file.".to_string());
        }
        let (canon_path, _file, _meta) =
            open_contained_regular_file(&target.canonical_path, Some(&target.project_root), true)
                .map_err(|err| format!("Cannot copy path: {err}"))?;
        copy_to_clipboard(&canon_path.to_string_lossy())
    })
    .await
    .map_err(|err| format!("Could not copy path: {err}"))?
}

#[tauri::command]
async fn get_indexed_diff(app: AppHandle, file_id: i64) -> Result<Option<DocumentDiff>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
        };
        let Some(target) = target else {
            return Ok(None);
        };
        let Some(current_bytes) =
            read_contained_bytes_for_diff(&target.canonical_path, &target.project_root)
        else {
            return Ok(None);
        };
        let baseline = state
            .db
            .lock()
            .ok()
            .and_then(|db| db.get_snapshot(file_id).ok().flatten())
            .or_else(|| {
                state
                    .session_baselines
                    .lock()
                    .ok()
                    .and_then(|map| map.get(file_id))
            });
        let Some(old_bytes) = baseline else {
            return Ok(None);
        };
        if old_bytes == current_bytes {
            return Ok(None);
        }
        let history_enabled = state
            .history
            .lock()
            .ok()
            .and_then(|g| g.as_ref()?.is_enabled().ok())
            .unwrap_or(false);
        let file_len = current_bytes.len() as u64;
        Ok(build_diff_with_notices(
            Some(&old_bytes),
            Some(&current_bytes),
            history_enabled,
            file_len,
        ))
    })
    .await
    .map_err(|err| format!("Could not compute diff: {err}"))?
}

#[tauri::command]
async fn reload_indexed_document(
    app: AppHandle,
    file_id: u64,
    indexed_file_id: i64,
) -> Result<IndexedReloadResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = state
            .db
            .lock()
            .ok()
            .and_then(|db| db.get_file_target(indexed_file_id).ok().flatten())
            .ok_or_else(|| "File is no longer in the inbox. Refresh the list.".to_string())?;

        // Ensure the session FileId matches the indexed file row and stays inside project_root.
        let (reload, raw_bytes) = {
            let mut registry = state
                .registry
                .lock()
                .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
            let registered_path = registry
                .canonical_path(FileId(file_id))
                .map(Path::to_path_buf)
                .ok_or_else(|| "File is no longer registered. Reopen it.".to_string())?;
            if registered_path != target.canonical_path {
                return Err("File reference mismatch. Reopen the file.".to_string());
            }
            registry
                .reload_if_changed_with_bytes(FileId(file_id), Some(&target.project_root))
                .map_err(|err| format!("Could not reload file: {err}"))?
        };

        match reload {
            ReloadResult::Unchanged => Ok(IndexedReloadResult {
                status: "unchanged",
                document: None,
                diff: None,
                disk_hash: None,
            }),
            ReloadResult::Missing => Ok(IndexedReloadResult {
                status: "missing",
                document: None,
                diff: None,
                disk_hash: None,
            }),
            ReloadResult::Updated { document } => {
                let reloaded_hash = raw_bytes.as_deref().map(md_core::blake3_hex);
                let baseline = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|db| db.get_snapshot(indexed_file_id).ok().flatten())
                    .or_else(|| {
                        state
                            .session_baselines
                            .lock()
                            .ok()
                            .and_then(|map| map.get(indexed_file_id))
                    });
                let history_enabled = state
                    .history
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref()?.is_enabled().ok())
                    .unwrap_or(false);
                let byte_len = document.byte_len;
                let diff = build_diff_with_notices(
                    baseline.as_deref(),
                    raw_bytes.as_deref(),
                    history_enabled,
                    byte_len,
                );
                if let Ok(db) = state.db.lock() {
                    if let Some(d) = &diff {
                        let _ = db.set_file_diff_counts(
                            indexed_file_id,
                            d.added_lines,
                            d.removed_lines,
                        );
                    } else {
                        let _ = db.set_file_diff_counts(indexed_file_id, 0, 0);
                    }
                }
                let _ = app.emit("inbox-updated", ());
                Ok(IndexedReloadResult {
                    status: "updated",
                    document: Some(document),
                    diff,
                    disk_hash: reloaded_hash,
                })
            }
        }
    })
    .await
    .map_err(|err| format!("Could not reload file: {err}"))?
}

#[tauri::command]
async fn mark_reviewed(app: AppHandle, file_id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer in the inbox. Refresh the list.".to_string())?
        };

        let current_bytes =
            read_contained_bytes_for_diff(&target.canonical_path, &target.project_root);

        {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.mark_read_with_snapshot(file_id, current_bytes.as_deref())
                .map_err(|err| format!("Could not mark file reviewed: {err}"))?;
            if current_bytes.is_none() {
                let _ = db.clear_snapshot(file_id);
            }
            if let Some(bytes) = &current_bytes {
                let _ = db.reanchor_comments(file_id, &String::from_utf8_lossy(bytes));
            }
        }

        if let Some(bytes) = &current_bytes {
            let reviewed_hash = blake3_hex(bytes);
            if let Ok(guard) = state.history.lock()
                && let Some(store) = guard.as_ref()
            {
                let _ = store.pin_reviewed_hash(&target.canonical_path, &reviewed_hash);
            }
        }

        if let Ok(mut baselines) = state.session_baselines.lock() {
            if let Some(bytes) = current_bytes {
                baselines.insert(file_id, bytes);
            } else {
                baselines.remove(file_id);
            }
        }

        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not mark file reviewed: {err}"))?
}

#[tauri::command]
async fn mark_read(app: AppHandle, file_id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.mark_read(file_id)
            .map_err(|err| format!("Could not mark file read: {err}"))?;
        drop(db);
        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not mark file read: {err}"))?
}

#[tauri::command]
async fn mark_unread(app: AppHandle, file_id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.mark_unread(file_id)
            .map_err(|err| format!("Could not mark file unread: {err}"))?;
        drop(db);
        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not mark file unread: {err}"))?
}

#[tauri::command]
async fn mark_all_read(app: AppHandle, project_id: Option<i64>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.mark_all_read(project_id)
            .map_err(|err| format!("Could not mark all read: {err}"))?;
        drop(db);
        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(&app);
        Ok(())
    })
    .await
    .map_err(|err| format!("Could not mark all read: {err}"))?
}

#[tauri::command]
async fn get_last_file_meta(app: AppHandle) -> Result<Option<LastFileMeta>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        let Some(raw_id) = db
            .get_raw_setting("last_indexed_file_id")
            .map_err(|err| format!("Could not read last file setting: {err}"))?
        else {
            return Ok(None);
        };
        let Ok(file_id) = raw_id.parse::<i64>() else {
            return Ok(None);
        };
        let Some(target) = db
            .get_file_target(file_id)
            .map_err(|err| format!("Could not look up last file: {err}"))?
        else {
            return Ok(None);
        };
        let project_name = db
            .get_project(target.project_id)
            .ok()
            .flatten()
            .map(|p| p.name)
            .unwrap_or_default();
        drop(db);

        if open_contained_regular_file(&target.canonical_path, Some(&target.project_root), true)
            .is_err()
        {
            return Ok(None);
        }

        Ok(Some(LastFileMeta {
            file_id,
            project_name,
            rel_path: target.rel_path,
        }))
    })
    .await
    .map_err(|err| format!("Could not look up last file: {err}"))?
}

#[tauri::command]
async fn search_files(app: AppHandle, query: String) -> Result<Vec<SearchHit>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.search_files(&query, 40)
            .map_err(|err| format!("Search failed: {err}"))
    })
    .await
    .map_err(|err| format!("Search failed: {err}"))?
}

#[tauri::command]
async fn list_comments(app: AppHandle, file_id: i64) -> Result<Vec<CommentRow>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.list_comments(file_id)
            .map_err(|err| format!("Could not load comments: {err}"))
    })
    .await
    .map_err(|err| format!("Could not load comments: {err}"))?
}

#[tauri::command]
async fn add_comment(
    app: AppHandle,
    file_id: i64,
    quote: String,
    heading: Option<String>,
    line_start: Option<usize>,
    line_end: Option<usize>,
    body: String,
) -> Result<CommentRow, String> {
    if quote.trim().is_empty() {
        return Err("Select text or a line first, then press c to comment.".to_string());
    }
    if body.trim().is_empty() {
        return Err("Enter a comment before saving.".to_string());
    }
    if quote.len() > MAX_COMMENT_TEXT_BYTES {
        return Err("Selected quote is too long (max 16 KB). Select fewer lines.".to_string());
    }
    if body.len() > MAX_COMMENT_TEXT_BYTES {
        return Err("Comment is too long (max 16 KB). Shorten it and try again.".to_string());
    }

    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
        };

        // Read contained file and search anchor outside db.lock().
        let anchor = if heading.is_none() || line_start.is_none() || line_end.is_none() {
            target
                .and_then(|t| read_contained_bytes_for_diff(&t.canonical_path, &t.project_root))
                .and_then(|bytes| find_quote_anchor(&String::from_utf8_lossy(&bytes), &quote))
        } else {
            None
        };

        let (resolved_start, resolved_end, resolved_heading) =
            if let (Some(s), Some(e)) = (line_start, line_end) {
                (
                    Some(s),
                    Some(e),
                    heading.or_else(|| anchor.and_then(|a| a.heading)),
                )
            } else {
                match anchor {
                    Some(a) => (Some(a.line_start), Some(a.line_end), a.heading.or(heading)),
                    None => (line_start, line_end, heading),
                }
            };

        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.add_comment(
            file_id,
            &quote,
            resolved_heading.as_deref(),
            resolved_start,
            resolved_end,
            &body,
        )
        .map_err(|err| format!("Could not save comment: {err}"))
    })
    .await
    .map_err(|err| format!("Could not save comment: {err}"))?
}

#[tauri::command]
async fn set_comment_status(app: AppHandle, comment_id: i64, status: String) -> Result<(), String> {
    let parsed = CommentStatus::parse_strict(&status)
        .ok_or_else(|| "Invalid comment status. Use open, outdated, or resolved.".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.set_comment_status(comment_id, parsed)
            .map_err(|err| format!("Could not update comment: {err}"))
    })
    .await
    .map_err(|err| format!("Could not update comment: {err}"))?
}

#[tauri::command]
async fn delete_comment(app: AppHandle, comment_id: i64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.delete_comment(comment_id)
            .map_err(|err| format!("Could not delete comment: {err}"))
    })
    .await
    .map_err(|err| format!("Could not delete comment: {err}"))?
}

#[tauri::command]
async fn copy_comments_for_agent(app: AppHandle, file_id: i64) -> Result<CopiedFeedback, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (file_path, comments) = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let target = db
                .get_file_target(file_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer indexed. Reopen it first.".to_string())?;
            let comments = db
                .list_comments(file_id)
                .map_err(|err| format!("Could not load comments: {err}"))?;
            (
                target.canonical_path.to_string_lossy().into_owned(),
                comments,
            )
        };

        let active_count = comments
            .iter()
            .filter(|c| c.status != CommentStatus::Resolved)
            .count();
        let text = format_comments_for_agent(&file_path, &comments)
            .ok_or_else(|| "No open comments to copy. Add a comment first.".to_string())?;

        copy_to_clipboard(&text)?;
        Ok(CopiedFeedback {
            count: active_count,
            text,
        })
    })
    .await
    .map_err(|err| format!("Clipboard copy failed: {err}"))?
}

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let mut child = Command::new("/usr/bin/pbcopy")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|err| format!("Could not start pbcopy: {err}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|err| format!("Could not write clipboard text: {err}"))?;
        }
        let status = child
            .wait()
            .map_err(|err| format!("Clipboard copy failed: {err}"))?;
        if !status.success() {
            return Err("Clipboard copy failed. Try again.".to_string());
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let mut clipboard = arboard::Clipboard::new()
            .map_err(|err| format!("Could not open Windows clipboard: {err}"))?;
        clipboard
            .set_text(text.to_string())
            .map_err(|err| format!("Clipboard copy failed: {err}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = text;
        Ok(())
    }
}

#[tauri::command]
async fn get_settings(app: AppHandle) -> Result<AppSettings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.get_settings()
            .map_err(|err| format!("Could not load settings: {err}"))
    })
    .await
    .map_err(|err| format!("Could not load settings: {err}"))?
}

#[tauri::command]
async fn update_settings(app: AppHandle, settings: AppSettings) -> Result<AppSettings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.update_settings(&settings)
            .map_err(|err| format!("Could not save settings: {err}"))
    })
    .await
    .map_err(|err| format!("Could not save settings: {err}"))?
}

#[tauri::command]
async fn open_in_editor(
    app: AppHandle,
    indexed_file_id: Option<i64>,
    session_file_id: Option<u64>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (raw_path, allowed_root) = if let Some(db_id) = indexed_file_id {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            let target = db
                .get_file_target(db_id)
                .map_err(|err| format!("Could not look up file: {err}"))?
                .ok_or_else(|| "File is no longer registered. Reopen it first.".to_string())?;
            (target.canonical_path, Some(target.project_root))
        } else if let Some(fid) = session_file_id {
            let registry = state
                .registry
                .lock()
                .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
            let path = registry
                .canonical_path(FileId(fid))
                .map(Path::to_path_buf)
                .ok_or_else(|| "File is no longer registered. Reopen it first.".to_string())?;
            (path, None)
        } else {
            return Err("Select a file first, then press e to open it in your editor.".to_string());
        };

        // Re-canonicalize and verify target is still a contained Markdown file before launching.
        let (path, _file, _meta) =
            open_contained_regular_file(&raw_path, allowed_root.as_deref(), true)
                .map_err(|err| format!("Cannot open file in editor: {err}"))?;

        let editor = {
            let db = state
                .db
                .lock()
                .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
            db.get_settings()
                .map(|s| s.editor_command)
                .unwrap_or_else(|_| "default".to_string())
        };

        #[cfg(target_os = "windows")]
        let status: std::io::Result<()> = {
            let path_str = path.to_string_lossy();
            let clean_path = md_core::strip_windows_verbatim_prefix(&path_str);
            if clean_path.contains(['\0', '\r', '\n']) {
                return Err("File path contains invalid control characters.".to_string());
            }
            match editor.as_str() {
                "code" | "cursor" | "zed" | "subl" => {
                    // Avoid `cmd /C` completely so NTFS filenames with `&`, `|`, `^`, or `%`
                    // can never be interpreted by cmd.exe.
                    use std::os::windows::process::CommandExt;
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    let exe_name = format!("{}.exe", editor.as_str());
                    let cmd_name = format!("{}.cmd", editor.as_str());
                    Command::new(&exe_name)
                        .creation_flags(CREATE_NO_WINDOW)
                        .arg("--")
                        .arg(&clean_path)
                        .spawn()
                        .or_else(|_| {
                            Command::new(&cmd_name)
                                .creation_flags(CREATE_NO_WINDOW)
                                .arg("--")
                                .arg(&clean_path)
                                .spawn()
                        })
                        .map(|_| ())
                }
                _ => {
                    use tauri_plugin_opener::OpenerExt;
                    app.opener()
                        .open_path(clean_path, None::<&str>)
                        .map_err(|err| std::io::Error::other(err.to_string()))
                }
            }
        };

        #[cfg(not(target_os = "windows"))]
        let status: std::io::Result<()> = match editor.as_str() {
            "code" => Command::new("code").arg("--").arg(&path).spawn(),
            "cursor" => Command::new("cursor").arg("--").arg(&path).spawn(),
            "zed" => Command::new("zed").arg("--").arg(&path).spawn(),
            "subl" => Command::new("subl").arg("--").arg(&path).spawn(),
            _ => {
                #[cfg(target_os = "macos")]
                {
                    Command::new("/usr/bin/open").arg("-t").arg(&path).spawn()
                }
                #[cfg(not(target_os = "macos"))]
                {
                    Command::new("open").arg("-t").arg(&path).spawn()
                }
            }
        }
        .map(|_| ());

        status.map_err(|err| {
            format!("Could not launch editor ({editor}): {err}. Try another editor in Settings.")
        })
    })
    .await
    .map_err(|err| format!("Could not launch editor: {err}"))?
}

#[tauri::command]
async fn get_document(app: AppHandle, file_id: u64) -> Result<RenderedDocument, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let target_id = FileId(file_id);
        let (doc, canonical_path) = {
            let mut registry = state
                .registry
                .lock()
                .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
            let doc = registry
                .render_registered(target_id)
                .map_err(|err| format!("Could not open file: {err}"))?;
            let canonical = registry
                .canonical_path(target_id)
                .map(Path::to_path_buf)
                .ok_or_else(|| "File is no longer registered. Reopen the file.".to_string())?;
            (doc, canonical)
        };

        if let Ok(mut active_idx) = state.active_indexed_file.lock() {
            *active_idx = None;
        }
        activate_single_watch(&app, target_id, &canonical_path)?;
        Ok(doc)
    })
    .await
    .map_err(|err| format!("Could not open file: {err}"))?
}

#[tauri::command]
async fn reload_document(app: AppHandle, file_id: u64) -> Result<ReloadResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut registry = state
            .registry
            .lock()
            .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
        registry
            .reload_if_changed(FileId(file_id))
            .map_err(|err| format!("Could not reload file: {err}"))
    })
    .await
    .map_err(|err| format!("Could not reload file: {err}"))?
}

#[tauri::command]
async fn pick_and_open_markdown(app: AppHandle) -> Result<Option<RenderedDocument>, String> {
    let (tx, rx) = mpsc::channel();
    app.dialog()
        .file()
        .add_filter("Markdown", &["md", "markdown", "mdx"])
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });

    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|err| format!("Could not open file picker: {err}. Try again."))?
        .map_err(|_| "File picker closed unexpectedly. Try again.".to_string())?;

    let Some(file_path) = picked else {
        return Ok(None);
    };

    let path = file_path.into_path().map_err(|err| {
        format!("Selected item is not a local file path: {err}. Pick a local Markdown file.")
    })?;

    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (doc, canonical_path) = {
            let mut registry = state
                .registry
                .lock()
                .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
            let doc = registry
                .open_file(&path)
                .map_err(|err| format!("Could not open file: {err}"))?;
            let canonical = registry
                .canonical_path(FileId(doc.file_id))
                .map(Path::to_path_buf)
                .ok_or_else(|| "File registration failed. Try again.".to_string())?;
            (doc, canonical)
        };

        if let Ok(mut active_idx) = state.active_indexed_file.lock() {
            *active_idx = None;
        }
        activate_single_watch(&app, FileId(doc.file_id), &canonical_path)?;
        Ok(Some(doc))
    })
    .await
    .map_err(|err| format!("Could not open file: {err}"))?
}

#[cfg(debug_assertions)]
#[tauri::command]
fn open_security_fixture(app: AppHandle) -> Result<RenderedDocument, String> {
    let state = app.state::<AppState>();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("fixtures")
        .join("evil.md");
    let (doc, canonical_path) = {
        let mut registry = state
            .registry
            .lock()
            .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
        let doc = registry
            .open_file(&path)
            .map_err(|err| format!("Could not open fixtures/evil.md: {err}"))?;
        let canonical = registry
            .canonical_path(FileId(doc.file_id))
            .map(Path::to_path_buf)
            .ok_or_else(|| "Fixture registration failed. Try again.".to_string())?;
        (doc, canonical)
    };

    if let Ok(mut active_idx) = state.active_indexed_file.lock() {
        *active_idx = None;
    }
    let _ = activate_single_watch(&app, FileId(doc.file_id), &canonical_path);
    Ok(doc)
}

#[cfg(not(debug_assertions))]
#[tauri::command]
fn open_security_fixture(_app: AppHandle) -> Result<RenderedDocument, String> {
    Err(
        "Fixture shortcut is available only in development builds. Use Open file instead."
            .to_string(),
    )
}

#[tauri::command]
async fn read_local_image(app: AppHandle, file_id: u64, image_id: usize) -> Result<String, String> {
    let target = {
        let state = app.state::<AppState>();
        let registry = state
            .registry
            .lock()
            .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
        registry
            .local_image_target(FileId(file_id), image_id)
            .map_err(|err| format!("Image unavailable: {err}"))?
    };

    tauri::async_runtime::spawn_blocking(move || target.load_data_uri())
        .await
        .map_err(|err| format!("Image load failed: {err}. Reload the file."))?
        .map_err(|err| format!("Image unavailable: {err}"))
}

#[tauri::command]
fn prepare_external_link(url: String) -> Result<ExternalUrlInfo, String> {
    validate_external_url_info(&url).map_err(|err| err.to_string())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let validated = validate_external_url(&url).map_err(|err| err.to_string())?;
    tauri_plugin_opener::open_url(&validated, None::<&str>)
        .map_err(|err| format!("Could not open link in default browser: {err}."))
}

fn read_contained_bytes_for_diff(path: &Path, project_root: &Path) -> Option<Vec<u8>> {
    read_file_bytes_contained(path, Some(project_root), true, MAX_RENDER_BYTES as u64)
        .ok()
        .flatten()
        .map(|(_, bytes)| bytes)
}

fn claude_plans_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .home_dir()
        .ok()
        .map(|home| home.join(".claude").join("plans"))
}

fn add_folder_inner(app: &AppHandle, path: &Path) -> Result<ProjectSummary, String> {
    let state = app.state::<AppState>();
    let (record, _created) = {
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.add_or_get_project(path)
            .map_err(|err| format!("Could not add folder: {err}"))?
    };

    if !record.muted
        && let Ok(mut guard) = state.project_watcher.lock()
        && let Some(watcher) = guard.as_mut()
    {
        let _ = watcher.add_root(record.id, &record.root);
    }

    spawn_project_scan(app.clone(), record.id);

    let summary = ProjectSummary {
        id: record.id,
        name: record.name,
        initial_scan_completed: record.initial_scan_completed,
        muted: record.muted,
        unread_count: 0,
        changed_count: 0,
        total_count: 0,
    };
    let _ = app.emit("inbox-updated", ());
    Ok(summary)
}

fn enqueue_folder_imports(app: &AppHandle, items: Vec<(String, PathBuf)>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let queue = state.import_queue.clone();
    let cancel_flag = state.import_cancel.clone();
    let should_spawn = {
        let mut guard = queue
            .lock()
            .map_err(|_| "Import queue lock failed. Restart the app.".to_string())?;
        guard.enqueue(items, &cancel_flag)
    };
    if !should_spawn {
        return Ok(());
    }

    let app_for_work = app.clone();
    let app_for_emit = app.clone();
    spawn_import_worker(
        queue,
        cancel_flag,
        move |_name, path| process_import_item(&app_for_work, path),
        move |payload| {
            let _ = app_for_emit.emit("folder-import-progress", payload);
        },
    )?;
    Ok(())
}

fn process_import_item(app: &AppHandle, path: &Path) -> ImportItemOutcome {
    let canonical = match std::fs::canonicalize(path) {
        Ok(p) => p,
        Err(err) => return ImportItemOutcome::Failed(format!("Could not open folder: {err}")),
    };
    if !canonical.is_dir() {
        return ImportItemOutcome::Failed("Path is not a folder.".to_string());
    }

    let state = app.state::<AppState>();
    let existing = match state.db.lock() {
        Ok(db) => match db.list_project_records() {
            Ok(records) => records
                .into_iter()
                .map(|r| (r.root, r.name))
                .collect::<Vec<_>>(),
            Err(err) => {
                return ImportItemOutcome::Failed(format!("Could not read projects: {err}"));
            }
        },
        Err(_) => return ImportItemOutcome::Failed("Database lock failed.".to_string()),
    };
    if let Some(reason) = check_folder_conflict(&canonical, &existing, &[]) {
        return ImportItemOutcome::Skipped(reason.message());
    }

    let (record, created) = match state.db.lock() {
        Ok(db) => match db.add_or_get_project(&canonical) {
            Ok(res) => res,
            Err(err) => return ImportItemOutcome::Failed(format!("Could not add folder: {err}")),
        },
        Err(_) => return ImportItemOutcome::Failed("Database lock failed.".to_string()),
    };
    if !created {
        return ImportItemOutcome::Skipped("Already added".to_string());
    }

    if !record.muted
        && let Ok(mut guard) = state.project_watcher.lock()
        && let Some(watcher) = guard.as_mut()
    {
        let _ = watcher.add_root(record.id, &record.root);
    }

    if let Err(err) = scan_project_sync(app, record.id, false) {
        // Remove the newly inserted DB row and watcher so Retry can run cleanly.
        if let Ok(mut guard) = state.project_watcher.lock()
            && let Some(watcher) = guard.as_mut()
        {
            watcher.remove_root(record.id);
        }
        if let Ok(db) = state.db.lock() {
            let _ = db.remove_project(record.id);
        }
        let _ = app.emit("inbox-updated", ());
        return ImportItemOutcome::Failed(err);
    }

    ImportItemOutcome::Added
}

fn spawn_project_scan(app: AppHandle, project_id: i64) {
    thread::Builder::new()
        .name(format!("scan-project-{project_id}"))
        .spawn(move || {
            let _ = scan_project_sync(&app, project_id, true);
        })
        .ok();
}

fn scan_project_sync(
    app: &AppHandle,
    project_id: i64,
    emit_error_banner: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let Ok(mut coord) = state.scan_coord.lock() else {
            return Err("Scanner lock failed. Restart the app.".to_string());
        };
        if !coord.scanning.insert(project_id) {
            return Ok(());
        }
    }

    let prep = state.db.lock().ok().and_then(|db| {
        let project = db.get_project(project_id).ok()??;
        let existing = db.existing_files_map(project_id).ok()?;
        Some((project, existing))
    });

    let mut changed_events: Vec<IndexedFileChangedPayload> = Vec::new();
    let mut scan_err: Option<String> = None;
    if let Some((project, existing)) = prep {
        let mark_all_read = !project.initial_scan_completed;
        match collect_scan_entries(&project.root, &existing) {
            Ok(entries) => {
                let seen_paths: HashSet<&Path> =
                    entries.iter().map(|e| e.canonical_path.as_path()).collect();
                let scan_out = state.db.lock().ok().and_then(|mut db| {
                    let (_stats, _changed_paths) = db
                        .apply_scan_batch_with_existing(
                            project_id,
                            &existing,
                            &entries,
                            mark_all_read,
                            true,
                            mark_all_read,
                        )
                        .ok()?;
                    let mut diff_lookup: Vec<(i64, PathBuf, Vec<u8>)> = Vec::new();
                    for e in &entries {
                        let Some(prev) = existing.get(&e.canonical_path) else {
                            continue;
                        };
                        if !mark_all_read
                            && (prev.current_hash != e.current_hash || prev.missing)
                            && let Some(fid) = db
                                .find_file_id_by_path(project_id, &e.canonical_path)
                                .ok()
                                .flatten()
                        {
                            changed_events.push(IndexedFileChangedPayload {
                                file_id: fid,
                                missing: false,
                            });
                            if prev.current_hash != e.current_hash
                                && let Some(snap) = db.get_snapshot(fid).ok().flatten()
                            {
                                diff_lookup.push((fid, e.canonical_path.clone(), snap));
                            }
                        }
                    }
                    for (path, meta) in &existing {
                        if !meta.missing
                            && !seen_paths.contains(path.as_path())
                            && let Some(fid) =
                                db.find_file_id_by_path(project_id, path).ok().flatten()
                        {
                            changed_events.push(IndexedFileChangedPayload {
                                file_id: fid,
                                missing: true,
                            });
                        }
                    }
                    let pending_search = db.pending_search_docs(project_id).unwrap_or_default();
                    Some((diff_lookup, pending_search))
                });

                if let Some((diff_lookup, pending_search)) = scan_out {
                    // Compute diff stats off-lock with containment checks.
                    let diff_updates: Vec<(i64, usize, usize)> = diff_lookup
                        .into_iter()
                        .filter_map(|(fid, path, snap)| {
                            let bytes = read_contained_bytes_for_diff(&path, &project.root)?;
                            let (added, removed) = diff_stats(&snap, &bytes);
                            Some((fid, added, removed))
                        })
                        .collect();

                    // Read pending search docs off-lock with containment checks and compute triage/provenance.
                    let mut triage_updates = Vec::with_capacity(pending_search.len());
                    let mut prov_updates = Vec::with_capacity(pending_search.len());
                    let search_batch: Vec<(i64, String, String, String)> = pending_search
                        .into_iter()
                        .map(|(fid, root, file_name, rel_path, path)| {
                            let content = read_contained_bytes_for_diff(&path, &root)
                                .map(|b| String::from_utf8_lossy(&b).into_owned())
                                .unwrap_or_default();
                            if !content.is_empty() {
                                let t = classify_document(&rel_path, &content, None);
                                triage_updates.push((fid, t.level, t.reason));
                                let content_hash = blake3_hex(content.as_bytes());
                                if let Some(prov) =
                                    infer_provenance_for_file(&root, &project.name, &path, None)
                                {
                                    prov_updates.push((fid, prov, content_hash));
                                }
                            }
                            (fid, file_name, rel_path, content)
                        })
                        .collect();

                    // Record offline changes / baseline versions in history (1 version per file).
                    if let Ok(mut hist_guard) = state.history.lock()
                        && let Some(store) = hist_guard.as_mut()
                        && store.is_enabled().unwrap_or(false)
                    {
                        for e in &entries {
                            let prev = existing.get(&e.canonical_path);
                            let is_new_or_changed = match prev {
                                None => true,
                                Some(p) => p.current_hash != e.current_hash,
                            };
                            if is_new_or_changed
                                && let Some(bytes) =
                                    read_contained_bytes_for_diff(&e.canonical_path, &project.root)
                            {
                                if prev.is_none() {
                                    let _ = store.record_baseline_if_missing(
                                        &e.canonical_path,
                                        &bytes,
                                        mark_all_read,
                                    );
                                } else {
                                    let _ = store.record_version(
                                        &e.canonical_path,
                                        &bytes,
                                        VersionSource::Outside,
                                        mark_all_read,
                                    );
                                }
                            }
                        }
                    }

                    if (!diff_updates.is_empty()
                        || !search_batch.is_empty()
                        || !triage_updates.is_empty()
                        || !prov_updates.is_empty())
                        && let Ok(db) = state.db.lock()
                    {
                        for (fid, added, removed) in diff_updates {
                            let _ = db.set_file_diff_counts(fid, added, removed);
                        }
                        let _ = db.upsert_search_docs_batch(&search_batch);
                        for (fid, level, reason) in triage_updates {
                            let _ = db.set_file_triage_auto(fid, level, reason.as_deref());
                        }
                        for (fid, prov, hash) in prov_updates {
                            let _ = db.upsert_provenance(fid, &prov, Some(&hash));
                        }
                    }
                    if let Ok(db) = state.db.lock() {
                        recompute_project_stacks(&db, project_id);
                    }
                } else {
                    scan_err = Some(format!(
                        "Could not save scan results for '{}'.",
                        project.name
                    ));
                }
            }
            Err(err) => {
                let msg = format!("Could not scan folder '{}': {err}", project.name);
                if emit_error_banner {
                    queue_or_emit_error(app, msg.clone());
                }
                scan_err = Some(msg);
            }
        }
    }

    let buffered = {
        if let Ok(mut coord) = state.scan_coord.lock() {
            coord.scanning.remove(&project_id);
            coord.buffered.remove(&project_id).unwrap_or_default()
        } else {
            Vec::new()
        }
    };

    // Re-process any events that arrived during the scan so real edits aren't lost.
    for path in buffered {
        process_project_fs_event(app, project_id, &path);
    }

    for payload in changed_events {
        let _ = app.emit("indexed-file-changed", payload);
    }
    let _ = app.emit("inbox-updated", ());
    sync_dock_badge(app);

    match scan_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

fn process_project_fs_event(app: &AppHandle, project_id: i64, changed_path: &Path) {
    let state = app.state::<AppState>();
    {
        let Ok(mut coord) = state.scan_coord.lock() else {
            return;
        };
        if coord.scanning.contains(&project_id) {
            let entry = coord.buffered.entry(project_id).or_default();
            if entry.len() < 1024 {
                entry.push(changed_path.to_path_buf());
            }
            return;
        }
    }

    let lookup = state.db.lock().ok().and_then(|db| {
        let project = db.get_project(project_id).ok()??;
        if project.muted {
            return None;
        }
        let existing = db
            .find_existing_file_meta(project_id, changed_path)
            .ok()
            .flatten();
        Some((project, existing))
    });

    let Some((project, existing)) = lookup else {
        return;
    };

    let mark_read_if_new = !project.initial_scan_completed;
    let changed_event: Option<IndexedFileChangedPayload> =
        match scan_single_file(&project.root, changed_path, existing.as_ref()) {
            Ok(Some(entry)) => {
                // Change #3: clear and ignore only if disk hash matches what our app wrote.
                let is_self_write = state
                    .last_app_written_hash
                    .lock()
                    .ok()
                    .map(|mut map| {
                        consume_if_self_write(&mut map, &entry.canonical_path, &entry.current_hash)
                    })
                    .unwrap_or(false);
                if is_self_write {
                    return;
                }

                let upserted = state.db.lock().ok().and_then(|db| {
                    db.upsert_watched_file(project_id, &entry, mark_read_if_new)
                        .ok()
                });
                if let Some((file_id, true)) = upserted {
                    if !mark_read_if_new
                        && let Some(new_bytes) =
                            read_contained_bytes_for_diff(&entry.canonical_path, &project.root)
                    {
                        if let Ok(mut hist_guard) = state.history.lock()
                            && let Some(store) = hist_guard.as_mut()
                        {
                            let _ = store.record_version(
                                &entry.canonical_path,
                                &new_bytes,
                                VersionSource::Outside,
                                false,
                            );
                        }

                        let new_text = String::from_utf8_lossy(&new_bytes).into_owned();
                        let triage = classify_document(&entry.rel_path, &new_text, None);
                        let inferred_prov = infer_provenance_for_file(
                            &project.root,
                            &project.name,
                            &entry.canonical_path,
                            None,
                        );
                        let snapshot = state
                            .db
                            .lock()
                            .ok()
                            .and_then(|db| db.get_snapshot(file_id).ok().flatten());
                        let computed_diff = snapshot.map(|s| diff_stats(&s, &new_bytes));
                        if let Ok(db) = state.db.lock() {
                            if let Some((added, removed)) = computed_diff {
                                let _ = db.set_file_diff_counts(file_id, added, removed);
                            }
                            let _ = db.reanchor_comments(file_id, &new_text);
                            let _ = db.set_file_triage_auto(
                                file_id,
                                triage.level,
                                triage.reason.as_deref(),
                            );
                            if let Some(prov) = &inferred_prov {
                                let _ =
                                    db.upsert_provenance(file_id, prov, Some(&entry.current_hash));
                            }
                            let _ = db.upsert_search_doc(
                                file_id,
                                &entry.file_name,
                                &entry.rel_path,
                                &new_text,
                            );
                            recompute_project_stacks(&db, project_id);
                        }
                    }
                    Some(IndexedFileChangedPayload {
                        file_id,
                        missing: false,
                    })
                } else {
                    None
                }
            }
            Ok(None) => state.db.lock().ok().and_then(|db| {
                let marked = db.mark_path_missing(project_id, changed_path).ok()?;
                if !marked {
                    return None;
                }
                let fid = db
                    .find_file_id_by_path(project_id, changed_path)
                    .ok()
                    .flatten()?;
                recompute_project_stacks(&db, project_id);
                Some(IndexedFileChangedPayload {
                    file_id: fid,
                    missing: true,
                })
            }),
            Err(_) => None,
        };

    if let Some(payload) = changed_event {
        let _ = app.emit("indexed-file-changed", payload);
        let _ = app.emit("inbox-updated", ());
        sync_dock_badge(app);
    }
}

fn activate_single_watch(
    app: &AppHandle,
    file_id: FileId,
    canonical_path: &Path,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    if let Ok(mut active) = state.active_session_file.lock() {
        *active = Some(file_id);
    }

    if let Ok(mut guard) = state.single_watcher.lock() {
        if guard.is_none() {
            let app_handle = app.clone();
            let watcher = SingleFileWatcher::new(DEFAULT_DEBOUNCE, move |changed_path| {
                let st = app_handle.state::<AppState>();
                let active_id = st.active_session_file.lock().ok().and_then(|g| *g);
                let Some(active_id) = active_id else {
                    return;
                };
                let matches = st
                    .registry
                    .lock()
                    .ok()
                    .and_then(|reg| reg.canonical_path(active_id).map(|p| p == changed_path))
                    .unwrap_or(false);
                if matches {
                    let _ = app_handle.emit(
                        "file-changed",
                        FileEventPayload {
                            file_id: active_id.0,
                        },
                    );
                }
            })
            .map_err(|err| format!("Could not start live reload watcher: {err}"))?;
            *guard = Some(watcher);
        }

        if let Some(watcher) = guard.as_mut() {
            watcher
                .watch_file(canonical_path)
                .map_err(|err| format!("Could not watch folder for live reload: {err}"))?;
        }
    }
    Ok(())
}

fn sync_dock_badge(app: &AppHandle) {
    let count = app
        .state::<AppState>()
        .db
        .lock()
        .ok()
        .and_then(|db| db.inbox_count().ok())
        .unwrap_or(0);
    let badge = if count > 0 { Some(count) } else { None };
    let app_for_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_for_main.get_webview_window("main") {
            let _ = window.set_badge_count(badge);
        }
    });
}

fn save_window_size(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Ok(phys) = window.inner_size() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let width = (phys.width as f64 / scale).round().clamp(560.0, 4000.0) as u32;
    let height = (phys.height as f64 / scale).round().clamp(420.0, 3000.0) as u32;
    if let Ok(db) = app.state::<AppState>().db.lock() {
        let _ = db.set_raw_setting("window_width", &width.to_string());
        let _ = db.set_raw_setting("window_height", &height.to_string());
    }
}

fn restore_window_size(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let dims = app.state::<AppState>().db.lock().ok().and_then(|db| {
        let w = db
            .get_raw_setting("window_width")
            .ok()??
            .parse::<f64>()
            .ok()?;
        let h = db
            .get_raw_setting("window_height")
            .ok()??
            .parse::<f64>()
            .ok()?;
        Some((w.clamp(560.0, 4000.0), h.clamp(420.0, 3000.0)))
    });
    if let Some((w, h)) = dims {
        let _ = window.set_size(LogicalSize::new(w, h));
    }
}

fn focus_main_window(app: &AppHandle) {
    let app_for_main = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = app_for_main.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    });
}

fn queue_or_emit_error(app: &AppHandle, message: String) {
    let state = app.state::<AppState>();
    if state.frontend_ready.load(Ordering::SeqCst) {
        let _ = app.emit("open-error", message);
    } else if let Ok(mut errs) = state.pending_errors.lock()
        && errs.len() < MAX_PENDING_ITEMS
    {
        errs.push(message);
    }
}

fn handle_incoming_path_async(app: AppHandle, path: PathBuf) {
    thread::Builder::new()
        .name("incoming-file-open".to_string())
        .spawn(move || {
            let state = app.state::<AppState>();
            let result = {
                let Ok(mut registry) = state.registry.lock() else {
                    queue_or_emit_error(
                        &app,
                        "Internal state lock failed. Restart the app.".to_string(),
                    );
                    return;
                };
                registry.register_path(&path)
            };

            match result {
                Ok(file_id) => {
                    if state.frontend_ready.load(Ordering::SeqCst) {
                        let _ = app.emit("file-opened", FileEventPayload { file_id: file_id.0 });
                    } else if let Ok(mut pending) = state.pending_opens.lock()
                        && pending.len() < MAX_PENDING_ITEMS
                    {
                        pending.push(file_id.0);
                    }
                    focus_main_window(&app);
                }
                Err(err) => {
                    queue_or_emit_error(&app, format!("Could not open file: {err}"));
                    focus_main_window(&app);
                }
            }
        })
        .ok();
}

fn build_app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let pkg_info = app.package_info();
    let config = app.config();
    let about_metadata = AboutMetadata {
        name: Some(pkg_info.name.clone()),
        version: Some(pkg_info.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        authors: config.bundle.publisher.clone().map(|p| vec![p]),
        ..Default::default()
    };

    let close_pane = MenuItem::with_id(
        app,
        "close-focused-pane",
        "Close Pane",
        true,
        Some("CmdOrCtrl+W"),
    )?;

    let window_menu = Submenu::with_id_and_items(
        app,
        WINDOW_SUBMENU_ID,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
        ],
    )?;

    let help_menu = Submenu::with_id_and_items(
        app,
        HELP_SUBMENU_ID,
        "Help",
        true,
        &[
            &MenuItem::with_id(app, "open-guide", "Open Guide", true, None::<&str>)?,
            #[cfg(not(target_os = "macos"))]
            &PredefinedMenuItem::separator(app)?,
            #[cfg(not(target_os = "macos"))]
            &PredefinedMenuItem::about(app, None, Some(about_metadata.clone()))?,
        ],
    )?;

    Menu::with_items(
        app,
        &[
            #[cfg(target_os = "macos")]
            &Submenu::with_items(
                app,
                pkg_info.name.clone(),
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(about_metadata))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::services(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &PredefinedMenuItem::show_all(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::quit(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "File",
                true,
                &[
                    &close_pane,
                    #[cfg(not(target_os = "macos"))]
                    &PredefinedMenuItem::quit(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &PredefinedMenuItem::undo(app, None)?,
                    &PredefinedMenuItem::redo(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::cut(app, None)?,
                    &PredefinedMenuItem::copy(app, None)?,
                    &PredefinedMenuItem::paste(app, None)?,
                    &PredefinedMenuItem::select_all(app, None)?,
                ],
            )?,
            #[cfg(target_os = "macos")]
            &Submenu::with_items(
                app,
                "View",
                true,
                &[&PredefinedMenuItem::fullscreen(app, None)?],
            )?,
            &window_menu,
            &help_menu,
        ],
    )
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // Single-instance MUST be registered first on Windows so double-clicked .md files
    // route into the existing window instead of spawning a second process.
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        for arg in argv.into_iter().skip(1) {
            let p = PathBuf::from(&arg);
            if p.is_file() && is_markdown_path(&p) {
                handle_incoming_path_async(app.clone(), p);
            }
        }
    }));

    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_path = data_dir.join("index.db");
            let db = Database::open(&db_path)?;
            let projects = db.list_project_records().unwrap_or_default();

            let history_path = data_dir.join("history.db");
            let (history_store, history_error) = match HistoryStore::open(&history_path) {
                Ok(store) => (Some(store), None),
                Err(err) => (
                    None,
                    Some(format!(
                        "History database damaged or unreadable ({err}). Files still open normally; history is paused."
                    )),
                ),
            };

            let (event_tx, event_rx) = mpsc::channel::<ProjectFsEvent>();
            let app_for_worker = app.handle().clone();
            thread::Builder::new()
                .name("project-event-worker".to_string())
                .spawn(move || {
                    while let Ok(event) = event_rx.recv() {
                        process_project_fs_event(&app_for_worker, event.project_id, &event.path);
                    }
                })
                .ok();

            let mut project_watcher =
                ProjectWatcher::new(DEFAULT_DEBOUNCE, move |event: ProjectFsEvent| {
                    let _ = event_tx.send(event);
                })
                .ok();

            if let Some(watcher) = project_watcher.as_mut() {
                for project in &projects {
                    if !project.muted && project.root.is_dir() {
                        let _ = watcher.add_root(project.id, &project.root);
                    }
                }
            }

            #[cfg(unix)]
            let ipc_server_state = match ipc_server::start(app.handle().clone(), data_dir.clone()) {
                Ok(s) => Some(s),
                Err(err) => {
                    eprintln!("IPC server disabled: {err}");
                    None
                }
            };

            app.manage(context_menu::ContextMenuState::default());
            app.manage(AppState {
                single_watcher: Mutex::new(None),
                project_watcher: Mutex::new(project_watcher),
                db: Arc::new(Mutex::new(db)),
                history: Mutex::new(history_store),
                history_error: Mutex::new(history_error),
                last_app_written_hash: Mutex::new(HashMap::new()),
                registry: Mutex::new(FileRegistry::new()),
                pending_opens: Mutex::new(Vec::new()),
                pending_errors: Mutex::new(Vec::new()),
                frontend_ready: AtomicBool::new(false),
                active_session_file: Mutex::new(None),
                active_indexed_file: Mutex::new(None),
                scan_coord: Mutex::new(ScanCoord::default()),
                import_queue: Arc::new(Mutex::new(ImportQueueState::default())),
                import_cancel: Arc::new(AtomicBool::new(false)),
                session_baselines: Mutex::new(BaselineCache::default()),
                symbol_indexes: Arc::new(Mutex::new(HashMap::new())),
                reality_gen: Arc::new(Mutex::new(HashMap::new())),
                #[cfg(unix)]
                ipc_server: Mutex::new(ipc_server_state),
            });

            restore_window_size(app.handle());
            sync_dock_badge(app.handle());
            window_blur::set_app_icon_theme(false);

            if let Some(window) = app.get_webview_window("main") {
                let _ = window_blur::current_corner_radius(&window);
            }

            if let Ok(menu) = build_app_menu(app.handle()) {
                let _ = app.set_menu(menu);
            }

            // Reconcile existing watched folders off the main thread at startup.
            for project in projects {
                if !project.muted && project.root.is_dir() {
                    spawn_project_scan(app.handle().clone(), project.id);
                }
            }
            // Change #4: backfill baseline versions for any indexed file with no history yet.
            spawn_history_backfill(app.handle().clone());

            // On Windows, cold-start .md file associations arrive via command-line arguments.
            #[cfg(target_os = "windows")]
            {
                for arg in std::env::args().skip(1) {
                    let p = PathBuf::from(&arg);
                    if p.is_file() && is_markdown_path(&p) {
                        handle_incoming_path_async(app.handle().clone(), p);
                    }
                }
            }

            Ok(())
        })
        .on_menu_event(|app, event| {
            let raw_id = event.id().as_ref();
            if context_menu::handle_menu_event(app, raw_id) {
                return;
            }
            match raw_id {
                "open-guide" => {
                    let _ = app.emit("open-guide", ());
                }
                "close-focused-pane" => {
                    let _ = app.emit("close-focused-pane", ());
                }
                _ => {}
            }
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                WindowEvent::CloseRequested { .. } => {
                    save_window_size(app);
                }
                WindowEvent::Focused(true) => {
                    window_blur::sync_app_icon_on_focus();
                }
                WindowEvent::Resized(_) => {
                    if let Some(w) = app.get_webview_window("main")
                        && let Some(radius) = window_blur::handle_window_resized(&w)
                    {
                        let _ = app.emit("window-corner-radius", radius);
                    }
                }
                WindowEvent::DragDrop(drag_event) => match drag_event {
                    DragDropEvent::Enter { .. } => {
                        let _ = app.emit("drag-state", true);
                    }
                    DragDropEvent::Leave => {
                        let _ = app.emit("drag-state", false);
                    }
                    DragDropEvent::Drop { paths, .. } => {
                        let _ = app.emit("drag-state", false);
                        if let Some(md_path) = paths.iter().find(|p| is_markdown_path(p)) {
                            handle_incoming_path_async(app.clone(), md_path.clone());
                        } else if !paths.is_empty() {
                            queue_or_emit_error(
                                app,
                                "Unsupported dropped item. Drop a .md, .markdown, or .mdx file."
                                    .to_string(),
                            );
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_file_source,
            render_preview_markdown,
            save_file,
            get_history_status,
            set_history_enabled,
            list_file_versions,
            delete_file_history,
            delete_all_history,
            get_version_content,
            get_compare_cards,
            restore_version,
            get_demo_state,
            try_demo,
            remove_demo,
            get_appearance_capabilities,
            toggle_window_zoom,
            set_window_appearance,
            set_app_icon_theme,
            is_dev_mode,
            has_claude_plans_folder,
            take_pending_opens,
            list_inbox,
            list_changes_timeline,
            list_all_files,
            list_projects,
            list_project_files,
            add_project_folders,
            pick_import_parent,
            cancel_import_discovery,
            start_folder_import,
            cancel_folder_import,
            retry_failed_imports,
            add_claude_plans_folder,
            toggle_project_muted,
            remove_project,
            open_indexed_file,
            toggle_task_checkbox,
            set_file_archived,
            set_file_pinned,
            set_file_triage_override,
            set_file_tags,
            list_all_tags,
            get_file_provenance,
            check_file_reality,
            export_document_html,
            export_document_pdf,
            get_section_diff,
            revert_diff_hunk,
            get_active_review,
            submit_review_decision,
            get_cli_status,
            install_cli_symlink,
            print_document,
            resolve_relative_link,
            mark_pane_visible_read,
            get_open_panes,
            save_open_panes,
            reveal_in_finder,
            copy_path,
            get_indexed_diff,
            reload_indexed_document,
            search_files,
            list_comments,
            add_comment,
            set_comment_status,
            delete_comment,
            copy_comments_for_agent,
            mark_reviewed,
            mark_read,
            mark_unread,
            mark_all_read,
            get_last_file_meta,
            get_settings,
            update_settings,
            open_in_editor,
            get_document,
            reload_document,
            pick_and_open_markdown,
            open_security_fixture,
            read_local_image,
            prepare_external_link,
            open_external_url,
            context_menu::show_context_menu,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            save_window_size(app_handle);
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if let tauri::RunEvent::Opened { urls } = event {
            for url in urls {
                match url.to_file_path() {
                    Ok(path) => handle_incoming_path_async(app_handle.clone(), path),
                    Err(()) => queue_or_emit_error(
                        app_handle,
                        "Could not open URL as a local file. Pass a local Markdown file."
                            .to_string(),
                    ),
                }
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        let _ = (app_handle, event);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use md_core::FileStatus;
    use md_core::db::ScannedEntry;

    fn entry(path: &Path, name: &str, bytes: &[u8]) -> ScannedEntry {
        ScannedEntry {
            canonical_path: path.to_path_buf(),
            rel_path: name.to_string(),
            file_name: name.to_string(),
            size: bytes.len() as u64,
            mtime_secs: 100,
            mtime_nanos: 0,
            current_hash: blake3_hex(bytes),
        }
    }

    #[test]
    fn sanitize_open_panes_dedups_caps_and_filters() {
        let valid: HashSet<i64> = (1..=20).collect();
        let raw = OpenPanesState {
            file_ids: vec![
                2, 99, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18,
            ],
            focused_file_id: Some(18),
            minimized_file_ids: vec![3, 18, 99, 3, 12],
        };
        let clean = sanitize_open_panes(raw, &valid);
        assert_eq!(
            clean.file_ids,
            vec![2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
        // 18 was truncated by MAX_OPEN_PANES (15), so focus falls back to first valid pane.
        assert_eq!(clean.focused_file_id, Some(2));
        // Minimized keeps only deduplicated IDs present in final file_ids.
        assert_eq!(clean.minimized_file_ids, vec![3, 12]);

        let kept_focus = sanitize_open_panes(
            OpenPanesState {
                file_ids: vec![4, 5],
                focused_file_id: Some(5),
                minimized_file_ids: vec![4],
            },
            &valid,
        );
        assert_eq!(kept_focus.focused_file_id, Some(5));
        assert_eq!(kept_focus.minimized_file_ids, vec![4]);

        let empty = sanitize_open_panes(
            OpenPanesState {
                file_ids: vec![999],
                focused_file_id: Some(999),
                minimized_file_ids: vec![999],
            },
            &valid,
        );
        assert!(empty.file_ids.is_empty());
        assert_eq!(empty.focused_file_id, None);
        assert!(empty.minimized_file_ids.is_empty());
    }

    #[test]
    fn open_with_mark_read_false_and_mark_pane_visible_read() {
        let db = Database::open_in_memory().unwrap();
        let dir = std::env::temp_dir().join(format!("pane-read-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let new_path = dir.join("new.md");
        let changed_path = dir.join("changed.md");
        let clean_path = dir.join("clean.md");
        std::fs::write(&new_path, b"# New\n").unwrap();
        std::fs::write(&changed_path, b"# V1\n").unwrap();
        std::fs::write(&clean_path, b"# Clean\n").unwrap();

        let (project, _) = db.add_or_get_project(&dir).unwrap();
        let canon_new = std::fs::canonicalize(&new_path).unwrap();
        let canon_changed = std::fs::canonicalize(&changed_path).unwrap();
        let canon_clean = std::fs::canonicalize(&clean_path).unwrap();

        let (new_id, _) = db
            .upsert_watched_file(project.id, &entry(&canon_new, "new.md", b"# New\n"), false)
            .unwrap();
        let (changed_id, _) = db
            .upsert_watched_file(
                project.id,
                &entry(&canon_changed, "changed.md", b"# V1\n"),
                true,
            )
            .unwrap();
        db.save_snapshot(changed_id, b"# V1\n").unwrap();
        let (clean_id, _) = db
            .upsert_watched_file(
                project.id,
                &entry(&canon_clean, "clean.md", b"# Clean\n"),
                true,
            )
            .unwrap();
        db.save_snapshot(clean_id, b"# Clean\n").unwrap();

        // Background open with mark_read = false keeps brand-new file unread with no snapshot.
        apply_open_read_state(&db, new_id, None, Some(b"# New\n"), None, false, false).unwrap();
        assert_eq!(
            db.list_project_files(project.id)
                .unwrap()
                .iter()
                .find(|r| r.id == new_id)
                .unwrap()
                .status,
            FileStatus::Unread
        );
        assert!(db.get_snapshot(new_id).unwrap().is_none());

        // Becoming visible marks new file read and saves its initial snapshot.
        assert!(mark_pane_visible_read_in_db(&db, new_id, Some(b"# New\n")).unwrap());
        assert_eq!(
            db.list_project_files(project.id)
                .unwrap()
                .iter()
                .find(|r| r.id == new_id)
                .unwrap()
                .status,
            FileStatus::Read
        );
        assert_eq!(
            db.get_snapshot(new_id).unwrap().as_deref(),
            Some(b"# New\n".as_slice())
        );

        // Changed file (snapshot differs) stays Changed when mark_pane_visible_read runs.
        std::fs::write(&changed_path, b"# V2\n").unwrap();
        db.upsert_watched_file(
            project.id,
            &entry(&canon_changed, "changed.md", b"# V2\n"),
            false,
        )
        .unwrap();
        assert!(!mark_pane_visible_read_in_db(&db, changed_id, Some(b"# V2\n")).unwrap());
        assert_eq!(
            db.list_project_files(project.id)
                .unwrap()
                .iter()
                .find(|r| r.id == changed_id)
                .unwrap()
                .status,
            FileStatus::Changed
        );
        assert_eq!(
            db.get_snapshot(changed_id).unwrap().as_deref(),
            Some(b"# V1\n".as_slice())
        );

        // Unchanged file whose snapshot matches current bytes is marked read without overwriting snapshot.
        db.mark_unread(clean_id).unwrap();
        assert!(mark_pane_visible_read_in_db(&db, clean_id, Some(b"# Clean\n")).unwrap());
        assert_eq!(
            db.list_project_files(project.id)
                .unwrap()
                .iter()
                .find(|r| r.id == clean_id)
                .unwrap()
                .status,
            FileStatus::Read
        );
        assert_eq!(
            db.get_snapshot(clean_id).unwrap().as_deref(),
            Some(b"# Clean\n".as_slice())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_settings_json_defaults_new_fields() {
        let legacy: AppSettings =
            serde_json::from_str(r#"{"sidebarWidth":300,"fontSize":19,"editorCommand":"zed"}"#)
                .unwrap();
        assert_eq!(legacy.sidebar_width, 300);
        assert_eq!(legacy.font_size, 19);
        assert_eq!(legacy.editor_command, "zed");
        assert!(!legacy.auto_hide_sidebar);
        assert_eq!(legacy.sidebar_style, "classic");
        assert_eq!(legacy.row_density, "comfortable");
        assert!(legacy.show_pane_navigator);
        assert!(legacy.same_text_size);
        assert_eq!(legacy.sort_by, "date");
        assert_eq!(legacy.doc_font, "serif");
        assert_eq!(legacy.line_width, 72);
    }

    #[test]
    fn part_e_eleven_change_scenarios_record_versions_and_highlights() {
        let base = std::env::temp_dir().join(format!(
            "unskim-part-e-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let proj_dir = base.join("proj");
        let hist_dir = base.join("hist");
        std::fs::create_dir_all(&proj_dir).unwrap();
        std::fs::create_dir_all(&hist_dir).unwrap();
        let file = proj_dir.join("notes.md");
        std::fs::write(&file, "line1\nline2\n").unwrap();

        let mut db = Database::open_in_memory().unwrap();
        let (project, _) = db.add_or_get_project(&proj_dir).unwrap();
        let mut hist = HistoryStore::open(&hist_dir.join("history.sqlite")).unwrap();
        let canon = file.canonicalize().unwrap();

        let mk_entry = |path: &Path| {
            scan_single_file(&project.root, path, None)
                .unwrap()
                .expect("entry")
        };

        let init_bytes = b"line1\nline2\n";
        let (fid, _) = db
            .upsert_watched_file(project.id, &mk_entry(&canon), true)
            .unwrap();
        db.save_snapshot(fid, init_bytes).unwrap();
        hist.record_baseline_if_missing(&canon, init_bytes, true)
            .unwrap();

        let mut prev_versions = hist.list_versions(&canon).unwrap().len();
        let apply_change = |db: &Database,
                            hist: &mut HistoryStore,
                            prev_versions: &mut usize,
                            bytes: &[u8],
                            expected_versions_delta: usize,
                            expected_ws_only: bool| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            std::fs::write(&file, bytes).unwrap();
            let e = mk_entry(&canon);
            let (_, changed) = db.upsert_watched_file(project.id, &e, false).unwrap();
            assert!(changed, "upsert_watched_file must detect change");
            if hist.is_enabled().unwrap_or(false) {
                hist.record_version(&canon, bytes, VersionSource::Outside, false)
                    .unwrap();
            }
            let snap = db.get_snapshot(fid).unwrap();
            let diff = build_diff_with_notices(
                snap.as_deref(),
                Some(bytes),
                hist.is_enabled().unwrap_or(false),
                bytes.len() as u64,
            )
            .expect("diff must not be None when changed");
            let ins_rows = diff
                .lines
                .iter()
                .filter(|l| l.kind == md_core::DiffLineKind::Insert)
                .count();
            let del_rows = diff
                .lines
                .iter()
                .filter(|l| l.kind == md_core::DiffLineKind::Delete)
                .count();
            assert_eq!(diff.added_lines, ins_rows);
            assert_eq!(diff.removed_lines, del_rows);
            if expected_ws_only {
                assert!(
                    diff.whitespace_only,
                    "expected whitespace_only diff: {diff:?}"
                );
                assert!(
                    diff.notice
                        .as_deref()
                        .unwrap_or("")
                        .contains("Only spacing or line endings changed"),
                    "expected spacing notice, got {:?}",
                    diff.notice
                );
            }
            let now_versions = hist.list_versions(&canon).unwrap().len();
            assert_eq!(now_versions, *prev_versions + expected_versions_delta);
            *prev_versions = now_versions;
        };

        // 1) added line (x3)
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1\nline2\nadd1\n",
            1,
            false,
        );
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1\nline2\nadd1\nadd2\n",
            1,
            false,
        );
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1\nline2\nadd1\nadd2\nadd3\n",
            1,
            false,
        );
        db.mark_read_with_snapshot(fid, Some(b"line1\nline2\nadd1\nadd2\nadd3\n"))
            .unwrap();

        // 2) removed line
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1\nline2\n",
            1,
            false,
        );
        db.mark_read_with_snapshot(fid, Some(b"line1\nline2\n"))
            .unwrap();

        // 3) edited line
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1\nline2 edited\n",
            1,
            false,
        );
        db.mark_read_with_snapshot(fid, Some(b"line1\nline2 edited\n"))
            .unwrap();

        // 4) only trailing newline
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1\nline2 edited",
            1,
            true,
        );
        db.mark_read_with_snapshot(fid, Some(b"line1\nline2 edited"))
            .unwrap();

        // 5) only CRLF
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1\r\nline2 edited\r\n",
            1,
            true,
        );
        db.mark_read_with_snapshot(fid, Some(b"line1\r\nline2 edited\r\n"))
            .unwrap();

        // 6) only spaces
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"line1  \r\nline2 edited\r\n",
            1,
            true,
        );
        db.mark_read_with_snapshot(fid, Some(b"line1  \r\nline2 edited\r\n"))
            .unwrap();

        // 7) save by rename
        let tmp = proj_dir.join(".md-edit-tmp-part-e");
        let renamed_bytes = b"line1  \r\nrenamed line\r\n";
        std::fs::write(&tmp, renamed_bytes).unwrap();
        std::fs::rename(&tmp, &file).unwrap();
        let e = mk_entry(&canon);
        let (_, changed) = db.upsert_watched_file(project.id, &e, false).unwrap();
        assert!(changed);
        hist.record_version(&canon, renamed_bytes, VersionSource::Outside, false)
            .unwrap();
        prev_versions += 1;

        // 8) delete and recreate
        std::fs::remove_file(&file).unwrap();
        assert!(db.mark_path_missing(project.id, &canon).unwrap());
        let recreated = b"recreated content\n";
        std::fs::write(&file, recreated).unwrap();
        let e = mk_entry(&canon);
        let (_, changed) = db.upsert_watched_file(project.id, &e, false).unwrap();
        assert!(changed);
        hist.record_version(&canon, recreated, VersionSource::Outside, false)
            .unwrap();
        prev_versions += 1;

        // 9) change while app closed (rescan picks it up)
        let offline = b"offline edit\n";
        std::fs::write(&file, offline).unwrap();
        let existing_map = db.existing_files_map(project.id).unwrap();
        let entries = md_core::collect_scan_entries(&project.root, &existing_map).unwrap();
        assert_eq!(entries.len(), 1);
        let _ = db
            .apply_scan_batch(project.id, &entries, false, true, true)
            .unwrap();
        hist.record_version(&canon, offline, VersionSource::Outside, false)
            .unwrap();
        prev_versions += 1;
        assert!(!db.is_file_clean(fid).unwrap());

        // 10) file over 2 MB -> notice + opening does NOT clear changed state!
        let big_size = (md_core::MAX_RENDER_BYTES as u64) + 1024;
        let big_diff = build_diff_with_notices(Some(offline), None, true, big_size).unwrap();
        assert!(big_diff.notice.as_deref().unwrap().contains("too large"));
        apply_open_read_state(&db, fid, Some(offline), None, Some(&big_diff), true, true).unwrap();
        assert!(
            !db.is_file_clean(fid).unwrap(),
            "opening >2MB changed file must never clear changed state"
        );

        // 11) history off -> zero new versions, notice mentions Version history is off
        hist.set_enabled(false).unwrap();
        apply_change(
            &db,
            &mut hist,
            &mut prev_versions,
            b"offline edit\nwith hist off\n",
            0,
            false,
        );
        let off_diff = build_diff_with_notices(
            db.get_snapshot(fid).unwrap().as_deref(),
            Some(b"offline edit\nwith hist off\n"),
            false,
            27,
        )
        .unwrap();
        assert!(off_diff.notice.unwrap().contains("Version history is off"));
        assert_eq!(hist.list_versions(&canon).unwrap().len(), prev_versions);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn resolve_relative_link_enforces_project_root_containment() {
        let base = std::env::temp_dir().join(format!(
            "unskim-rel-link-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let root = base.join("proj");
        let docs = root.join("docs");
        let outside = base.join("outside.md");
        std::fs::create_dir_all(&docs).unwrap();
        let src = docs.join("a.md");
        let sibling = docs.join("b.md");
        std::fs::write(&src, "# A").unwrap();
        std::fs::write(&sibling, "# B").unwrap();
        std::fs::write(&outside, "# Secret").unwrap();

        let canon_root = std::fs::canonicalize(&root).unwrap();
        let canon_src = std::fs::canonicalize(&src).unwrap();
        let canon_b = std::fs::canonicalize(&sibling).unwrap();

        assert_eq!(
            resolve_relative_markdown_path(&canon_root, &canon_src, "b.md#intro"),
            Some(canon_b)
        );
        assert_eq!(
            resolve_relative_markdown_path(&canon_root, &canon_src, "../../outside.md"),
            None
        );
        assert_eq!(
            resolve_relative_markdown_path(&canon_root, &canon_src, "/etc/passwd.md"),
            None
        );
        assert_eq!(
            resolve_relative_markdown_path(&canon_root, &canon_src, "javascript:alert(1).md"),
            None
        );
        assert_eq!(
            resolve_relative_markdown_path(&canon_root, &canon_src, "missing.md"),
            None
        );
        #[cfg(unix)]
        {
            let link = docs.join("escape.md");
            let _ = std::os::unix::fs::symlink(&outside, &link);
            assert_eq!(
                resolve_relative_markdown_path(&canon_root, &canon_src, "escape.md"),
                None
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn standalone_html_export_is_self_contained_and_csp_locked() {
        let html = build_standalone_export_html(
            "Report <bad>",
            "---\ntitle: \"x\"\n---\n\n# Hi\n\n<script>alert(1)</script>\n\n- [x] Done\n",
        );
        assert!(html.contains("Content-Security-Policy"));
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains("<title>Report &lt;bad&gt;</title>"));
        assert!(html.contains("<details class=\"props\">"));
        assert!(!html.to_ascii_lowercase().contains("<script"));
    }

    #[test]
    fn default_capability_allows_window_controls_and_blocks_fs_and_shell() {
        let raw = include_str!("../capabilities/default.json");
        let parsed: serde_json::Value = serde_json::from_str(raw).unwrap();
        let perms: Vec<&str> = parsed["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();

        for required in [
            "core:default",
            "core:window:allow-start-dragging",
            "core:window:allow-minimize",
            "core:window:allow-maximize",
            "core:window:allow-unmaximize",
            "core:window:allow-toggle-maximize",
            "core:window:allow-close",
        ] {
            assert!(
                perms.contains(&required),
                "missing required permission in capabilities/default.json: {required}"
            );
        }

        for perm in &perms {
            assert!(
                !perm.starts_with("fs:") && !perm.starts_with("shell:"),
                "forbidden plugin permission in capabilities/default.json: {perm}"
            );
        }
    }
}
