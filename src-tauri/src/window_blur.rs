use serde::Serialize;
use tauri::WebviewWindow;

pub const MIN_BLUR_RADIUS: u32 = 1;
pub const MAX_BLUR_RADIUS: u32 = 64;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceCapabilities {
    pub blur_available: bool,
    pub reduce_transparency: bool,
    pub corner_radius: f64,
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{AppearanceCapabilities, MAX_BLUR_RADIUS, MIN_BLUR_RADIUS};
    use std::ffi::{c_char, c_int, c_schar, c_void};
    use std::sync::OnceLock;
    use tauri::WebviewWindow;
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::{Effect, EffectState};

    const RTLD_LAZY: c_int = 0x1;
    const NS_WINDOW_STYLE_MASK_FULL_SCREEN: usize = 1 << 14;
    const MAX_CORNER_RADIUS: f64 = 64.0;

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
            let msg_bool: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_schar =
                std::mem::transmute(objc_msgSend as *const ());
            msg_bool(workspace, sel_reduce) != 0
        }
    }

    pub fn capabilities() -> AppearanceCapabilities {
        AppearanceCapabilities {
            blur_available: load_symbols().is_some(),
            reduce_transparency: reduce_transparency_enabled(),
            corner_radius: 0.0,
        }
    }

    unsafe fn responds_to(obj: *mut c_void, sel: *mut c_void) -> bool {
        if obj.is_null() || sel.is_null() {
            return false;
        }
        unsafe {
            let sel_responds = sel_registerName(c"respondsToSelector:".as_ptr());
            if sel_responds.is_null() {
                return false;
            }
            let msg: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> c_schar =
                std::mem::transmute(objc_msgSend as *const ());
            msg(obj, sel_responds, sel) != 0
        }
    }

    unsafe fn send_obj(obj: *mut c_void, sel: *mut c_void) -> *mut c_void {
        if obj.is_null() || sel.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            if !responds_to(obj, sel) {
                return std::ptr::null_mut();
            }
            let msg: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            msg(obj, sel)
        }
    }

    unsafe fn send_f64(obj: *mut c_void, sel: *mut c_void) -> Option<f64> {
        if obj.is_null() || sel.is_null() {
            return None;
        }
        unsafe {
            if !responds_to(obj, sel) {
                return None;
            }
            let msg: unsafe extern "C" fn(*mut c_void, *mut c_void) -> f64 =
                std::mem::transmute(objc_msgSend as *const ());
            let value = msg(obj, sel);
            value.is_finite().then_some(value)
        }
    }

    fn valid_corner_radius(value: Option<f64>) -> Option<f64> {
        value.filter(|&r| r > 0.0 && r <= MAX_CORNER_RADIUS)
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

    fn window_corner_radius(ns_window: *mut c_void) -> f64 {
        if ns_window.is_null() {
            return 0.0;
        }
        unsafe {
            let sel_style_mask = sel_registerName(c"styleMask".as_ptr());
            if responds_to(ns_window, sel_style_mask) {
                let msg_usize: unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize =
                    std::mem::transmute(objc_msgSend as *const ());
                if (msg_usize(ns_window, sel_style_mask) & NS_WINDOW_STYLE_MASK_FULL_SCREEN) != 0 {
                    return 0.0;
                }
            }

            let sel_private_radius = sel_registerName(c"_cornerRadius".as_ptr());
            if let Some(r) = valid_corner_radius(send_f64(ns_window, sel_private_radius)) {
                return r;
            }

            let content_view = send_obj(ns_window, sel_registerName(c"contentView".as_ptr()));
            let superview = send_obj(content_view, sel_registerName(c"superview".as_ptr()));
            if let Some(r) = valid_corner_radius(send_f64(superview, sel_private_radius)) {
                return r;
            }

            let frame_layer = send_obj(superview, sel_registerName(c"layer".as_ptr()));
            let sel_layer_radius = sel_registerName(c"cornerRadius".as_ptr());
            valid_corner_radius(send_f64(frame_layer, sel_layer_radius)).unwrap_or(0.0)
        }
    }

    unsafe fn clip_layer_to_radius(layer: *mut c_void, radius: f64) -> bool {
        if layer.is_null() {
            return false;
        }
        unsafe {
            let mut changed = false;
            let should_mask = radius > 0.0;

            let sel_radius = sel_registerName(c"cornerRadius".as_ptr());
            let sel_set_radius = sel_registerName(c"setCornerRadius:".as_ptr());
            let current_radius = send_f64(layer, sel_radius).unwrap_or(-1.0);
            if (current_radius - radius).abs() > 0.01 && responds_to(layer, sel_set_radius) {
                let msg_set_f64: unsafe extern "C" fn(*mut c_void, *mut c_void, f64) =
                    std::mem::transmute(objc_msgSend as *const ());
                msg_set_f64(layer, sel_set_radius, radius);
                changed = true;
            }

            let sel_masks = sel_registerName(c"masksToBounds".as_ptr());
            let sel_set_masks = sel_registerName(c"setMasksToBounds:".as_ptr());
            let current_masks = if responds_to(layer, sel_masks) {
                let msg_bool: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_schar =
                    std::mem::transmute(objc_msgSend as *const ());
                msg_bool(layer, sel_masks) != 0
            } else {
                !should_mask
            };
            if current_masks != should_mask && responds_to(layer, sel_set_masks) {
                let msg_set_bool: unsafe extern "C" fn(*mut c_void, *mut c_void, c_schar) =
                    std::mem::transmute(objc_msgSend as *const ());
                msg_set_bool(layer, sel_set_masks, c_schar::from(should_mask));
                changed = true;
            }

            if should_mask {
                let sel_set_curve = sel_registerName(c"setCornerCurve:".as_ptr());
                if responds_to(layer, sel_set_curve) {
                    let ns_string_cls = objc_getClass(c"NSString".as_ptr());
                    let sel_with_utf8 = sel_registerName(c"stringWithUTF8String:".as_ptr());
                    if !ns_string_cls.is_null() && responds_to(ns_string_cls, sel_with_utf8) {
                        let msg_str: unsafe extern "C" fn(
                            *mut c_void,
                            *mut c_void,
                            *const c_char,
                        ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
                        let curve = msg_str(ns_string_cls, sel_with_utf8, c"continuous".as_ptr());
                        if !curve.is_null() {
                            let msg_set_obj: unsafe extern "C" fn(
                                *mut c_void,
                                *mut c_void,
                                *mut c_void,
                            ) = std::mem::transmute(objc_msgSend as *const ());
                            msg_set_obj(layer, sel_set_curve, curve);
                        }
                    }
                }
            }

            changed
        }
    }

    unsafe fn ensure_view_layer(view: *mut c_void) -> *mut c_void {
        if view.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            let sel_layer = sel_registerName(c"layer".as_ptr());
            let mut layer = send_obj(view, sel_layer);
            if layer.is_null() {
                let sel_wants_layer = sel_registerName(c"setWantsLayer:".as_ptr());
                if responds_to(view, sel_wants_layer) {
                    let msg_set_bool: unsafe extern "C" fn(*mut c_void, *mut c_void, c_schar) =
                        std::mem::transmute(objc_msgSend as *const ());
                    msg_set_bool(view, sel_wants_layer, 1);
                }
                layer = send_obj(view, sel_layer);
            }
            layer
        }
    }

    fn apply_content_corner_clip(ns_window: *mut c_void) -> f64 {
        let radius = window_corner_radius(ns_window);
        if ns_window.is_null() {
            return radius;
        }
        unsafe {
            let content_view = send_obj(ns_window, sel_registerName(c"contentView".as_ptr()));
            if content_view.is_null() {
                return radius;
            }

            let content_layer = ensure_view_layer(content_view);
            let mut changed = clip_layer_to_radius(content_layer, radius);

            // Also clip NSThemeFrame (contentView.superview) so CUIWindowFrameLayer and
            // titlebar backdrop sublayers cannot bleed square corners past contentView.
            let superview = send_obj(content_view, sel_registerName(c"superview".as_ptr()));
            if !superview.is_null() {
                let frame_layer = ensure_view_layer(superview);
                changed |= clip_layer_to_radius(frame_layer, radius);
            }

            if changed {
                let sel_invalidate = sel_registerName(c"invalidateShadow".as_ptr());
                if responds_to(ns_window, sel_invalidate) {
                    let msg_void: unsafe extern "C" fn(*mut c_void, *mut c_void) =
                        std::mem::transmute(objc_msgSend as *const ());
                    msg_void(ns_window, sel_invalidate);
                }
            }
        }
        radius
    }

    pub fn apply_corner_clip_only(window: &WebviewWindow) -> f64 {
        window
            .ns_window()
            .ok()
            .map(apply_content_corner_clip)
            .unwrap_or(0.0)
    }

    fn resolved_blur_radius(active_translucent: bool, blur_radius: u32) -> c_int {
        if active_translucent {
            blur_radius.clamp(MIN_BLUR_RADIUS, MAX_BLUR_RADIUS) as c_int
        } else {
            0
        }
    }

    pub fn apply(
        window: &WebviewWindow,
        translucent: bool,
        blur_radius: u32,
    ) -> AppearanceCapabilities {
        let reduce = reduce_transparency_enabled();
        let active_translucent = translucent && !reduce;
        // Disable WindowServer background blur completely (0) when solid so no blurred
        // rectangle or rim peeks past the rounded window corners.
        let radius = resolved_blur_radius(active_translucent, blur_radius);
        let ns_win = window.ns_window().ok();

        if let Some(syms) = load_symbols() {
            // Ensure no sidebar vibrancy effect covers the custom blur radius.
            let _ = window.set_effects(None::<WindowEffectsConfig>);
            let corner_radius = if let Some(ns_win) = ns_win {
                let clipped_radius = apply_content_corner_clip(ns_win);
                if let Some(win_id) = ns_window_number(ns_win) {
                    unsafe {
                        let cid = (syms.main_connection_id)();
                        let _ = (syms.set_background_blur_radius)(cid, win_id, radius);
                    }
                }
                clipped_radius
            } else {
                0.0
            };
            return AppearanceCapabilities {
                blur_available: true,
                reduce_transparency: reduce,
                corner_radius,
            };
        }

        // Fallback when private symbol is missing: use native sidebar vibrancy effect.
        let corner_radius = ns_win.map(window_corner_radius).unwrap_or(0.0);
        if active_translucent {
            let _ = window.set_effects(Some(WindowEffectsConfig {
                effects: vec![Effect::Sidebar],
                state: Some(EffectState::FollowsWindowActiveState),
                radius: (corner_radius > 0.0).then_some(corner_radius),
                color: None,
                interactive: false,
            }));
        } else {
            let _ = window.set_effects(None::<WindowEffectsConfig>);
        }
        let applied_radius = ns_win.map(apply_content_corner_clip).unwrap_or(0.0);
        AppearanceCapabilities {
            blur_available: false,
            reduce_transparency: reduce,
            corner_radius: applied_radius,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn resolved_blur_radius_respects_mode_and_bounds() {
            assert_eq!(resolved_blur_radius(false, 20), 0);
            assert_eq!(resolved_blur_radius(true, 20), 20);
            assert_eq!(resolved_blur_radius(true, 0), MIN_BLUR_RADIUS as c_int);
            assert_eq!(resolved_blur_radius(true, 128), MAX_BLUR_RADIUS as c_int);
            assert!(load_symbols().is_some());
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
            corner_radius: 0.0,
        }
    }

    pub fn apply_corner_clip_only(_window: &WebviewWindow) -> f64 {
        0.0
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

pub fn apply_corner_clip_only(window: &WebviewWindow) -> f64 {
    macos::apply_corner_clip_only(window)
}

pub fn apply_window_blur(
    window: &WebviewWindow,
    translucent: bool,
    blur_radius: u32,
) -> AppearanceCapabilities {
    macos::apply(window, translucent, blur_radius)
}
