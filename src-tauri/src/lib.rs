use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use md_core::links::validate_external_url;
use md_core::{
    AppSettings, CommentRow, CommentStatus, DEFAULT_DEBOUNCE, Database, DocumentDiff, FileId,
    FileRegistry, FileRow, MAX_RENDER_BYTES, ProjectFsEvent, ProjectSummary, ProjectWatcher,
    ReloadResult, RenderedDocument, SearchHit, SingleFileWatcher, collect_scan_entries,
    compute_diff, diff_stats, find_quote_anchor, format_comments_for_agent, is_markdown_path,
    scan_single_file,
};
use serde::Serialize;
use tauri::{AppHandle, DragDropEvent, Emitter, LogicalSize, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;

struct AppState {
    db: Arc<Mutex<Database>>,
    registry: Mutex<FileRegistry>,
    pending_opens: Mutex<Vec<u64>>,
    pending_errors: Mutex<Vec<String>>,
    frontend_ready: AtomicBool,
    active_session_file: Mutex<Option<FileId>>,
    active_indexed_file: Mutex<Option<i64>>,
    single_watcher: Mutex<Option<SingleFileWatcher>>,
    project_watcher: Mutex<Option<ProjectWatcher>>,
    scanning_projects: Mutex<HashSet<i64>>,
    buffered_events: Mutex<HashMap<i64, Vec<PathBuf>>>,
    /// Last-read snapshot bytes for the active viewing session so `d` toggle and live reload
    /// keep diffing against the version the user actually last read.
    session_baselines: Mutex<HashMap<i64, Vec<u8>>>,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexedOpenResult {
    indexed_file_id: i64,
    document: RenderedDocument,
    diff: Option<DocumentDiff>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexedReloadResult {
    status: &'static str,
    document: Option<RenderedDocument>,
    diff: Option<DocumentDiff>,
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
fn take_pending_opens(state: State<'_, AppState>) -> PendingStartup {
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

#[tauri::command]
fn list_inbox(state: State<'_, AppState>) -> Result<Vec<FileRow>, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.list_inbox()
        .map_err(|err| format!("Could not load inbox: {err}"))
}

#[tauri::command]
fn list_projects(state: State<'_, AppState>) -> Result<Vec<ProjectSummary>, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.list_projects()
        .map_err(|err| format!("Could not load projects: {err}"))
}

#[tauri::command]
fn list_project_files(state: State<'_, AppState>, project_id: i64) -> Result<Vec<FileRow>, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.list_project_files(project_id)
        .map_err(|err| format!("Could not load project files: {err}"))
}

#[tauri::command]
async fn add_project_folder(app: AppHandle) -> Result<Option<ProjectSummary>, String> {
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

    let path = folder_path.into_path().map_err(|err| {
        format!("Selected item is not a local folder: {err}. Pick a local folder.")
    })?;

    add_folder_inner(&app, &path).map(Some)
}

#[tauri::command]
fn add_claude_plans_folder(app: AppHandle) -> Result<ProjectSummary, String> {
    let path = claude_plans_path(&app)
        .ok_or_else(|| "Could not locate your home folder. Add the folder manually.".to_string())?;
    if !path.is_dir() {
        return Err(
            "~/.claude/plans does not exist yet. Run Claude Code once or add another folder."
                .to_string(),
        );
    }
    add_folder_inner(&app, &path)
}

#[tauri::command]
fn toggle_project_muted(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: i64,
    muted: bool,
) -> Result<(), String> {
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
}

#[tauri::command]
fn remove_project(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: i64,
) -> Result<(), String> {
    if let Ok(mut guard) = state.project_watcher.lock()
        && let Some(watcher) = guard.as_mut()
    {
        watcher.remove_root(project_id);
    }

    {
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.remove_project(project_id)
            .map_err(|err| format!("Could not remove project: {err}"))?;
    }

    let _ = app.emit("inbox-updated", ());
    sync_dock_badge(&app);
    Ok(())
}

#[tauri::command]
async fn open_indexed_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_id: i64,
) -> Result<IndexedOpenResult, String> {
    let target = {
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.get_file_target(file_id)
            .map_err(|err| format!("Could not look up file: {err}"))?
            .ok_or_else(|| "File is no longer in the inbox. Refresh the list.".to_string())?
    };

    let (doc, canonical_path) = {
        let mut registry = state
            .registry
            .lock()
            .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
        let doc = registry
            .open_file_with_root(&target.canonical_path, &target.project_root)
            .map_err(|err| format!("Could not open file: {err}"))?;
        let canonical = registry
            .canonical_path(FileId(doc.file_id))
            .map(Path::to_path_buf)
            .ok_or_else(|| "File registration failed. Try again.".to_string())?;
        (doc, canonical)
    };

    let current_bytes = read_file_for_diff(&target.canonical_path);
    let (diff, baseline_to_store) = {
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        let previous = db
            .get_snapshot(file_id)
            .map_err(|err| format!("Could not read previous snapshot: {err}"))?;
        let computed = match (&previous, &current_bytes) {
            (Some(old_bytes), Some(new_bytes)) if old_bytes != new_bytes => {
                compute_diff(old_bytes, new_bytes).filter(|d| d.hunk_count > 0)
            }
            _ => None,
        };
        let baseline = if computed.is_some() {
            previous
        } else {
            current_bytes.clone()
        };
        db.mark_read_with_snapshot(file_id, current_bytes.as_deref())
            .map_err(|err| format!("Could not mark file read: {err}"))?;
        if let Some(bytes) = &current_bytes {
            let _ = db.reanchor_comments(file_id, &String::from_utf8_lossy(bytes));
        }
        (computed, baseline)
    };

    if let Ok(mut baselines) = state.session_baselines.lock() {
        if let Some(bytes) = baseline_to_store {
            baselines.insert(file_id, bytes);
        } else {
            baselines.remove(&file_id);
        }
    }

    if let Ok(db) = state.db.lock() {
        let _ = db.set_raw_setting("last_indexed_file_id", &file_id.to_string());
    }

    if let Ok(mut active_idx) = state.active_indexed_file.lock() {
        *active_idx = Some(file_id);
    }
    activate_single_watch(&app, FileId(doc.file_id), &canonical_path)?;
    let _ = app.emit("inbox-updated", ());
    sync_dock_badge(&app);

    Ok(IndexedOpenResult {
        indexed_file_id: file_id,
        document: doc,
        diff,
    })
}

#[tauri::command]
async fn get_indexed_diff(
    state: State<'_, AppState>,
    file_id: i64,
) -> Result<Option<DocumentDiff>, String> {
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
    let Some(current_bytes) = read_file_for_diff(&target.canonical_path) else {
        return Ok(None);
    };
    let baseline = state
        .session_baselines
        .lock()
        .ok()
        .and_then(|map| map.get(&file_id).cloned())
        .or_else(|| {
            state
                .db
                .lock()
                .ok()
                .and_then(|db| db.get_snapshot(file_id).ok().flatten())
        });
    let Some(old_bytes) = baseline else {
        return Ok(None);
    };
    if old_bytes == current_bytes {
        return Ok(None);
    }
    Ok(compute_diff(&old_bytes, &current_bytes).filter(|d| d.hunk_count > 0))
}

#[tauri::command]
async fn reload_indexed_document(
    state: State<'_, AppState>,
    file_id: u64,
    indexed_file_id: i64,
) -> Result<IndexedReloadResult, String> {
    let reload = {
        let mut registry = state
            .registry
            .lock()
            .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
        registry
            .reload_if_changed(FileId(file_id))
            .map_err(|err| format!("Could not reload file: {err}"))?
    };

    match reload {
        ReloadResult::Unchanged => Ok(IndexedReloadResult {
            status: "unchanged",
            document: None,
            diff: None,
        }),
        ReloadResult::Missing => Ok(IndexedReloadResult {
            status: "missing",
            document: None,
            diff: None,
        }),
        ReloadResult::Updated { document } => {
            let target = state
                .db
                .lock()
                .ok()
                .and_then(|db| db.get_file_target(indexed_file_id).ok().flatten());
            let baseline = state
                .session_baselines
                .lock()
                .ok()
                .and_then(|map| map.get(&indexed_file_id).cloned());
            let diff = match (target, baseline) {
                (Some(t), Some(old_bytes)) => {
                    read_file_for_diff(&t.canonical_path).and_then(|new_bytes| {
                        if old_bytes != new_bytes {
                            compute_diff(&old_bytes, &new_bytes).filter(|d| d.hunk_count > 0)
                        } else {
                            None
                        }
                    })
                }
                _ => None,
            };
            Ok(IndexedReloadResult {
                status: "updated",
                document: Some(document),
                diff,
            })
        }
    }
}

#[tauri::command]
fn mark_read(app: AppHandle, state: State<'_, AppState>, file_id: i64) -> Result<(), String> {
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
}

#[tauri::command]
fn mark_unread(app: AppHandle, state: State<'_, AppState>, file_id: i64) -> Result<(), String> {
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
}

#[tauri::command]
fn mark_all_read(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: Option<i64>,
) -> Result<(), String> {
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
}

#[tauri::command]
fn get_last_file_meta(state: State<'_, AppState>) -> Result<Option<LastFileMeta>, String> {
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
    if !target.canonical_path.is_file() {
        return Ok(None);
    }
    let project_name = db
        .get_project(target.project_id)
        .ok()
        .flatten()
        .map(|p| p.name)
        .unwrap_or_default();
    Ok(Some(LastFileMeta {
        file_id,
        project_name,
        rel_path: target.rel_path,
    }))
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

#[tauri::command]
fn search_files(state: State<'_, AppState>, query: String) -> Result<Vec<SearchHit>, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.search_files(&query, 40)
        .map_err(|err| format!("Search failed: {err}"))
}

#[tauri::command]
fn list_comments(state: State<'_, AppState>, file_id: i64) -> Result<Vec<CommentRow>, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.list_comments(file_id)
        .map_err(|err| format!("Could not load comments: {err}"))
}

#[tauri::command]
fn add_comment(
    state: State<'_, AppState>,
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

    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;

    let (resolved_start, resolved_end, resolved_heading) =
        if let (Some(s), Some(e)) = (line_start, line_end) {
            let h = heading.or_else(|| {
                db.get_file_target(file_id)
                    .ok()
                    .flatten()
                    .and_then(|t| read_file_for_diff(&t.canonical_path))
                    .and_then(|bytes| {
                        find_quote_anchor(&String::from_utf8_lossy(&bytes), &quote)
                            .and_then(|a| a.heading)
                    })
            });
            (Some(s), Some(e), h)
        } else {
            let anchor = db
                .get_file_target(file_id)
                .ok()
                .flatten()
                .and_then(|t| read_file_for_diff(&t.canonical_path))
                .and_then(|bytes| find_quote_anchor(&String::from_utf8_lossy(&bytes), &quote));
            match anchor {
                Some(a) => (Some(a.line_start), Some(a.line_end), a.heading.or(heading)),
                None => (line_start, line_end, heading),
            }
        };

    db.add_comment(
        file_id,
        &quote,
        resolved_heading.as_deref(),
        resolved_start,
        resolved_end,
        &body,
    )
    .map_err(|err| format!("Could not save comment: {err}"))
}

#[tauri::command]
fn set_comment_status(
    state: State<'_, AppState>,
    comment_id: i64,
    status: String,
) -> Result<(), String> {
    let parsed = CommentStatus::parse(&status);
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.set_comment_status(comment_id, parsed)
        .map_err(|err| format!("Could not update comment: {err}"))
}

#[tauri::command]
fn delete_comment(state: State<'_, AppState>, comment_id: i64) -> Result<(), String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.delete_comment(comment_id)
        .map_err(|err| format!("Could not delete comment: {err}"))
}

#[tauri::command]
fn copy_comments_for_agent(
    state: State<'_, AppState>,
    file_id: i64,
) -> Result<CopiedFeedback, String> {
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
}

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let mut child = Command::new("pbcopy")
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
    #[cfg(not(target_os = "macos"))]
    {
        let _ = text;
        Ok(())
    }
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.get_settings()
        .map_err(|err| format!("Could not load settings: {err}"))
}

#[tauri::command]
fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let db = state
        .db
        .lock()
        .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
    db.update_settings(&settings)
        .map_err(|err| format!("Could not save settings: {err}"))
}

#[tauri::command]
fn open_in_editor(
    state: State<'_, AppState>,
    indexed_file_id: Option<i64>,
    session_file_id: Option<u64>,
) -> Result<(), String> {
    let path = if let Some(db_id) = indexed_file_id {
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.get_file_target(db_id)
            .map_err(|err| format!("Could not look up file: {err}"))?
            .map(|t| t.canonical_path)
            .ok_or_else(|| "File is no longer registered. Reopen it first.".to_string())?
    } else if let Some(fid) = session_file_id {
        let registry = state
            .registry
            .lock()
            .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
        registry
            .canonical_path(FileId(fid))
            .map(Path::to_path_buf)
            .ok_or_else(|| "File is no longer registered. Reopen it first.".to_string())?
    } else {
        return Err("Select a file first, then press e to open it in your editor.".to_string());
    };

    let editor = {
        let db = state
            .db
            .lock()
            .map_err(|_| "Database lock failed. Restart the app.".to_string())?;
        db.get_settings()
            .map(|s| s.editor_command)
            .unwrap_or_else(|_| "default".to_string())
    };

    let status = match editor.as_str() {
        "code" => Command::new("code").arg("--").arg(&path).spawn(),
        "cursor" => Command::new("cursor").arg("--").arg(&path).spawn(),
        "zed" => Command::new("zed").arg("--").arg(&path).spawn(),
        "subl" => Command::new("subl").arg("--").arg(&path).spawn(),
        _ => Command::new("open").arg("-t").arg(&path).spawn(),
    };

    status.map(|_| ()).map_err(|err| {
        format!("Could not launch editor ({editor}): {err}. Try another editor in the toolbar.")
    })
}

#[tauri::command]
async fn get_document(
    app: AppHandle,
    state: State<'_, AppState>,
    file_id: u64,
) -> Result<RenderedDocument, String> {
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
}

#[tauri::command]
async fn reload_document(state: State<'_, AppState>, file_id: u64) -> Result<ReloadResult, String> {
    let mut registry = state
        .registry
        .lock()
        .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;
    registry
        .reload_if_changed(FileId(file_id))
        .map_err(|err| format!("Could not reload file: {err}"))
}

#[tauri::command]
async fn pick_and_open_markdown(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<RenderedDocument>, String> {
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
}

#[cfg(debug_assertions)]
#[tauri::command]
fn open_security_fixture(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RenderedDocument, String> {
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
fn open_security_fixture(
    _app: AppHandle,
    _state: State<'_, AppState>,
) -> Result<RenderedDocument, String> {
    Err(
        "Fixture shortcut is available only in development builds. Use Open file instead."
            .to_string(),
    )
}

#[tauri::command]
async fn read_local_image(
    state: State<'_, AppState>,
    file_id: u64,
    image_id: usize,
) -> Result<String, String> {
    let target = {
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
fn open_external_url(url: String) -> Result<(), String> {
    let validated = validate_external_url(&url).map_err(|err| err.to_string())?;
    tauri_plugin_opener::open_url(&validated, None::<&str>)
        .map_err(|err| format!("Could not open link in default browser: {err}."))
}

fn read_file_for_diff(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_RENDER_BYTES as u64 {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take((MAX_RENDER_BYTES as u64) + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_RENDER_BYTES {
        return None;
    }
    Some(bytes)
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

fn spawn_project_scan(app: AppHandle, project_id: i64) {
    {
        let state = app.state::<AppState>();
        let Ok(mut scanning) = state.scanning_projects.lock() else {
            return;
        };
        if !scanning.insert(project_id) {
            return;
        }
    }

    thread::Builder::new()
        .name(format!("scan-project-{project_id}"))
        .spawn(move || {
            let state = app.state::<AppState>();
            let prep = state.db.lock().ok().and_then(|db| {
                let project = db.get_project(project_id).ok()??;
                let existing = db.existing_files_map(project_id).ok()?;
                Some((project, existing))
            });

            if let Some((project, existing)) = prep {
                let mark_all_read = !project.initial_scan_completed;
                match collect_scan_entries(&project.root, &existing) {
                    Ok(entries) => {
                        if let Ok(mut db) = state.db.lock() {
                            let _ = db.apply_scan_batch(
                                project_id,
                                &entries,
                                mark_all_read,
                                true,
                                mark_all_read,
                            );
                            let _ = db.backfill_search_for_project(project_id);
                        }
                    }
                    Err(err) => {
                        queue_or_emit_error(
                            &app,
                            format!("Could not scan folder '{}': {err}", project.name),
                        );
                    }
                }
            }

            let buffered = {
                if let Ok(mut scanning) = state.scanning_projects.lock() {
                    scanning.remove(&project_id);
                }
                state
                    .buffered_events
                    .lock()
                    .ok()
                    .and_then(|mut map| map.remove(&project_id))
                    .unwrap_or_default()
            };

            // Re-process any events that arrived during the scan so real edits aren't lost.
            for path in buffered {
                process_project_fs_event(&app, project_id, &path);
            }

            let _ = app.emit("inbox-updated", ());
            sync_dock_badge(&app);
        })
        .ok();
}

fn process_project_fs_event(app: &AppHandle, project_id: i64, changed_path: &Path) {
    let state = app.state::<AppState>();
    let is_scanning = state
        .scanning_projects
        .lock()
        .map(|s| s.contains(&project_id))
        .unwrap_or(false);
    if is_scanning {
        if let Ok(mut buf) = state.buffered_events.lock() {
            buf.entry(project_id)
                .or_default()
                .push(changed_path.to_path_buf());
        }
        return;
    }

    let lookup = state.db.lock().ok().and_then(|db| {
        let project = db.get_project(project_id).ok()??;
        if project.muted {
            return None;
        }
        let existing = db
            .existing_files_map(project_id)
            .ok()
            .and_then(|map| map.get(changed_path).cloned());
        Some((project, existing))
    });

    let Some((project, existing)) = lookup else {
        return;
    };

    let mark_read_if_new = !project.initial_scan_completed;
    let changed = match scan_single_file(&project.root, changed_path, existing.as_ref()) {
        Ok(Some(entry)) => {
            let upserted = state.db.lock().ok().and_then(|db| {
                db.upsert_watched_file(project_id, &entry, mark_read_if_new)
                    .ok()
            });
            if let Some((file_id, true)) = upserted {
                if !mark_read_if_new
                    && let Some(new_bytes) = read_file_for_diff(&entry.canonical_path)
                    && let Ok(db) = state.db.lock()
                {
                    if let Ok(Some(snapshot)) = db.get_snapshot(file_id) {
                        let (added, removed) = diff_stats(&snapshot, &new_bytes);
                        let _ = db.set_file_diff_counts(file_id, added, removed);
                    }
                    let _ = db.reanchor_comments(file_id, &String::from_utf8_lossy(&new_bytes));
                    let _ = db.upsert_search_doc(
                        file_id,
                        &entry.file_name,
                        &entry.rel_path,
                        &String::from_utf8_lossy(&new_bytes),
                    );
                }
                true
            } else {
                false
            }
        }
        Ok(None) => state
            .db
            .lock()
            .ok()
            .and_then(|db| db.mark_path_missing(project_id, changed_path).ok())
            .unwrap_or(false),
        Err(_) => false,
    };

    if changed {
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
    let state = app.state::<AppState>();
    let count = state
        .db
        .lock()
        .ok()
        .and_then(|db| db.inbox_count().ok())
        .unwrap_or(0);
    if let Some(window) = app.get_webview_window("main") {
        let badge = if count > 0 { Some(count) } else { None };
        let _ = window.set_badge_count(badge);
    }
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
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn queue_or_emit_error(app: &AppHandle, message: String) {
    let state = app.state::<AppState>();
    if state.frontend_ready.load(Ordering::SeqCst) {
        let _ = app.emit("open-error", message);
    } else if let Ok(mut errs) = state.pending_errors.lock() {
        errs.push(message);
    }
}

fn handle_incoming_path(app: &AppHandle, path: &Path) {
    let state = app.state::<AppState>();
    let result = {
        let Ok(mut registry) = state.registry.lock() else {
            queue_or_emit_error(
                app,
                "Internal state lock failed. Restart the app.".to_string(),
            );
            return;
        };
        registry.register_path(path)
    };

    match result {
        Ok(file_id) => {
            if state.frontend_ready.load(Ordering::SeqCst) {
                let _ = app.emit("file-opened", FileEventPayload { file_id: file_id.0 });
            } else if let Ok(mut pending) = state.pending_opens.lock() {
                pending.push(file_id.0);
            }
            focus_main_window(app);
        }
        Err(err) => {
            queue_or_emit_error(app, format!("Could not open file: {err}"));
            focus_main_window(app);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_path = data_dir.join("index.db");
            let db = Database::open(&db_path)?;
            let projects = db.list_project_records().unwrap_or_default();

            let app_handle = app.handle().clone();
            let mut project_watcher =
                ProjectWatcher::new(DEFAULT_DEBOUNCE, move |event: ProjectFsEvent| {
                    process_project_fs_event(&app_handle, event.project_id, &event.path);
                })
                .ok();

            if let Some(watcher) = project_watcher.as_mut() {
                for project in &projects {
                    if !project.muted && project.root.is_dir() {
                        let _ = watcher.add_root(project.id, &project.root);
                    }
                }
            }

            app.manage(AppState {
                db: Arc::new(Mutex::new(db)),
                registry: Mutex::new(FileRegistry::new()),
                pending_opens: Mutex::new(Vec::new()),
                pending_errors: Mutex::new(Vec::new()),
                frontend_ready: AtomicBool::new(false),
                active_session_file: Mutex::new(None),
                active_indexed_file: Mutex::new(None),
                single_watcher: Mutex::new(None),
                project_watcher: Mutex::new(project_watcher),
                scanning_projects: Mutex::new(HashSet::new()),
                buffered_events: Mutex::new(HashMap::new()),
                session_baselines: Mutex::new(HashMap::new()),
            });

            restore_window_size(app.handle());
            sync_dock_badge(app.handle());

            // Reconcile existing watched folders off the main thread at startup.
            for project in projects {
                if !project.muted && project.root.is_dir() {
                    spawn_project_scan(app.handle().clone(), project.id);
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                WindowEvent::CloseRequested { .. } => {
                    save_window_size(app);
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
                        if let Some(md_path) =
                            paths.iter().find(|p| p.is_file() && is_markdown_path(p))
                        {
                            handle_incoming_path(app, md_path);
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
            is_dev_mode,
            has_claude_plans_folder,
            take_pending_opens,
            list_inbox,
            list_projects,
            list_project_files,
            add_project_folder,
            add_claude_plans_folder,
            toggle_project_muted,
            remove_project,
            open_indexed_file,
            get_indexed_diff,
            reload_indexed_document,
            search_files,
            list_comments,
            add_comment,
            set_comment_status,
            delete_comment,
            copy_comments_for_agent,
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
            open_external_url,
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
                    Ok(path) => handle_incoming_path(app_handle, &path),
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
