use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

const CTX_PREFIX: &str = "ctx:";
const MAX_MENU_DEPTH: usize = 4;
const MAX_MENU_ITEMS: usize = 64;
const MAX_ID_LEN: usize = 64;

#[derive(Default)]
pub struct ContextMenuState {
    open: Arc<AtomicBool>,
}

struct OpenGuard(Arc<AtomicBool>);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ContextMenuItemSpec {
    Item {
        id: String,
        text: String,
        #[serde(default = "default_true")]
        enabled: bool,
    },
    Check {
        id: String,
        text: String,
        checked: bool,
        #[serde(default = "default_true")]
        enabled: bool,
    },
    Separator,
    Predefined {
        item: PredefinedEditKind,
    },
    Submenu {
        text: String,
        items: Vec<ContextMenuItemSpec>,
    },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PredefinedEditKind {
    Cut,
    Copy,
    Paste,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuActionPayload {
    pub menu_id: String,
    pub item_id: String,
}

fn default_true() -> bool {
    true
}

fn is_valid_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn validate_specs(
    items: &[ContextMenuItemSpec],
    depth: usize,
    total_count: &mut usize,
) -> Result<(), String> {
    if depth > MAX_MENU_DEPTH {
        return Err("Context menu nesting is too deep.".to_string());
    }
    for spec in items {
        *total_count += 1;
        if *total_count > MAX_MENU_ITEMS {
            return Err("Context menu has too many items.".to_string());
        }
        match spec {
            ContextMenuItemSpec::Item { id, .. } | ContextMenuItemSpec::Check { id, .. } => {
                if !is_valid_token(id) {
                    return Err("Invalid context menu item id.".to_string());
                }
            }
            ContextMenuItemSpec::Separator | ContextMenuItemSpec::Predefined { .. } => {}
            ContextMenuItemSpec::Submenu { items, .. } => {
                validate_specs(items, depth + 1, total_count)?;
            }
        }
    }
    Ok(())
}

pub fn parse_context_menu_event(raw_id: &str) -> Option<ContextMenuActionPayload> {
    let rest = raw_id.strip_prefix(CTX_PREFIX)?;
    let (menu_id, item_id) = rest.split_once(':')?;
    if !is_valid_token(menu_id) || !is_valid_token(item_id) {
        return None;
    }
    Some(ContextMenuActionPayload {
        menu_id: menu_id.to_string(),
        item_id: item_id.to_string(),
    })
}

pub fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, raw_id: &str) -> bool {
    if !raw_id.starts_with(CTX_PREFIX) {
        return false;
    }
    if let Some(payload) = parse_context_menu_event(raw_id) {
        let _ = app.emit("context-menu-action", payload);
    }
    true
}

fn build_menu_item<R: Runtime>(
    app: &AppHandle<R>,
    menu_id: &str,
    spec: ContextMenuItemSpec,
) -> tauri::Result<Box<dyn IsMenuItem<R>>> {
    match spec {
        ContextMenuItemSpec::Item { id, text, enabled } => {
            let full_id = format!("{CTX_PREFIX}{menu_id}:{id}");
            let item = MenuItem::with_id(app, full_id, text, enabled, None::<&str>)?;
            Ok(Box::new(item))
        }
        ContextMenuItemSpec::Check {
            id,
            text,
            checked,
            enabled,
        } => {
            let full_id = format!("{CTX_PREFIX}{menu_id}:{id}");
            let item = CheckMenuItem::with_id(app, full_id, text, enabled, checked, None::<&str>)?;
            Ok(Box::new(item))
        }
        ContextMenuItemSpec::Separator => Ok(Box::new(PredefinedMenuItem::separator(app)?)),
        ContextMenuItemSpec::Predefined { item } => {
            let predefined = match item {
                PredefinedEditKind::Cut => PredefinedMenuItem::cut(app, None)?,
                PredefinedEditKind::Copy => PredefinedMenuItem::copy(app, None)?,
                PredefinedEditKind::Paste => PredefinedMenuItem::paste(app, None)?,
            };
            Ok(Box::new(predefined))
        }
        ContextMenuItemSpec::Submenu { text, items } => {
            let submenu = Submenu::new(app, text, true)?;
            for child in items {
                let built = build_menu_item(app, menu_id, child)?;
                submenu.append(built.as_ref())?;
            }
            Ok(Box::new(submenu))
        }
    }
}

/// Builds, displays, and disposes a native context menu strictly on the main thread
/// without acquiring Tauri's webview `ResourceTable` mutex.
///
/// This avoids an upstream Tauri 2.13.1 deadlock where `plugin:menu|popup` holds
/// `MutexGuard<ResourceTable>` while blocking in AppKit's modal `NSMenu` tracking loop,
/// deadlocking any synchronous `plugin:resources|close` or `plugin:menu|new` call on
/// the main thread.
#[tauri::command]
pub async fn show_context_menu(
    app: AppHandle,
    window: WebviewWindow,
    menu_id: String,
    items: Vec<ContextMenuItemSpec>,
) -> Result<bool, String> {
    if !is_valid_token(&menu_id) {
        return Err("Invalid context menu id.".to_string());
    }
    let mut total_count = 0usize;
    validate_specs(&items, 0, &mut total_count)?;
    if items.is_empty() {
        return Ok(false);
    }

    let open_flag = app.state::<ContextMenuState>().open.clone();
    if open_flag
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(false);
    }
    let guard = OpenGuard(open_flag);

    let (done_tx, done_rx) = mpsc::channel::<Result<(), String>>();
    let app_main = app.clone();
    let window_main = window;
    let menu_id_main = menu_id;

    let schedule_res = app.run_on_main_thread(move || {
        let _guard = guard;
        let result = (|| -> Result<(), String> {
            let menu = Menu::new(&app_main)
                .map_err(|err| format!("Could not create context menu: {err}"))?;
            for spec in items {
                let item = build_menu_item(&app_main, &menu_id_main, spec)
                    .map_err(|err| format!("Could not build context menu item: {err}"))?;
                menu.append(item.as_ref())
                    .map_err(|err| format!("Could not append context menu item: {err}"))?;
            }
            window_main
                .popup_menu(&menu)
                .map_err(|err| format!("Could not display context menu: {err}"))?;
            // `menu` drops here on the main thread right after modal tracking returns.
            Ok(())
        })();
        let _ = done_tx.send(result);
    });

    if let Err(err) = schedule_res {
        return Err(format!("Could not dispatch context menu: {err}"));
    }

    let popup_res = tauri::async_runtime::spawn_blocking(move || {
        done_rx
            .recv()
            .map_err(|_| "Context menu task ended unexpectedly.".to_string())?
    })
    .await
    .map_err(|err| format!("Could not await context menu: {err}"))?;

    popup_res.map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_context_menu_event_ids() {
        assert_eq!(
            parse_context_menu_event("ctx:12:open_beside"),
            Some(ContextMenuActionPayload {
                menu_id: "12".to_string(),
                item_id: "open_beside".to_string(),
            })
        );
        assert_eq!(parse_context_menu_event("open-guide"), None);
        assert_eq!(parse_context_menu_event("close-focused-pane"), None);
        assert_eq!(parse_context_menu_event("ctx::bad"), None);
        assert_eq!(parse_context_menu_event("ctx:1:a:b"), None);
        assert_eq!(parse_context_menu_event("ctx:1:bad id"), None);
    }

    #[test]
    fn validates_menu_depth_count_and_tokens() {
        let valid = vec![
            ContextMenuItemSpec::Item {
                id: "open".to_string(),
                text: "Open".to_string(),
                enabled: true,
            },
            ContextMenuItemSpec::Separator,
            ContextMenuItemSpec::Submenu {
                text: "Text size".to_string(),
                items: vec![ContextMenuItemSpec::Check {
                    id: "w_72".to_string(),
                    text: "72ch".to_string(),
                    checked: true,
                    enabled: true,
                }],
            },
        ];
        let mut count = 0;
        assert!(validate_specs(&valid, 0, &mut count).is_ok());

        let too_many: Vec<ContextMenuItemSpec> = (0..=MAX_MENU_ITEMS)
            .map(|i| ContextMenuItemSpec::Item {
                id: format!("i_{i}"),
                text: "X".to_string(),
                enabled: true,
            })
            .collect();
        let mut count = 0;
        assert!(validate_specs(&too_many, 0, &mut count).is_err());

        let bad_id = vec![ContextMenuItemSpec::Item {
            id: "a:b".to_string(),
            text: "X".to_string(),
            enabled: true,
        }];
        let mut count = 0;
        assert!(validate_specs(&bad_id, 0, &mut count).is_err());

        let mut nested = vec![ContextMenuItemSpec::Separator];
        for _ in 0..=MAX_MENU_DEPTH {
            nested = vec![ContextMenuItemSpec::Submenu {
                text: "Sub".to_string(),
                items: nested,
            }];
        }
        let mut count = 0;
        assert!(validate_specs(&nested, 0, &mut count).is_err());
    }
}
