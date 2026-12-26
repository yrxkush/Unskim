use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};

use md_core::links::validate_external_url;
use md_core::{
    DEFAULT_DEBOUNCE, FileId, FileRegistry, ReloadResult, RenderedDocument, SingleFileWatcher,
    is_markdown_path,
};
use serde::Serialize;
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;

struct AppState {
    registry: Mutex<FileRegistry>,
    pending_opens: Mutex<Vec<u64>>,
    pending_errors: Mutex<Vec<String>>,
    frontend_ready: AtomicBool,
    active_file: Mutex<Option<FileId>>,
    watcher: Mutex<Option<SingleFileWatcher>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            registry: Mutex::new(FileRegistry::new()),
            pending_opens: Mutex::new(Vec::new()),
            pending_errors: Mutex::new(Vec::new()),
            frontend_ready: AtomicBool::new(false),
            active_file: Mutex::new(None),
            watcher: Mutex::new(None),
        }
    }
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

#[tauri::command]
fn is_dev_mode() -> bool {
    cfg!(debug_assertions)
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

    activate_watch(&app, target_id, &canonical_path)?;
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
    // Use callback-based pick_file so macOS dispatches NSOpenPanel safely on the main thread,
    // while waiting on a blocking worker thread so the UI event loop stays responsive.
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

    activate_watch(&app, FileId(doc.file_id), &canonical_path)?;
    Ok(Some(doc))
}

#[cfg(debug_assertions)]
#[tauri::command]
fn open_security_fixture(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RenderedDocument, String> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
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

    let _ = activate_watch(&app, FileId(doc.file_id), &canonical_path);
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

fn activate_watch(app: &AppHandle, file_id: FileId, canonical_path: &Path) -> Result<(), String> {
    let state = app.state::<AppState>();
    if let Ok(mut active) = state.active_file.lock() {
        *active = Some(file_id);
    }

    if let Ok(mut guard) = state.watcher.lock() {
        if guard.is_none() {
            let app_handle = app.clone();
            let watcher = SingleFileWatcher::new(DEFAULT_DEBOUNCE, move |changed_path| {
                let st = app_handle.state::<AppState>();
                let active_id = st.active_file.lock().ok().and_then(|g| *g);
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
        .manage(AppState::new())
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(drag_event) = event {
                let app = window.app_handle();
                match drag_event {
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
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            is_dev_mode,
            take_pending_opens,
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
