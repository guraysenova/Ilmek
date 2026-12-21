// The OS releases the lock on exit, including crashes. Keep its inode in place
// so competing launches always lock the same file.
use eframe::egui;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::Duration,
};

pub struct Instance {
    lock: File,
    request: PathBuf,
}

impl Drop for Instance {
    fn drop(&mut self) {
        // Release explicitly even if a concurrently spawned child still has
        // the descriptor between fork and exec.
        let _ = self.lock.unlock();
    }
}

impl Instance {
    pub fn acquire(dir: &Path, hidden: bool) -> io::Result<Option<Self>> {
        fs::create_dir_all(dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("dashboard.lock"))?;
        let request = dir.join("show.request");
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self { lock, request })),
            Err(fs::TryLockError::WouldBlock) => {
                if !hidden {
                    // Coalesce multiple launches without touching any existing file.
                    match File::create_new(request) {
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                        result => drop(result?),
                    }
                }
                Ok(None)
            }
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }
    pub fn request_listener(&self) -> impl FnOnce(egui::Context) + 'static {
        let request = self.request.clone();
        move |ctx| {
            #[cfg(target_os = "macos")]
            dock::install(ctx.clone());
            std::thread::spawn(move || loop {
                if request.exists() && fs::remove_file(&request).is_ok() {
                    request_show(&ctx);
                }
                std::thread::sleep(Duration::from_millis(250));
            });
        }
    }
}

pub fn request_show(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("restore-dashboard"), true));
    ctx.request_repaint();
}

pub fn take_show(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| {
        d.remove_temp::<bool>(egui::Id::new("restore-dashboard"))
            .unwrap_or_default()
    })
}

#[cfg(target_os = "macos")]
mod dock {
    use super::*;
    use objc2::{
        runtime::{AnyObject, Bool, MethodImplementation, Sel},
        sel, Encode,
    };
    use objc2_app_kit::NSApplication;
    use std::sync::OnceLock;

    static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
    type Callback = extern "C" fn(*const AnyObject, Sel, *const NSApplication, Bool) -> Bool;
    extern "C" fn reopen(_: *const AnyObject, _: Sel, _: *const NSApplication, _: Bool) -> Bool {
        if let Some(ctx) = CONTEXT.get() {
            request_show(ctx);
        }
        Bool::NO
    }

    pub fn install(ctx: egui::Context) {
        let main = objc2::MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(main);
        let Some(delegate) = app.delegate() else {
            return;
        };
        let object: &AnyObject = (&*delegate).as_ref();
        let _ = CONTEXT.set(ctx);
        let encoding =
            std::ffi::CString::new(format!("{}@:@{}", Bool::ENCODING, Bool::ENCODING)).unwrap();
        // SAFETY: add only the optional NSApplicationDelegate reopen callback
        // missing from winit. BOOL has different encodings on Intel and ARM.
        // class_addMethod never replaces an existing implementation.
        unsafe {
            objc2::ffi::class_addMethod(
                std::ptr::from_ref(object.class()).cast_mut(),
                sel!(applicationShouldHandleReopen:hasVisibleWindows:),
                (reopen as Callback).__imp(),
                encoding.as_ptr(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeat_launch_and_lock_release() {
        let dir = std::env::temp_dir().join(format!("dashboard-launch-{}", std::process::id()));
        let primary = Instance::acquire(&dir, true).unwrap().unwrap();
        assert!(Instance::acquire(&dir, true).unwrap().is_none());
        assert!(!primary.request.exists());
        for _ in 0..2 {
            assert!(Instance::acquire(&dir, false).unwrap().is_none());
            assert!(primary.request.is_file());
        }
        fs::remove_file(&primary.request).unwrap();
        drop(primary);
        assert!(Instance::acquire(&dir, false).unwrap().is_some());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restore_without_tray() {
        let ctx = egui::Context::default();
        let mut app = crate::Dashboard::default();
        app.settings.prefs.options.tray = false;
        request_show(&ctx);
        let frame = ctx.run(Default::default(), |ctx| app.tray_tick(ctx, false));
        let commands = &frame.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Minimized(false))));
        assert!(commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Visible(true))));
        assert!(commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Focus)));
        assert!(!take_show(&ctx));
    }
}
