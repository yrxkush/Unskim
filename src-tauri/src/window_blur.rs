use serde::Serialize;
use tauri::WebviewWindow;

pub const MIN_BLUR_RADIUS: u32 = 1;
pub const MAX_BLUR_RADIUS: u32 = 64;

/// Decides whether the app icon should use the dark variant (`true`) or light variant (`false`).
///
/// - On macOS: ignores both macOS Dark/Light mode and the in-app theme. Reads System Settings ->
///   Appearance -> Icon & widget style (`AppleIconAppearanceTheme`):
///   - absent / `"RegularLight"` (Default) -> light icon (`false`)
///   - `"RegularDark"` / `"ClearDark"` / `"TintedDark"` (Dark) -> dark icon (`true`)
///   - any other style (Clear/Tinted/Automatic) -> dark icon default (`true`)
/// - On Windows: follows the active theme polarity (light mode -> light icon, dark mode -> dark icon).
pub fn resolve_app_icon_is_dark(
    is_macos: bool,
    mac_icon_style: Option<&str>,
    app_theme_is_dark: bool,
) -> bool {
    if is_macos {
        match mac_icon_style.map(str::trim) {
            None | Some("") | Some("RegularLight") => false,
            Some("RegularDark") | Some("ClearDark") | Some("TintedDark") => true,
            Some(_) => true,
        }
    } else {
        app_theme_is_dark
    }
}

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
    use std::sync::atomic::{AtomicI8, Ordering};
    use std::sync::{Mutex, OnceLock};
    use tauri::WebviewWindow;
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::{Effect, EffectState};

    const ICON_DARK_PNG: &[u8] = include_bytes!("../icons/icon-dark.png");
    const ICON_LIGHT_PNG: &[u8] = include_bytes!("../icons/icon-light.png");
    const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    static LAST_ICON_VARIANT: AtomicI8 = AtomicI8::new(-1);

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFPreferencesAnyApplication: *const c_void;
        fn CFPreferencesAppSynchronize(application_id: *const c_void) -> u8;
        fn CFPreferencesCopyAppValue(
            key: *const c_void,
            application_id: *const c_void,
        ) -> *const c_void;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFStringGetTypeID() -> usize;
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFStringGetCString(
            the_string: *const c_void,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    fn read_cf_pref_string(key_cstr: &std::ffi::CStr) -> Option<String> {
        unsafe {
            let key = CFStringCreateWithCString(
                std::ptr::null(),
                key_cstr.as_ptr(),
                CF_STRING_ENCODING_UTF8,
            );
            if key.is_null() {
                return None;
            }
            let _ = CFPreferencesAppSynchronize(kCFPreferencesAnyApplication);
            let value = CFPreferencesCopyAppValue(key, kCFPreferencesAnyApplication);
            CFRelease(key);
            if value.is_null() {
                return None;
            }
            let result = if CFGetTypeID(value) == CFStringGetTypeID() {
                let mut buf = [0u8; 128];
                let ok = CFStringGetCString(
                    value,
                    buf.as_mut_ptr().cast(),
                    buf.len() as isize,
                    CF_STRING_ENCODING_UTF8,
                );
                if ok != 0 {
                    let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                    std::str::from_utf8(&buf[..len]).ok().map(str::to_string)
                } else {
                    None
                }
            } else {
                None
            };
            CFRelease(value);
            result
        }
    }

    fn read_mac_icon_appearance_theme() -> Option<String> {
        read_cf_pref_string(c"AppleIconAppearanceTheme")
    }

    fn read_mac_double_click_action() -> Option<String> {
        read_cf_pref_string(c"AppleActionOnDoubleClick")
    }

    unsafe extern "C" {
        fn md_toggle_window_zoom(ns_window_ptr: *mut c_void);
    }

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
        last_emitted_corner_radius: Option<i64>,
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

    pub fn set_app_icon_theme(app_theme_is_dark: bool) {
        let style = read_mac_icon_appearance_theme();
        let dark = super::resolve_app_icon_is_dark(true, style.as_deref(), app_theme_is_dark);
        apply_dock_icon(dark);
    }

    pub fn sync_app_icon_on_focus() {
        set_app_icon_theme(false);
    }

    fn apply_dock_icon(dark: bool) {
        let target: i8 = if dark { 1 } else { 0 };
        if LAST_ICON_VARIANT.load(Ordering::Relaxed) == target {
            return;
        }
        let bytes = if dark { ICON_DARK_PNG } else { ICON_LIGHT_PNG };
        unsafe {
            let ns_data_cls = objc_getClass(c"NSData".as_ptr());
            let ns_image_cls = objc_getClass(c"NSImage".as_ptr());
            let ns_app_cls = objc_getClass(c"NSApplication".as_ptr());
            if ns_data_cls.is_null() || ns_image_cls.is_null() || ns_app_cls.is_null() {
                return;
            }
            let sel_data = sel_registerName(c"dataWithBytes:length:".as_ptr());
            let sel_alloc = sel_registerName(c"alloc".as_ptr());
            let sel_init_data = sel_registerName(c"initWithData:".as_ptr());
            let sel_shared = sel_registerName(c"sharedApplication".as_ptr());
            let sel_set_icon = sel_registerName(c"setApplicationIconImage:".as_ptr());
            let sel_release = sel_registerName(c"release".as_ptr());
            if sel_data.is_null()
                || sel_alloc.is_null()
                || sel_init_data.is_null()
                || sel_shared.is_null()
                || sel_set_icon.is_null()
                || sel_release.is_null()
            {
                return;
            }
            let msg_data: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                *const c_void,
                usize,
            ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let msg_obj: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_obj_arg: unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                *mut c_void,
            ) -> *mut c_void = std::mem::transmute(objc_msgSend as *const ());
            let msg_void_arg: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) =
                std::mem::transmute(objc_msgSend as *const ());
            let msg_void: unsafe extern "C" fn(*mut c_void, *mut c_void) =
                std::mem::transmute(objc_msgSend as *const ());

            let data = msg_data(ns_data_cls, sel_data, bytes.as_ptr().cast(), bytes.len());
            if data.is_null() {
                return;
            }
            let allocated = msg_obj(ns_image_cls, sel_alloc);
            if allocated.is_null() {
                return;
            }
            let image = msg_obj_arg(allocated, sel_init_data, data);
            if image.is_null() {
                return;
            }
            let app = msg_obj(ns_app_cls, sel_shared);
            if !app.is_null() {
                msg_void_arg(app, sel_set_icon, image);
                LAST_ICON_VARIANT.store(target, Ordering::Relaxed);
            }
            msg_void(image, sel_release);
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

    pub fn handle_window_resized(window: &WebviewWindow) -> Option<f64> {
        let Ok(ns_win) = window.ns_window() else {
            return None;
        };
        let fullscreen = is_window_fullscreen(ns_win);
        let (state_changed, left_fullscreen, active_radius) = blur_state()
            .lock()
            .map(|mut s| {
                let changed = s.was_fullscreen != fullscreen;
                let left = s.was_fullscreen && !fullscreen;
                s.was_fullscreen = fullscreen;
                (changed, left, s.last_radius)
            })
            .unwrap_or((false, false, 0));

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

        // Only query and emit corner radius when fullscreen state flips or on first read,
        // preventing 60fps IPC floods during smooth window resize/zoom animations.
        let need_emit = state_changed
            || blur_state()
                .lock()
                .map(|s| s.last_emitted_corner_radius.is_none())
                .unwrap_or(false);
        if !need_emit {
            return None;
        }
        let radius = window_corner_radius(ns_win);
        let rounded = radius.round() as i64;
        let should_emit = blur_state()
            .lock()
            .map(|mut s| {
                let prev = s.last_emitted_corner_radius;
                s.last_emitted_corner_radius = Some(rounded);
                prev != Some(rounded)
            })
            .unwrap_or(true);
        should_emit.then_some(radius)
    }

    pub fn toggle_window_zoom(window: &WebviewWindow) {
        let action = read_mac_double_click_action();
        match action.as_deref() {
            Some("None") => return,
            Some("Minimize") => {
                let _ = window.minimize();
                return;
            }
            _ => {}
        }
        if let Ok(ns_win) = window.ns_window() {
            unsafe {
                md_toggle_window_zoom(ns_win);
            }
        }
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
        AppearanceCapabilities {
            blur_available: false,
            reduce_transparency: reduce,
            corner_radius,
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

        #[test]
        fn resolve_app_icon_follows_mac_icon_style_and_windows_theme() {
            // macOS Default (absent or RegularLight) -> light icon even when Mac/app is dark.
            assert!(!super::super::resolve_app_icon_is_dark(true, None, true));
            assert!(!super::super::resolve_app_icon_is_dark(
                true,
                Some(""),
                true
            ));
            assert!(!super::super::resolve_app_icon_is_dark(
                true,
                Some("RegularLight"),
                true
            ));
            // macOS Dark variants -> dark icon even when app theme is light.
            assert!(super::super::resolve_app_icon_is_dark(
                true,
                Some("RegularDark"),
                false
            ));
            assert!(super::super::resolve_app_icon_is_dark(
                true,
                Some("ClearDark"),
                false
            ));
            assert!(super::super::resolve_app_icon_is_dark(
                true,
                Some("TintedDark"),
                false
            ));
            // macOS other styles -> dark icon default.
            assert!(super::super::resolve_app_icon_is_dark(
                true,
                Some("ClearLight"),
                false
            ));
            assert!(super::super::resolve_app_icon_is_dark(
                true,
                Some("TintedLight"),
                false
            ));
            // Windows -> follows active theme polarity (light -> light, dark -> dark).
            assert!(!super::super::resolve_app_icon_is_dark(false, None, false));
            assert!(super::super::resolve_app_icon_is_dark(false, None, true));
        }
    }
}

#[cfg(target_os = "windows")]
mod macos {
    use super::AppearanceCapabilities;
    use tauri::WebviewWindow;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;

    fn read_windows_transparency_enabled() -> bool {
        let mut value: u32 = 1;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("EnableTransparency"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        if status.is_ok() { value != 0 } else { true }
    }

    pub fn capabilities() -> AppearanceCapabilities {
        let transparency_on = read_windows_transparency_enabled();
        AppearanceCapabilities {
            blur_available: true,
            reduce_transparency: !transparency_on,
            corner_radius: 0.0,
        }
    }

    pub fn current_corner_radius(_window: &WebviewWindow) -> f64 {
        0.0
    }

    pub fn handle_window_resized(_window: &WebviewWindow) -> Option<f64> {
        None
    }

    pub fn toggle_window_zoom(window: &WebviewWindow) {
        if window.is_maximized().unwrap_or(false) {
            let _ = window.unmaximize();
        } else {
            let _ = window.maximize();
        }
    }

    pub fn set_app_icon_theme(app_theme_is_dark: bool) {
        let _dark = super::resolve_app_icon_is_dark(false, None, app_theme_is_dark);
    }

    pub fn sync_app_icon_on_focus() {}

    pub fn apply(
        window: &WebviewWindow,
        translucent: bool,
        _blur_radius: u32,
        _force_reclip: bool,
    ) -> AppearanceCapabilities {
        let caps = capabilities();
        if translucent && !caps.reduce_transparency {
            // Prefer fast Win11 Mica; fall back to Acrylic on Win10 1809+.
            if window_vibrancy::apply_mica(window, None).is_err() {
                let _ = window_vibrancy::apply_acrylic(window, Some((30, 30, 32, 160)));
            }
        } else {
            let _ = window_vibrancy::clear_mica(window);
            let _ = window_vibrancy::clear_acrylic(window);
        }
        caps
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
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

    pub fn current_corner_radius(_window: &WebviewWindow) -> f64 {
        0.0
    }

    pub fn handle_window_resized(_window: &WebviewWindow) -> Option<f64> {
        None
    }

    pub fn toggle_window_zoom(window: &WebviewWindow) {
        if window.is_maximized().unwrap_or(false) {
            let _ = window.unmaximize();
        } else {
            let _ = window.maximize();
        }
    }

    pub fn set_app_icon_theme(app_theme_is_dark: bool) {
        let _dark = super::resolve_app_icon_is_dark(false, None, app_theme_is_dark);
        // On Windows, apply `_dark` (light icon for light mode, dark icon for dark mode)
        // via `window.set_icon` once the Windows build target and `image-png` feature are enabled.
    }

    pub fn sync_app_icon_on_focus() {}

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

pub fn handle_window_resized(window: &WebviewWindow) -> Option<f64> {
    macos::handle_window_resized(window)
}

pub fn toggle_window_zoom(window: &WebviewWindow) {
    macos::toggle_window_zoom(window)
}

pub fn apply_window_blur(
    window: &WebviewWindow,
    translucent: bool,
    blur_radius: u32,
    force_reclip: bool,
) -> AppearanceCapabilities {
    macos::apply(window, translucent, blur_radius, force_reclip)
}

pub fn set_app_icon_theme(app_theme_is_dark: bool) {
    macos::set_app_icon_theme(app_theme_is_dark);
}

pub fn sync_app_icon_on_focus() {
    macos::sync_app_icon_on_focus();
}
