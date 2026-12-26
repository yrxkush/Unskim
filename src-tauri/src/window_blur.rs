use serde::Serialize;
use tauri::WebviewWindow;

pub const MIN_BLUR_RADIUS: u32 = 1;
pub const MAX_BLUR_RADIUS: u32 = 64;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceCapabilities {
    pub blur_available: bool,
    pub reduce_transparency: bool,
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{AppearanceCapabilities, MAX_BLUR_RADIUS, MIN_BLUR_RADIUS};
    use std::ffi::{c_char, c_int, c_void};
    use std::sync::OnceLock;
    use tauri::WebviewWindow;
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::{Effect, EffectState};

    const RTLD_LAZY: c_int = 0x1;

    type CgsConnectionId = c_int;
    type CgsWindowId = c_int;
    type MainConnFn = unsafe extern "C" fn() -> CgsConnectionId;
    type SetBlurFn = unsafe extern "C" fn(CgsConnectionId, CgsWindowId, c_int) -> c_int;

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    struct BlurSymbols {
        main_connection_id: MainConnFn,
        set_background_blur_radius: SetBlurFn,
    }

    fn load_symbols() -> Option<&'static BlurSymbols> {
        static SYMBOLS: OnceLock<Option<BlurSymbols>> = OnceLock::new();
        SYMBOLS
            .get_or_init(|| unsafe {
                let handle = dlopen(
                    c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(),
                    RTLD_LAZY,
                );
                if handle.is_null() {
                    return None;
                }
                let conn_ptr = dlsym(handle, c"CGSMainConnectionID".as_ptr());
                let blur_ptr = dlsym(handle, c"CGSSetWindowBackgroundBlurRadius".as_ptr());
                if conn_ptr.is_null() || blur_ptr.is_null() {
                    return None;
                }
                Some(BlurSymbols {
                    main_connection_id: std::mem::transmute::<*mut c_void, MainConnFn>(conn_ptr),
                    set_background_blur_radius: std::mem::transmute::<*mut c_void, SetBlurFn>(
                        blur_ptr,
                    ),
                })
            })
            .as_ref()
    }

    pub fn reduce_transparency_enabled() -> bool {
        unsafe {
            let cls = objc_getClass(c"NSWorkspace".as_ptr());
            if cls.is_null() {
                return false;
            }
            let sel_shared = sel_registerName(c"sharedWorkspace".as_ptr());
            let sel_reduce =
                sel_registerName(c"accessibilityDisplayShouldReduceTransparency".as_ptr());
            if sel_shared.is_null() || sel_reduce.is_null() {
                return false;
            }
            let msg_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let workspace = msg_obj(cls, sel_shared);
            if workspace.is_null() {
                return false;
            }
            let msg_bool: unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool =
                std::mem::transmute(objc_msgSend as *const ());
            msg_bool(workspace, sel_reduce)
        }
    }

    pub fn capabilities() -> AppearanceCapabilities {
        AppearanceCapabilities {
            blur_available: load_symbols().is_some(),
            reduce_transparency: reduce_transparency_enabled(),
        }
    }

    fn ns_window_number(ns_window: *mut c_void) -> Option<CgsWindowId> {
        if ns_window.is_null() {
            return None;
        }
        unsafe {
            let sel_num = sel_registerName(c"windowNumber".as_ptr());
            if sel_num.is_null() {
                return None;
            }
            let msg_isize: unsafe extern "C" fn(*mut c_void, *mut c_void) -> isize =
                std::mem::transmute(objc_msgSend as *const ());
            let num = msg_isize(ns_window, sel_num);
            if num <= 0 {
                return None;
            }
            CgsWindowId::try_from(num).ok()
        }
    }

    pub fn apply(
        window: &WebviewWindow,
        translucent: bool,
        blur_radius: u32,
    ) -> AppearanceCapabilities {
        let reduce = reduce_transparency_enabled();
        let active_translucent = translucent && !reduce;
        // Never pass radius 0: macOS can get stuck with blur disabled. Clamp minimum to 1.
        let safe_radius = blur_radius.clamp(MIN_BLUR_RADIUS, MAX_BLUR_RADIUS) as c_int;

        if let Some(syms) = load_symbols() {
            // Ensure no sidebar vibrancy effect covers the custom blur radius.
            let _ = window.set_effects(None::<WindowEffectsConfig>);
            if let Ok(ns_win) = window.ns_window()
                && let Some(win_id) = ns_window_number(ns_win)
            {
                let radius = if active_translucent {
                    safe_radius
                } else {
                    MIN_BLUR_RADIUS as c_int
                };
                unsafe {
                    let cid = (syms.main_connection_id)();
                    let _ = (syms.set_background_blur_radius)(cid, win_id, radius);
                }
            }
            return AppearanceCapabilities {
                blur_available: true,
                reduce_transparency: reduce,
            };
        }

        // Fallback when private symbol is missing: use native sidebar vibrancy effect.
        if active_translucent {
            let _ = window.set_effects(Some(WindowEffectsConfig {
                effects: vec![Effect::Sidebar],
                state: Some(EffectState::FollowsWindowActiveState),
                radius: None,
                color: None,
                interactive: false,
            }));
        } else {
            let _ = window.set_effects(None::<WindowEffectsConfig>);
        }
        AppearanceCapabilities {
            blur_available: false,
            reduce_transparency: reduce,
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod macos {
    use super::AppearanceCapabilities;
    use tauri::WebviewWindow;

    pub fn capabilities() -> AppearanceCapabilities {
        AppearanceCapabilities {
            blur_available: false,
            reduce_transparency: false,
        }
    }

    pub fn apply(
        _window: &WebviewWindow,
        _translucent: bool,
        _blur_radius: u32,
    ) -> AppearanceCapabilities {
        capabilities()
    }
}

pub fn get_capabilities() -> AppearanceCapabilities {
    macos::capabilities()
}

pub fn apply_window_blur(
    window: &WebviewWindow,
    translucent: bool,
    blur_radius: u32,
) -> AppearanceCapabilities {
    macos::apply(window, translucent, blur_radius)
}
