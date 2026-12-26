use std::sync::{Mutex, mpsc};

use md_core::links::validate_external_url;
use md_core::{FileId, FileRegistry, RenderedDocument};
use tauri::State;
use tauri_plugin_dialog::DialogExt;

struct AppState {
    registry: Mutex<FileRegistry>,
}

impl AppState {
    fn new() -> Self {
        Self {
            registry: Mutex::new(FileRegistry::new()),
        }
    }
}

#[tauri::command]
fn is_dev_mode() -> bool {
    cfg!(debug_assertions)
}

#[tauri::command]
async fn pick_and_open_markdown(
    app: tauri::AppHandle,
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

    let mut registry = state
        .registry
        .lock()
        .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;

    let doc = registry
        .open_file(&path)
        .map_err(|err| format!("Could not open file: {err}"))?;

    Ok(Some(doc))
}

#[cfg(debug_assertions)]
#[tauri::command]
fn open_security_fixture(state: State<'_, AppState>) -> Result<RenderedDocument, String> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("fixtures")
        .join("evil.md");
    let mut registry = state
        .registry
        .lock()
        .map_err(|_| "Internal state lock failed. Restart the app.".to_string())?;

    registry
        .open_file(&path)
        .map_err(|err| format!("Could not open fixtures/evil.md: {err}"))
}

#[cfg(not(debug_assertions))]
#[tauri::command]
fn open_security_fixture(_state: State<'_, AppState>) -> Result<RenderedDocument, String> {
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            is_dev_mode,
            pick_and_open_markdown,
            open_security_fixture,
            read_local_image,
            open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
