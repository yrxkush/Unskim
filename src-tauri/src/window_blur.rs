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
    pub close_button_center_y: Option<f64>,
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{AppearanceCapabilities, MAX_BLUR_RADIUS, MIN_BLUR_RADIUS};
    use std::ffi::{c_char, c_int, c_schar, c_void};
    use std::sync::{Mutex, OnceLock};
    use tauri::WebviewWindow;
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::{Effect, EffectState};

    const RTLD_LAZY: c_int = 0x1;
    const RTLD_DEFAULT: *mut c_void = (-2isize) as *mut c_void;
    const NS_WINDOW_STYLE_MASK_FULL_SCREEN: usize = 1 << 14;
    const MAX_CORNER_RADIUS: f64 = 64.0;
    // Wait 8 display-link frames before releasing `_setCornerRadius:` back to AppKit
    // so WindowServer renders the re-sent corner shape after blur turns on.
    const CORNER_RECLIP_FRAMES: i32 = 8;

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
        fn objc_allocateClassPair(
            superclass: *mut c_void,
            name: *const c_char,
            extra_bytes: usize,
        ) -> *mut c_void;
        fn objc_registerClassPair(cls: *mut c_void);
        fn class_addMethod(
            cls: *mut c_void,
            name: *mut c_void,
            imp: *const c_void,
            types: *const c_char,
        ) -> c_schar;
        fn objc_retain(obj: *mut c_void) -> *mut c_void;
        fn objc_release(obj: *mut c_void);
    }

    struct BlurSymbols {
        main_connection_id: MainConnFn,
        set_background_blur_radius: SetBlurFn,
    }

    #[derive(Default)]
    struct WindowBlurState {
        last_radius: c_int,
        was_fullscreen: bool,
    }

    struct ActiveReclip {
        target: *mut c_void,
        display_link: *mut c_void,
        window: *mut c_void,
        frames_left: i32,
    }

    // All reads/writes happen strictly on the AppKit main thread.
    unsafe impl Send for ActiveReclip {}

    struct ObjCClassPtr(*mut c_void);
    unsafe impl Send for ObjCClassPtr {}
    unsafe impl Sync for ObjCClassPtr {}

    fn blur_state() -> &'static Mutex<WindowBlurState> {
        static STATE: OnceLock<Mutex<WindowBlurState>> = OnceLock::new();
        STATE.get_or_init(|| Mutex::new(WindowBlurState::default()))
    }

    fn active_reclip() -> &'static Mutex<Option<ActiveReclip>> {
        static ACTIVE: OnceLock<Mutex<Option<ActiveReclip>>> = OnceLock::new();
        ACTIVE.get_or_init(|| Mutex::new(None))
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

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[cfg(target_arch = "aarch64")]
    pub fn close_button_center_y(ns_window: *mut c_void) -> Option<f64> {
        if ns_window.is_null() {
            return None;
        }
        unsafe {
            if is_window_fullscreen(ns_window) {
                return None;
            }
            let sel_std = sel_registerName(c"standardWindowButton:".as_ptr());
            let sel_hidden = sel_registerName(c"isHidden".as_ptr());
            let sel_frame = sel_registerName(c"frame".as_ptr());
            let sel_bounds = sel_registerName(c"bounds".as_ptr());
            let sel_convert = sel_registerName(c"convertRect:toView:".as_ptr());
            if !responds_to(ns_window, sel_std)
                || !responds_to(ns_window, sel_frame)
                || sel_convert.is_null()
            {
                return None;
            }
            let msg_btn: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let btn = msg_btn(ns_window, sel_std, 0);
            if btn.is_null() || send_bool(btn, sel_hidden) {
                return None;
            }
            if !responds_to(btn, sel_bounds) || !responds_to(btn, sel_convert) {
                return None;
            }
            let msg_rect: unsafe extern "C" fn(*mut c_void, *mut c_void) -> CGRect =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_convert: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                CGRect,
                *mut c_void,
            ) -> CGRect = std::mem::transmute(objc_msgSend as *const ());

            let win_frame = msg_rect(ns_window, sel_frame);
            let btn_bounds = msg_rect(btn, sel_bounds);
            let btn_in_win = msg_convert(btn, sel_convert, btn_bounds, std::ptr::null_mut());
            let center_y =
                win_frame.size.height - (btn_in_win.origin.y + btn_in_win.size.height * 0.5);
            if center_y.is_finite() && center_y > 8.0 && center_y < 60.0 {
                eprintln!("[topbar] native close button centerY={center_y:.2}px");
                Some(center_y)
            } else {
                None
            }
        }
    }

    #[cfg(not(target_arch = "aarch64"))]
    pub fn close_button_center_y(_ns_window: *mut c_void) -> Option<f64> {
        None
    }

    pub fn window_close_button_center_y(window: &WebviewWindow) -> Option<f64> {
        let ns_win = window.ns_window().ok()?;
        close_button_center_y(ns_win)
    }

    pub fn capabilities() -> AppearanceCapabilities {
        AppearanceCapabilities {
            blur_available: load_symbols().is_some(),
            reduce_transparency: reduce_transparency_enabled(),
            corner_radius: 0.0,
            close_button_center_y: None,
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

    unsafe fn send_bool(obj: *mut c_void, sel: *mut c_void) -> bool {
        if obj.is_null() || sel.is_null() {
            return false;
        }
        unsafe {
            if !responds_to(obj, sel) {
                return false;
            }
            let msg: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_schar =
                std::mem::transmute(objc_msgSend as *const ());
            msg(obj, sel) != 0
        }
    }

    unsafe fn set_private_corner_radius(ns_window: *mut c_void, radius: f64) {
        if ns_window.is_null() {
            return;
        }
        unsafe {
            let sel_set = sel_registerName(c"_setCornerRadius:".as_ptr());
            if responds_to(ns_window, sel_set) {
                let msg_set_f64: unsafe extern "C" fn(*mut c_void, *mut c_void, f64) =
                    std::mem::transmute(objc_msgSend as *const ());
                msg_set_f64(ns_window, sel_set, radius);
            }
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

    fn is_window_fullscreen(ns_window: *mut c_void) -> bool {
        if ns_window.is_null() {
            return false;
        }
        unsafe {
            let sel_style_mask = sel_registerName(c"styleMask".as_ptr());
            if responds_to(ns_window, sel_style_mask) {
                let msg_usize: unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize =
                    std::mem::transmute(objc_msgSend as *const ());
                return (msg_usize(ns_window, sel_style_mask) & NS_WINDOW_STYLE_MASK_FULL_SCREEN)
                    != 0;
            }
            false
        }
    }

    fn window_corner_radius(ns_window: *mut c_void) -> f64 {
        if ns_window.is_null() || is_window_fullscreen(ns_window) {
            return 0.0;
        }
        unsafe {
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

    fn resolved_blur_radius(active_translucent: bool, blur_radius: u32) -> c_int {
        if active_translucent {
            blur_radius.clamp(MIN_BLUR_RADIUS, MAX_BLUR_RADIUS) as c_int
        } else {
            0
        }
    }

    fn should_reclip(
        prev_radius: c_int,
        next_radius: c_int,
        is_visible: bool,
        force_reclip: bool,
        left_fullscreen: bool,
    ) -> bool {
        if next_radius <= 0 || !is_visible {
            return false;
        }
        prev_radius == 0 || force_reclip || left_fullscreen
    }

    fn common_run_loop_mode() -> *mut c_void {
        unsafe {
            let sym = dlsym(RTLD_DEFAULT, c"NSRunLoopCommonModes".as_ptr());
            if !sym.is_null() {
                let mode = *(sym as *const *mut c_void);
                if !mode.is_null() {
                    return mode;
                }
            }
            let ns_string_cls = objc_getClass(c"NSString".as_ptr());
            let sel_with_utf8 = sel_registerName(c"stringWithUTF8String:".as_ptr());
            if !ns_string_cls.is_null() && responds_to(ns_string_cls, sel_with_utf8) {
                let msg_str: unsafe extern "C" fn(
                    *mut c_void,
                    *mut c_void,
                    *const c_char,
                ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
                return msg_str(
                    ns_string_cls,
                    sel_with_utf8,
                    c"kCFRunLoopCommonModes".as_ptr(),
                );
            }
            std::ptr::null_mut()
        }
    }

    unsafe fn release_reclip(entry: ActiveReclip, restore_default_radius: bool) {
        unsafe {
            let sel_invalidate = sel_registerName(c"invalidate".as_ptr());
            if responds_to(entry.display_link, sel_invalidate) {
                let msg_void: unsafe extern "C" fn(*mut c_void, *mut c_void) =
                    std::mem::transmute(objc_msgSend as *const ());
                msg_void(entry.display_link, sel_invalidate);
            }
            if restore_default_radius {
                set_private_corner_radius(entry.window, 0.0);
            }
            objc_release(entry.display_link);
            objc_release(entry.window);
            objc_release(entry.target);
        }
    }

    fn cancel_active_reclip(restore_default_radius: bool) {
        let taken = active_reclip().lock().ok().and_then(|mut g| g.take());
        if let Some(entry) = taken {
            unsafe {
                release_reclip(entry, restore_default_radius);
            }
        }
    }

    unsafe extern "C" fn corner_reclip_tick(
        _this: *mut c_void,
        _sel: *mut c_void,
        _link: *mut c_void,
    ) {
        let finished = {
            let Ok(mut guard) = active_reclip().lock() else {
                return;
            };
            let Some(entry) = guard.as_mut() else {
                return;
            };
            entry.frames_left -= 1;
            if entry.frames_left <= 0 {
                guard.take()
            } else {
                None
            }
        };
        if let Some(entry) = finished {
            unsafe {
                release_reclip(entry, true);
            }
        }
    }

    fn reclip_target_class() -> *mut c_void {
        static CLS: OnceLock<ObjCClassPtr> = OnceLock::new();
        CLS.get_or_init(|| unsafe {
            let existing = objc_getClass(c"CornerReclipTarget".as_ptr());
            if !existing.is_null() {
                return ObjCClassPtr(existing);
            }
            let superclass = objc_getClass(c"NSObject".as_ptr());
            if superclass.is_null() {
                return ObjCClassPtr(std::ptr::null_mut());
            }
            let cls = objc_allocateClassPair(superclass, c"CornerReclipTarget".as_ptr(), 0);
            if cls.is_null() {
                return ObjCClassPtr(std::ptr::null_mut());
            }
            let sel_tick = sel_registerName(c"tick:".as_ptr());
            let _ = class_addMethod(
                cls,
                sel_tick,
                corner_reclip_tick as *const c_void,
                c"v@:@".as_ptr(),
            );
            objc_registerClassPair(cls);
            ObjCClassPtr(cls)
        })
        .0
    }

    /// Re-sends the window corner shape to WindowServer by pinning `_setCornerRadius:`
    /// to its current value for 8 display-link frames, then passing `0` to hand radius
    /// management back to AppKit.
    fn start_corner_reclip(ns_window: *mut c_void) {
        if ns_window.is_null() || is_window_fullscreen(ns_window) {
            return;
        }
        unsafe {
            let sel_get = sel_registerName(c"_cornerRadius".as_ptr());
            let sel_set = sel_registerName(c"_setCornerRadius:".as_ptr());
            let sel_dl = sel_registerName(c"displayLinkWithTarget:selector:".as_ptr());
            if !responds_to(ns_window, sel_get)
                || !responds_to(ns_window, sel_set)
                || !responds_to(ns_window, sel_dl)
            {
                return;
            }
            let Some(radius) = valid_corner_radius(send_f64(ns_window, sel_get)) else {
                return;
            };
            let target_cls = reclip_target_class();
            let mode = common_run_loop_mode();
            let run_loop_cls = objc_getClass(c"NSRunLoop".as_ptr());
            let sel_main_rl = sel_registerName(c"mainRunLoop".as_ptr());
            let sel_add_rl = sel_registerName(c"addToRunLoop:forMode:".as_ptr());
            let sel_alloc = sel_registerName(c"alloc".as_ptr());
            let sel_init = sel_registerName(c"init".as_ptr());
            let sel_tick = sel_registerName(c"tick:".as_ptr());
            if target_cls.is_null() || mode.is_null() || run_loop_cls.is_null() {
                return;
            }

            cancel_active_reclip(false);
            set_private_corner_radius(ns_window, radius);

            let msg_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let target = msg_obj(msg_obj(target_cls, sel_alloc), sel_init);
            if target.is_null() {
                set_private_corner_radius(ns_window, 0.0);
                return;
            }

            let msg_dl: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                *mut c_void,
                *mut c_void,
            ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let link = msg_dl(ns_window, sel_dl, target, sel_tick);
            if link.is_null() || !responds_to(link, sel_add_rl) {
                set_private_corner_radius(ns_window, 0.0);
                objc_release(target);
                return;
            }

            let main_rl = msg_obj(run_loop_cls, sel_main_rl);
            if main_rl.is_null() {
                set_private_corner_radius(ns_window, 0.0);
                objc_release(target);
                return;
            }

            let retained_link = objc_retain(link);
            let retained_window = objc_retain(ns_window);

            if let Ok(mut guard) = active_reclip().lock() {
                *guard = Some(ActiveReclip {
                    target,
                    display_link: retained_link,
                    window: retained_window,
                    frames_left: CORNER_RECLIP_FRAMES,
                });
            } else {
                set_private_corner_radius(ns_window, 0.0);
                objc_release(retained_link);
                objc_release(retained_window);
                objc_release(target);
                return;
            }

            let msg_add: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) =
                std::mem::transmute(objc_msgSend as *const ());
            msg_add(retained_link, sel_add_rl, main_rl, mode);
        }
    }

    pub fn current_corner_radius(window: &WebviewWindow) -> f64 {
        window
            .ns_window()
            .ok()
            .map(window_corner_radius)
            .unwrap_or(0.0)
    }

    pub fn handle_window_resized(window: &WebviewWindow) -> f64 {
        let Ok(ns_win) = window.ns_window() else {
            return 0.0;
        };
        let fullscreen = is_window_fullscreen(ns_win);
        let (left_fullscreen, active_radius) = blur_state()
            .lock()
            .map(|mut s| {
                let left = s.was_fullscreen && !fullscreen;
                s.was_fullscreen = fullscreen;
                (left, s.last_radius)
            })
            .unwrap_or((false, 0));

        if left_fullscreen
            && active_radius > 0
            && let Some(syms) = load_symbols()
            && let Some(win_id) = ns_window_number(ns_win)
        {
            unsafe {
                let cid = (syms.main_connection_id)();
                let _ = (syms.set_background_blur_radius)(cid, win_id, active_radius);
            }
            let visible = unsafe { send_bool(ns_win, sel_registerName(c"isVisible".as_ptr())) };
            if visible {
                start_corner_reclip(ns_win);
            }
        }
        window_corner_radius(ns_win)
    }

    pub fn apply(
        window: &WebviewWindow,
        translucent: bool,
        blur_radius: u32,
        force_reclip: bool,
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
                let fullscreen = is_window_fullscreen(ns_win);
                let (prev_radius, left_fullscreen) = blur_state()
                    .lock()
                    .map(|mut s| {
                        let prev = s.last_radius;
                        let left = s.was_fullscreen && !fullscreen;
                        s.last_radius = radius;
                        s.was_fullscreen = fullscreen;
                        (prev, left)
                    })
                    .unwrap_or((0, false));

                if let Some(win_id) = ns_window_number(ns_win) {
                    unsafe {
                        let cid = (syms.main_connection_id)();
                        let _ = (syms.set_background_blur_radius)(cid, win_id, radius);
                    }
                }

                if radius == 0 {
                    cancel_active_reclip(true);
                    unsafe {
                        set_private_corner_radius(ns_win, 0.0);
                    }
                } else {
                    let visible =
                        unsafe { send_bool(ns_win, sel_registerName(c"isVisible".as_ptr())) };
                    if should_reclip(prev_radius, radius, visible, force_reclip, left_fullscreen) {
                        start_corner_reclip(ns_win);
                    }
                }

                window_corner_radius(ns_win)
            } else {
                0.0
            };
            let close_center_y = ns_win.and_then(close_button_center_y);
            return AppearanceCapabilities {
                blur_available: true,
                reduce_transparency: reduce,
                corner_radius,
                close_button_center_y: close_center_y,
            };
        }

        // Fallback when private symbol is missing: use native sidebar vibrancy effect.
        let corner_radius = ns_win.map(window_corner_radius).unwrap_or(0.0);
        let close_center_y = ns_win.and_then(close_button_center_y);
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
        AppearanceCapabilities {
            blur_available: false,
            reduce_transparency: reduce,
            corner_radius,
            close_button_center_y: close_center_y,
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

        #[test]
        fn should_reclip_covers_launch_toggle_theme_and_fullscreen_exit() {
            assert!(should_reclip(0, 20, true, false, false));
            assert!(!should_reclip(0, 20, false, false, false));
            assert!(!should_reclip(20, 0, true, true, true));
            assert!(!should_reclip(20, 24, true, false, false));
            assert!(should_reclip(20, 20, true, true, false));
            assert!(should_reclip(20, 20, true, false, true));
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
            close_button_center_y: None,
        }
    }

    pub fn window_close_button_center_y(_window: &WebviewWindow) -> Option<f64> {
        None
    }

    pub fn current_corner_radius(_window: &WebviewWindow) -> f64 {
        0.0
    }

    pub fn handle_window_resized(_window: &WebviewWindow) -> f64 {
        0.0
    }

    pub fn apply(
        _window: &WebviewWindow,
        _translucent: bool,
        _blur_radius: u32,
        _force_reclip: bool,
    ) -> AppearanceCapabilities {
        capabilities()
    }
}

pub fn get_capabilities() -> AppearanceCapabilities {
    macos::capabilities()
}

pub fn current_corner_radius(window: &WebviewWindow) -> f64 {
    macos::current_corner_radius(window)
}

pub fn handle_window_resized(window: &WebviewWindow) -> f64 {
    macos::handle_window_resized(window)
}

pub fn close_button_center_y(window: &WebviewWindow) -> Option<f64> {
    macos::window_close_button_center_y(window)
}

pub fn apply_window_blur(
    window: &WebviewWindow,
    translucent: bool,
    blur_radius: u32,
    force_reclip: bool,
) -> AppearanceCapabilities {
    macos::apply(window, translucent, blur_radius, force_reclip)
}
