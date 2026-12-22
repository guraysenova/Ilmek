// Run on a logged-in Mac. AppKit requires the process main thread.
// Put another app in full screen. Click Test, verify Finish test is visible,
// dismiss with Escape and check focus. Right-click Test and select Finish test.
#[cfg(target_os = "macos")]
#[path = "../src/tray/macos.rs"]
mod macos;

#[cfg(target_os = "macos")]
fn main() {
    use tray_icon::{
        menu::{Menu, MenuItem},
        TrayIconBuilder,
    };
    let main = objc2::MainThreadMarker::new().unwrap();
    let app = objc2_app_kit::NSApplication::sharedApplication(main);
    app.setActivationPolicy(objc2_app_kit::NSApplicationActivationPolicy::Regular);
    let menu = Menu::new();
    menu.append(&MenuItem::new("Finish test", true, None))
        .unwrap();
    let icon = TrayIconBuilder::new()
        .with_title("Test")
        .with_menu(Box::new(menu))
        .build()
        .unwrap();
    macos::use_native_menu_tracking(&icon);
    tray_icon::menu::MenuEvent::set_event_handler(Some(|_: tray_icon::menu::MenuEvent| {
        let main = objc2::MainThreadMarker::new().unwrap();
        let app = objc2_app_kit::NSApplication::sharedApplication(main);
        app.stop(None);
    }));
    app.run();
    assert_eq!(
        app.activationPolicy(),
        objc2_app_kit::NSApplicationActivationPolicy::Regular
    );
}

#[cfg(not(target_os = "macos"))]
fn main() {}
