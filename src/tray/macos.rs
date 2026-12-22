pub fn use_native_menu_tracking(icon: &tray_icon::TrayIcon) {
    extern "C" {
        fn ilmek_track_menu(menu: *const std::ffi::c_void);
    }
    let Some(main) = objc2::MainThreadMarker::new() else {
        return;
    };
    if let Some(menu) = icon.ns_status_item().and_then(|item| item.menu(main)) {
        // SAFETY: This is a retained NSMenu on the main thread. The menu
        // owns the observer, so rebuilding the tray also replaces it.
        unsafe { ilmek_track_menu(objc2::rc::Retained::as_ptr(&menu).cast()) }
    }
}
