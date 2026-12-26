use super::*;
use std::time::{Duration, Instant};
pub fn icon() -> egui::IconData {
    egui::IconData {
        width: 128,
        height: 128,
        #[cfg(target_os = "macos")]
        rgba: include_bytes!("../assets/ilmek-mac.rgba").to_vec(),
        #[cfg(not(target_os = "macos"))]
        rgba: include_bytes!("../assets/ilmek.rgba").to_vec(),
    }
}
const FILTERS: [(&str, &str, &str); 3] = [
    ("view-incoming", "Incoming commits", "Behind"),
    ("view-outgoing", "Outgoing commits", "Ahead"),
    ("view-modified", "Local changes", "Modified"),
];
type Counts = [usize; FILTERS.len()];
fn status_counts(app: &Dashboard) -> Counts {
    let mut counts = [0; FILTERS.len()];
    for path in &app.repos {
        let info = app.details.get(path).and_then(|r| r.as_ref().ok());
        for (count, (_, _, key)) in counts.iter_mut().zip(FILTERS) {
            *count += usize::from(desk::matches_filter(key, info, false, false));
        }
    }
    counts
}
const SYNC_MENU: [(&str, &str); 3] = [("Fetch", "fetch-"), ("Pull", ""), ("Push", "push-")];
fn menu_labels(app: &Dashboard) -> Vec<String> {
    let mut labels = vec![format!("Pull all ({})", app.repos.len())];
    for c in &app.settings.categories {
        labels.push(format!("{} ({})", c.name, c.count(&app.repos)))
    }
    labels
}
fn targets(app: &Dashboard, action: &str) -> Vec<PathBuf> {
    let action = action
        .strip_prefix("push-")
        .or_else(|| action.strip_prefix("fetch-"))
        .unwrap_or(action);

    if matches!(action, "fetch" | "pull" | "push") {
        return app.repos.clone();
    }
    let Some(c) = action
        .strip_prefix("category-")
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| app.settings.categories.get(i))
    else {
        return vec![];
    };
    app.repos
        .iter()
        .filter(|p| c.includes(p))
        .cloned()
        .collect()
}
const ITEMS: [(&str, &str); 3] = [
    ("show", "Show Ilmek"),
    ("refresh", "Rescan folders"),
    ("quit", "Quit Ilmek"),
];
#[cfg(not(target_os = "linux"))]
pub struct Native {
    _icon: tray_icon::TrayIcon,
    #[cfg(windows)]
    light_taskbar: bool,
    #[cfg(windows)]
    icon_size: u32,
    #[cfg(windows)]
    checked: Instant,
    filters: Vec<tray_icon::menu::MenuItem>,
    counts: Counts,
}
#[cfg(not(target_os = "linux"))]
impl Native {
    fn start(ctx: egui::Context, labels: &[String], counts: Counts) -> Result<Self, String> {
        use tray_icon::{
            menu::{Menu, MenuEvent, MenuItem},
            Icon, TrayIconBuilder,
        };
        let menu = Menu::new();
        let mut filters = Vec::new();
        for (id, label) in ITEMS {
            if id == "refresh" {
                for ((key, label, _), count) in FILTERS.into_iter().zip(counts) {
                    let item = MenuItem::with_id(key, format!("{label} ({count})"), true, None);
                    menu.append(&item).map_err(|e| e.to_string())?;
                    filters.push(item);
                }
            }
            if id == "quit" {
                for (verb, prefix) in SYNC_MENU {
                    let title = labels[0].replacen("Pull", verb, 1);
                    menu.append(&MenuItem::with_id(
                        verb.to_lowercase(),
                        title,
                        !labels[0].ends_with("(0)"),
                        None,
                    ))
                    .map_err(|e| e.to_string())?;
                    let sub = tray_icon::menu::Submenu::new(
                        format!("{verb} all by category"),
                        labels.len() > 1,
                    );
                    for (i, label) in labels[1..].iter().enumerate() {
                        sub.append(&MenuItem::with_id(
                            format!("{prefix}category-{i}"),
                            label.replace('&', "&&"),
                            !label.ends_with("(0)"),
                            None,
                        ))
                        .map_err(|e| e.to_string())?
                    }
                    menu.append(&sub).map_err(|e| e.to_string())?;
                }
            }
            menu.append(&MenuItem::with_id(id, label, true, None))
                .map_err(|e| e.to_string())?
        }
        #[cfg(windows)]
        let light_taskbar = light_taskbar();
        #[cfg(not(windows))]
        let light_taskbar = false;
        #[cfg(windows)]
        let icon_size = small_icon_size();
        #[cfg(not(windows))]
        let icon_size = 128;
        let pixels = template_pixels(light_taskbar, icon_size);
        let icon = Icon::from_rgba(pixels, icon_size, icon_size).map_err(|e| e.to_string())?;
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| trigger(&ctx, &ev.id.0)));
        let builder = TrayIconBuilder::new();
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_as_template(true);
        let icon = builder
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .with_tooltip("Ilmek")
            .build()
            .map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        macos::use_native_menu_tracking(&icon);
        Ok(Self {
            _icon: icon,
            #[cfg(windows)]
            light_taskbar,
            #[cfg(windows)]
            icon_size,
            #[cfg(windows)]
            checked: Instant::now(),
            filters,
            counts,
        })
    }
    fn update_counts(&mut self, counts: Counts) {
        #[cfg(windows)]
        if self.checked.elapsed() >= Duration::from_secs(3) {
            self.checked = Instant::now();
            let light = light_taskbar();
            let size = small_icon_size();
            if light != self.light_taskbar || size != self.icon_size {
                if let Ok(icon) =
                    tray_icon::Icon::from_rgba(template_pixels(light, size), size, size)
                {
                    if self._icon.set_icon(Some(icon)).is_ok() {
                        self.light_taskbar = light;
                        self.icon_size = size;
                    }
                }
            }
        }
        for (i, (_, label, _)) in FILTERS.iter().enumerate() {
            if self.counts[i] != counts[i] {
                self.filters[i].set_text(format!("{label} ({})", counts[i]));
            }
        }
        self.counts = counts;
    }
}
#[cfg(target_os = "linux")]
struct Linux(egui::Context, Vec<String>, Counts);
#[cfg(target_os = "linux")]
impl ksni::Tray for Linux {
    fn id(&self) -> String {
        "ilmek".into()
    }
    fn title(&self) -> String {
        "Ilmek".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let light = self.0.system_theme() == Some(egui::Theme::Light);
        [16, 20, 22, 24, 32, 48, 64, 128]
            .into_iter()
            .map(|size| {
                let mut data = template_pixels(light, size);
                for px in data.chunks_exact_mut(4) {
                    px.rotate_right(1)
                }
                ksni::Icon {
                    width: size as i32,
                    height: size as i32,
                    data,
                }
            })
            .collect()
    }
    fn activate(&mut self, _: i32, _: i32) {
        trigger(&self.0, "show")
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let button = |id: String, label: String| -> ksni::MenuItem<Self> {
            ksni::menu::StandardItem {
                enabled: id.starts_with("view-") || !label.ends_with("(0)"),
                label,
                activate: Box::new(move |s: &mut Self| trigger(&s.0, &id)),
                ..Default::default()
            }
            .into()
        };
        let mut menu = vec![button("show".into(), ITEMS[0].1.into())];
        for ((key, label, _), count) in FILTERS.into_iter().zip(self.2) {
            menu.push(button(key.into(), format!("{label} ({count})")));
        }
        menu.push(button("refresh".into(), ITEMS[1].1.into()));
        for (verb, prefix) in SYNC_MENU {
            menu.push(button(
                verb.to_lowercase(),
                self.1[0].replacen("Pull", verb, 1),
            ));
            let sub = ksni::menu::SubMenu {
                label: format!("{verb} all by category"),
                submenu: self.1[1..]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| button(format!("{prefix}category-{i}"), l.clone()))
                    .collect(),
                ..Default::default()
            };
            menu.push(sub.into());
        }
        menu.push(button("quit".into(), ITEMS[2].1.into()));
        menu
    }
}
#[cfg(target_os = "linux")]
pub struct Native(ksni::blocking::Handle<Linux>, Counts);
#[cfg(target_os = "linux")]
impl Native {
    fn start(ctx: egui::Context, labels: &[String], counts: Counts) -> Result<Self, String> {
        use ksni::blocking::TrayMethods;
        Linux(ctx, labels.to_vec(), counts)
            .spawn()
            .map(|handle| Self(handle, counts))
            .map_err(|e| e.to_string())
    }
    fn update_counts(&mut self, counts: Counts) {
        if counts != self.1 && self.0.update(|tray| tray.2 = counts).is_some() {
            self.1 = counts;
        }
    }
}
#[cfg(target_os = "linux")]
impl Drop for Native {
    fn drop(&mut self) {
        self.0.shutdown().wait()
    }
}
fn trigger(ctx: &egui::Context, id: &str) {
    if id == "show" {
        instance::request_show(ctx);
        return;
    }
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<std::collections::VecDeque<String>>(egui::Id::new(
            "tray-events",
        ))
        .push_back(id.to_owned())
    });
    ctx.request_repaint()
}
fn next_action(ctx: &egui::Context) -> String {
    let (action, more) = ctx.data_mut(|d| {
        let queue = d.get_temp_mut_or_default::<std::collections::VecDeque<String>>(egui::Id::new(
            "tray-events",
        ));
        (queue.pop_front().unwrap_or_default(), !queue.is_empty())
    });
    if more {
        ctx.request_repaint();
    }
    action
}
fn source(repo: &str) -> bool {
    repo.split('/').count() == 2
        && repo.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
}
fn release_info(data: &[u8]) -> Result<String, String> {
    let release: serde_json::Value =
        serde_json::from_slice(data).map_err(|_| "Invalid GitHub release response")?;
    let tag = release["tag_name"]
        .as_str()
        .ok_or("No published version found")?;
    let version = semver::Version::parse(tag.trim_start_matches('v'))
        .map_err(|_| "Expected a version like v1.2.3")?;
    if version > semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap() {
        Ok(format!(
            "Version {version} available. Nothing was installed."
        ))
    } else {
        Ok(format!("Up to date · latest release {version}"))
    }
}
fn check_release(repo: &str) -> Result<String, String> {
    if !source(repo) {
        return Err("Set a GitHub release repository first.".into());
    }
    let out = assistant::curl()
        .args([
            "--max-time",
            "15",
            "--url",
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("No public release found. Check your connection and release source.".into());
    }
    release_info(&out.stdout)
}
fn update(repo: &str, key: &str) -> Result<String, String> {
    if !source(repo) {
        return Err("Enter a trusted GitHub owner/repository".into());
    }
    let pk = minisign_verify::PublicKey::from_base64(key).map_err(|e| e.to_string())?;
    let get = |endpoint: &str| -> Result<Vec<u8>, String> {
        let o = tools::gh()
            .args(["api", endpoint, "-H", "Accept: application/octet-stream"])
            .output()
            .map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(desk::clean(&String::from_utf8_lossy(&o.stderr)));
        }
        Ok(o.stdout)
    };
    let o = tools::gh()
        .args(["api", &format!("repos/{repo}/releases/latest")])
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(desk::clean(&String::from_utf8_lossy(&o.stderr)));
    }
    let release: serde_json::Value =
        serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?;
    let tag = release["tag_name"].as_str().ok_or("Missing release tag")?;
    let version = semver::Version::parse(tag.trim_start_matches('v')).map_err(|e| e.to_string())?;
    if version <= semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap() {
        return Ok("Up to date".into());
    }
    let asset = if cfg!(target_os = "macos") {
        "Ilmek-macos-universal"
    } else if cfg!(windows) {
        "Ilmek-windows-x64.exe"
    } else {
        "Ilmek-linux-x64"
    };
    let download = |name: &str| -> Result<Vec<u8>, String> {
        let id = release["assets"]
            .as_array()
            .and_then(|a| a.iter().find(|v| v["name"] == name))
            .and_then(|v| v["id"].as_u64())
            .ok_or_else(|| format!("Missing {name}"))?;
        get(&format!("repos/{repo}/releases/assets/{id}"))
    };
    let sig = download(&format!("{asset}.minisig"))?;
    let signature =
        minisign_verify::Signature::decode(std::str::from_utf8(&sig).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let binary = download(asset)?;
    pk.verify(&binary, &signature, false)
        .map_err(|e| e.to_string())?;
    if signature.trusted_comment() != format!("{repo} {tag} {asset}") {
        return Err("Signed release metadata mismatch".into());
    }
    let tmp = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(format!("ilmek-{}.new", std::process::id()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    use std::io::Write;
    file.write_all(&binary).map_err(|e| e.to_string())?;
    drop(file);
    let result = self_replace::self_replace(&tmp);
    let _ = fs::remove_file(tmp);
    result.map_err(|e| e.to_string())?;
    Ok(format!("Installed {version}. Restart Ilmek."))
}
impl studio::Options {
    pub fn configure_tray(&mut self, required: bool) {
        if required || !self.tray_configured {
            self.tray = true;
        }
        if !self.close_configured {
            self.hide_close = true;
        }
    }
}
fn show(ctx: &egui::Context) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        if let Some(main) = objc2::MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(main);
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
            app.unhide(None);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}
impl Dashboard {
    fn apply_tray_filter(&mut self) -> bool {
        let Some(filter) = self.nav.tray_filter.take() else {
            return false;
        };
        self.desk = Default::default();
        self.category = None;
        self.editing = false;
        self.nav.selected_only = false;
        self.nav.anchor = None;
        self.nav.shortcuts = Default::default();
        self.settings.prefs.query.clear();
        self.settings.prefs.filter = filter.into();
        true
    }
    fn finish_quit(&mut self, ctx: &egui::Context) {
        if self.rx.is_none() && self.studio.update_rx.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.status = "Quitting after current operations finish…".into();
        }
    }
    pub fn tray_tick(&mut self, ctx: &egui::Context, free: bool) {
        if self.studio.quit {
            self.finish_quit(ctx);
            return;
        }
        if instance::take_show(ctx) {
            show(ctx);
        }
        let labels =
            if self.settings.prefs.options.tray && (self.studio.tray_labels.is_empty() || free) {
                menu_labels(self)
            } else {
                self.studio.tray_labels.clone()
            };
        let changed = labels != self.studio.tray_labels;
        if changed {
            self.studio.tray = None;
            self.studio.tray_labels = labels.clone()
        }
        if labels.is_empty() {
            return;
        }
        let counts = status_counts(self);
        if let Some(native) = &mut self.studio.tray {
            native.update_counts(counts);
        }
        let opts = &mut self.settings.prefs.options;
        if opts.tray && self.studio.tray.is_none() {
            match Native::start(ctx.clone(), &labels, counts) {
                Ok(t) => self.studio.tray = Some(t),
                Err(e) => {
                    show(ctx);
                    opts.tray = false;
                    self.error = e
                }
            }
        }
        if !opts.tray {
            self.studio.tray = None;
            return;
        }
        let action = next_action(ctx);
        if action == "quit" {
            self.studio.quit = true;
        }
        if self.studio.quit {
            self.finish_quit(ctx);
            return;
        }
        if opts.hide_close && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false))
        }
        if let Some((_, _, filter)) = FILTERS.iter().find(|(id, _, _)| *id == action) {
            show(ctx);
            self.nav.tray_filter = Some(*filter);
        }
        if free && self.apply_tray_filter() {
            self.persist();
        }
        if action == "fetch"
            || action.starts_with("fetch-category-")
            || action == "pull"
            || action == "push"
            || action.starts_with("category-")
            || action.starts_with("push-category-")
        {
            let operation = if action.starts_with("fetch") {
                SyncAction::Fetch
            } else if action.starts_with("push") {
                SyncAction::Push
            } else {
                SyncAction::Pull
            };
            let verb = operation.label();
            if !free || self.editing || changed {
                self.status = format!("{verb} skipped · dashboard busy or categories changed");
                notify(self.status.clone());
                return;
            }
            let paths = targets(self, &action);
            if paths.is_empty() {
                notify(format!("{verb} skipped · no matching repositories"));
                return;
            }
            let defaults = tray_defaults(self, &action);
            self.begin_sync(paths, operation, Some(defaults));
            return;
        }
        if action == "refresh" && free {
            self.tray_background = true;
            self.refresh(true)
        }
    }
    fn start_update(&mut self, install: bool) {
        let o = &self.settings.prefs.options;
        let repo = o.repo.trim().to_string();
        let key = o.key.trim().to_string();
        let (tx, rx) = channel();
        self.studio.update_rx = Some(rx);
        self.studio.update_time = Some(Instant::now());
        self.studio.message = "Checking release…".into();
        thread::spawn(move || {
            let result = if install {
                update(&repo, &key)
            } else {
                check_release(&repo)
            };
            let _ = tx.send(result.unwrap_or_else(|e| format!("Update failed · {e}")));
        });
    }
    pub fn updates_tick(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.studio.update_rx {
            if let Ok(m) = rx.try_recv() {
                self.studio.message = m;
                self.studio.update_rx = None
            }
            ctx.request_repaint_after(Duration::from_millis(500));
        } else if self.settings.prefs.options.update {
            if self
                .studio
                .update_time
                .is_none_or(|t| t.elapsed().as_secs() >= 86400)
            {
                self.start_update(true)
            }
            ctx.request_repaint_after(Duration::from_secs(60))
        }
    }
    pub fn desktop(&mut self, ui: &mut egui::Ui) {
        #[cfg(target_os = "linux")]
        {
            ui.strong("Application launcher");
            ui.small("Keep Ilmek in a permanent location. Install the menu entry and icon for your account, or refresh them after moving the app.");
            if ui.button("Install or repair launcher").clicked() {
                match startup::install_launcher() {
                    Ok(()) => {
                        self.status =
                            "Launcher installed. Re-pin Ilmek from the application menu if needed."
                                .into()
                    }
                    Err(e) => self.error = format!("Could not install launcher · {e}"),
                }
            }
            ui.separator();
        }
        ui.strong("Window behavior");
        let o = &mut self.settings.prefs.options;
        let mut dirty = ui
            .add_enabled(
                !self.studio.login,
                egui::Checkbox::new(&mut o.tray, "Show tray icon"),
            )
            .on_disabled_hover_text("Turn off launch at login first")
            .changed();
        if dirty {
            o.tray_configured = true
        }
        if o.tray {
            if ui
                .checkbox(&mut o.hide_close, "Close window to tray")
                .changed()
            {
                dirty = true;
                o.close_configured = true;
            }
            if o.hide_close {
                ui.small("Use Show Ilmek to reopen the window or Quit Ilmek to exit.");
            }
        }
        ui.separator();
        ui.strong("Startup");
        let mut login = self.studio.login;
        if ui
            .add_enabled(
                login || self.studio.tray.is_some(),
                egui::Checkbox::new(&mut login, "Launch at login · tray only"),
            )
            .changed()
        {
            match startup::set(login) {
                Ok(()) => self.studio.login = login,
                Err(e) => self.error = format!("Could not change login setting · {e}"),
            }
        }
        ui.small(if !o.tray {
            "Enable the tray icon to use launch at login."
        } else {
            "Starts in the background. If you move the app, turn this off and on again."
        });
        if o.tray {
            if self.studio.tray.is_some() && ui.button("Hide now").clicked() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Visible(false))
            }
        }
        if dirty {
            self.persist()
        }
    }
    pub fn update_settings(&mut self, ui: &mut egui::Ui) {
        let o = &mut self.settings.prefs.options;
        let mut dirty = false;
        ui.strong(format!("Installed version  {}", env!("CARGO_PKG_VERSION")));
        let busy = self.studio.update_rx.is_some();
        let mut check = false;
        let mut install = false;
        ui.horizontal_wrapped(|ui| {
            dirty |= ui
                .add_enabled(
                    !busy && !o.update,
                    egui::TextEdit::singleline(&mut o.repo).hint_text("GitHub owner/repository"),
                )
                .changed();
            check = ui
                .add_enabled(
                    !busy && source(o.repo.trim()),
                    egui::Button::new("Check for updates"),
                )
                .clicked();
            if busy {
                ui.spinner();
            }
        });
        if !source(o.repo.trim()) {
            ui.weak("No release source configured. Enter a published GitHub repository to check for updates.");
        } else {
            ui.hyperlink_to(
                "Download releases",
                format!("https://github.com/{}/releases", o.repo.trim()),
            );
        }
        ui.weak("Checking reads the latest public release. It never installs files.");
        egui::CollapsingHeader::new("Signed installation and automatic updates").default_open(o.update).show(ui,|ui|{
            ui.label("Only use a publisher and Minisign public key you trust. Installation requires GitHub CLI and takes effect after restart.");
            dirty|=ui.add_enabled(!busy&&!o.update,egui::TextEdit::singleline(&mut o.key).hint_text("Minisign public key · base64")).changed();
            let ready=source(o.repo.trim())&&minisign_verify::PublicKey::from_base64(o.key.trim()).is_ok();
            dirty|=ui.add_enabled(!busy&&(ready||o.update),egui::Checkbox::new(&mut o.update,"Automatically check and install daily")).changed();
            install=ui.add_enabled(ready&&!busy,egui::Button::new("Check and install signed update")).clicked();
        });
        if dirty {
            self.studio.message.clear();
            self.persist();
        }
        if check || install {
            self.start_update(install);
        }
        ui.label(&self.studio.message);
    }
}

#[test]
fn updater_fails_closed() {
    assert!(!source("../test"));
    assert!(!source("host/team/repo"));
    assert!(source("team/repo"));
    assert!(update("team/repo", "bad key").is_err());
    assert!(!studio::Options::default().update);
}

#[test]
fn category_scope() {
    let mut dashboard = Dashboard::default();
    dashboard.repos = vec!["a".into(), "b".into()];
    dashboard.settings.selected.insert("a".into());
    dashboard.settings.categories.push(Category {
        name: "Work".into(),
        members: BTreeSet::from(["b".into(), "missing".into()]),
        ..Default::default()
    });
    assert_eq!(targets(&dashboard, "fetch"), dashboard.repos);
    assert_eq!(
        targets(&dashboard, "fetch-category-0"),
        vec![PathBuf::from("b")]
    );
    assert!(targets(&dashboard, "fetch-category-2").is_empty());
    assert_eq!(targets(&dashboard, "pull"), dashboard.repos);
    assert_eq!(targets(&dashboard, "category-0"), vec![PathBuf::from("b")]);
    assert!(targets(&dashboard, "category-2").is_empty());
    assert_eq!(menu_labels(&dashboard), ["Pull all (2)", "Work (1)"]);
    assert_eq!(icon().rgba.len(), 128 * 128 * 4);
}

#[cfg(windows)]
fn light_taskbar() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueA, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut light = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: Both strings are NUL-terminated and the buffer holds one DWORD.
    let status = unsafe {
        RegGetValueA(
            HKEY_CURRENT_USER,
            c"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
                .as_ptr()
                .cast(),
            c"SystemUsesLightTheme".as_ptr().cast(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut light as *mut u32).cast(),
            &mut size,
        )
    };
    status == 0 && light != 0
}

#[cfg(windows)]
fn small_icon_size() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    // SAFETY: SM_CXSMICON is a valid system metric and takes no pointers.
    unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 128) as u32
}

fn template_pixels(light: bool, size: u32) -> Vec<u8> {
    use image::{imageops, GrayImage};
    // Filter only the macOS mask so the loop stays open at small tray sizes.
    let mask =
        GrayImage::from_raw(128, 128, include_bytes!("../assets/tray.alpha").to_vec()).unwrap();
    let mask = if size == 128 {
        mask
    } else {
        imageops::resize(&mask, size, size, imageops::FilterType::Lanczos3)
    };
    let ink = if light { 15 } else { 255 };
    mask.as_raw()
        .iter()
        .flat_map(|&alpha| {
            // tray-icon passes the color channels directly to Win32 CreateIcon.
            #[cfg(windows)]
            let ink = ((ink as u16 * alpha as u16 + 127) / 255) as u8;
            [ink, ink, ink, alpha]
        })
        .collect()
}
fn tray_defaults(app: &Dashboard, action: &str) -> Defaults {
    let main = &app.settings.main;
    action
        .strip_prefix("push-category-")
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| app.settings.categories.get(i))
        .map(|c| &c.defaults)
        .filter(|d| !d.title.trim().is_empty())
        .unwrap_or(main)
        .clone()
}
pub fn summary(verb: &str, total: usize, results: &BTreeMap<PathBuf, (bool, String)>) -> String {
    let failed = results.values().filter(|v| !v.0).count();
    let skipped = results
        .values()
        .filter(|v| v.0 && v.1 == "No changes")
        .count();
    let done = results.len() - failed - skipped;
    let cancelled = total.saturating_sub(results.len());
    let mut message =
        format!("{verb} finished · {done} succeeded · {skipped} unchanged · {failed} failed");
    if cancelled > 0 {
        message.push_str(&format!(" · {cancelled} not run"))
    }
    message
}
#[cfg(test)]
pub fn notify(_: String) {}
#[cfg(all(not(test), any(windows, target_os = "linux")))]
fn notification_icon() -> std::io::Result<PathBuf> {
    let dir = dirs::cache_dir()
        .unwrap_or_else(|| config().parent().unwrap().into())
        .join("Ilmek");
    fs::create_dir_all(&dir)?;
    let path = dir.join("ilmek.png");
    let data = include_bytes!("../assets/ilmek.png");
    if fs::read(&path).ok().as_deref() != Some(data.as_slice()) {
        fs::write(&path, data)?;
    }
    Ok(path)
}
#[cfg(all(not(test), target_os = "macos"))]
pub fn notify(body: String) {
    extern "C" {
        fn dashboard_notify(body: *const std::ffi::c_char);
    }
    if let Ok(text) = std::ffi::CString::new(body) {
        // The native bridge copies the UTF-8 text before dispatching to the main queue.
        unsafe { dashboard_notify(text.as_ptr()) }
    }
}
#[cfg(all(not(test), not(target_os = "macos")))]
pub fn notify(body: String) {
    thread::spawn(move || {
        let icon = notification_icon().unwrap_or_else(|_| PathBuf::from("ilmek"));
        #[cfg(target_os = "linux")]
        let result = Command::new("notify-send")
            .args(["--app-name=Ilmek", "--icon"])
            .arg(&icon)
            .args(["Ilmek", &body])
            .output();
        #[cfg(windows)]
        let result = {
            use std::os::windows::process::CommandExt;
            Command::new("powershell.exe").creation_flags(0x08000000).env("ILMEK_ICON",&icon).env("ILMEK_NOTICE",&body).args(["-NoProfile","-NonInteractive","-Command",r#"
$ErrorActionPreference='Stop'
[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime] | Out-Null
[Windows.UI.Notifications.ToastNotification,Windows.UI.Notifications,ContentType=WindowsRuntime] | Out-Null
$xml=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastImageAndText02)
$xml.GetElementsByTagName('image').Item(0).SetAttribute('src',([System.Uri]::new($env:ILMEK_ICON)).AbsoluteUri)
$xml.GetElementsByTagName('text').Item(0).InnerText='Ilmek'
$xml.GetElementsByTagName('text').Item(1).InnerText=$env:ILMEK_NOTICE
$toast=[Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe').Show($toast)
"#]).output()
        };
        if !matches!(result,Ok(ref out) if out.status.success()) {
            eprintln!("Desktop notification unavailable")
        }
    });
}

#[test]
fn desktop_flare_has_a_graphite_tile() {
    let pixels = include_bytes!("../assets/ilmek.rgba");
    let at = |x: usize, y: usize| &pixels[(128 * y + x) * 4..(128 * y + x + 1) * 4];
    assert_eq!(at(0, 0)[3], 0);
    assert_eq!(at(64, 64)[3], 255);
    assert!(at(64, 44)[0] < 60);
    assert!(at(64, 25)[0] > 240 && at(64, 25)[1] > 110);
    assert!(at(90, 97)[0] > 240 && at(90, 97)[1] < 65);
}

#[test]
fn small_tray_icons_keep_the_loop_and_both_nodes() {
    for size in [16, 20, 22, 24, 32, 48, 64] {
        let pixels = template_pixels(false, size);
        let n = size as usize;
        let alpha = |x: usize, y: usize| pixels[4 * ((y * n / 128) * n + x * n / 128) + 3];
        assert_eq!(pixels.len(), n * n * 4);
        assert!(alpha(64, 42) < 32 && alpha(64, 100) < 32);
        for (x, y) in [(64, 21), (36, 100), (92, 100)] {
            assert!(alpha(x, y) > 128, "size {size} at {x},{y}");
        }
    }
}

#[test]
fn monochrome_menu_icon() {
    let rgba = template_pixels(false, 128);
    let dark = template_pixels(true, 128);
    assert!(rgba
        .chunks_exact(4)
        .zip(dark.chunks_exact(4))
        .all(|(a, b)| a[3] == b[3] && (b[3] != 255 || b[..3] == [15; 3])));
    assert!(rgba
        .chunks_exact(4)
        .all(|p| p[0..3] == [if cfg!(windows) { p[3] } else { 255 }; 3]));
    assert!(rgba.chunks_exact(4).any(|p| p[3] == 0));
    assert!(rgba.chunks_exact(4).any(|p| p[3] == 255));
    let alpha = |x: usize, y: usize| rgba[(y * 128 + x) * 4 + 3];
    assert_eq!(alpha(64, 39), 0); // Open center of the loop.
    assert_eq!(alpha(36, 100), 255);
    assert_eq!(alpha(92, 100), 255);
    assert_ne!(rgba, icon().rgba)
}
#[test]
fn tray_does_not_show_dashboard() {
    let ctx = egui::Context::default();
    for id in [
        "fetch",
        "fetch-category-0",
        "pull",
        "push",
        "category-0",
        "push-category-0",
        "refresh",
        "show",
    ] {
        let frame = ctx.run(Default::default(), |ctx| trigger(ctx, id));
        let raises = frame
            .viewport_output
            .values()
            .flat_map(|o| &o.commands)
            .any(|cmd| {
                matches!(
                    cmd,
                    egui::ViewportCommand::Visible(true) | egui::ViewportCommand::Focus
                )
            });
        assert!(!raises);
        assert_eq!(instance::take_show(&ctx), id == "show");
    }
}
#[test]
fn batch_counts() {
    let results = BTreeMap::from([
        (PathBuf::from("a"), (true, "No changes".into())),
        ("b".into(), (false, "failed".into())),
        ("c".into(), (true, "ok".into())),
    ]);
    assert_eq!(
        summary("Push", 4, &results),
        "Push finished · 1 succeeded · 1 unchanged · 1 failed · 1 not run"
    );
}
#[test]
fn tray_push_templates() {
    let root = std::env::temp_dir().join(format!("tray-template-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    output(&root, &["init", "--bare", "remote.git"]).unwrap();
    output(&root, &["clone", "remote.git", "sample"]).unwrap();
    let p = root.join("sample");
    let git_cmd = |args: &[&str]| output(&p, args).unwrap();
    for (k, v) in [
        ("user.name", "Test"),
        ("user.email", "test@example.org"),
        ("commit.gpgsign", "false"),
    ] {
        git_cmd(&["config", k, v]);
    }
    git_cmd(&["commit", "--allow-empty", "-m", "base"]);
    git_cmd(&["push", "-u", "origin", "HEAD"]);
    let mut app = Dashboard::default();
    app.repos = vec![p.clone()];
    app.settings.main = Defaults {
        title: "Workspace {repo}".into(),
        body: "Main description".into(),
    };
    app.settings.categories.push(Category {
        name: "Tools".into(),
        folders: Default::default(),
        excluded_members: Default::default(),
        ignored: Default::default(),
        members: BTreeSet::from([p.clone()]),
        defaults: Defaults {
            title: "Category {repo}".into(),
            body: "Tools description".into(),
        },
    });
    let submit = |app: &mut Dashboard, id: &str| {
        let paths = targets(app, id);
        assert_eq!(paths, vec![p.clone()]);
        app.begin_sync(paths, SyncAction::Push, Some(tray_defaults(app, id)));
        let events = app.rx.take().unwrap().into_iter().collect::<Vec<_>>();
        assert!(events
            .iter()
            .any(|e| matches!(e, Event::Result(_, true, _))));
    };
    app.category = Some(0);
    fs::write(p.join("notes"), "one").unwrap();
    submit(&mut app, "push");
    assert_eq!(
        git_cmd(&["log", "-1", "--format=%B", "@{u}"]),
        "Workspace sample\n\nMain description"
    );
    app.category = None;
    fs::write(p.join("notes"), "two").unwrap();
    submit(&mut app, "push-category-0");
    assert_eq!(
        git_cmd(&["log", "-1", "--format=%B", "@{u}"]),
        "Category sample\n\nTools description"
    );
    git_cmd(&["commit", "--allow-empty", "-m", "already committed"]);
    fs::write(p.join("notes"), "three").unwrap();
    submit(&mut app, "push-category-0");
    assert_eq!(
        git_cmd(&["log", "-1", "--format=%s", "@{u}"]),
        "already committed"
    );
    assert_eq!(git_cmd(&["show", "@{u}:notes"]), "two");
    app.settings.categories[0].defaults = Defaults::default();
    assert_eq!(
        tray_defaults(&app, "push-category-0").title,
        "Workspace {repo}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn close_defaults_and_explicit_preferences() {
    let mut opts = studio::Options::default();
    opts.configure_tray(false);
    assert!(opts.tray && opts.hide_close);
    opts.close_configured = true;
    opts.hide_close = false;
    opts.tray_configured = true;
    opts.tray = false;
    let mut saved: studio::Options =
        serde_json::from_slice(&serde_json::to_vec(&opts).unwrap()).unwrap();
    saved.configure_tray(false);
    assert!(!saved.tray && !saved.hide_close);
    saved.configure_tray(true);
    assert!(saved.tray && !saved.hide_close);
}

#[test]
fn explicit_quit_works_without_a_tray_and_waits_for_active_work() {
    let ctx = egui::Context::default();
    let mut app = Dashboard::default();
    app.studio.quit = true;
    let (_tx, rx) = channel();
    app.rx = Some(rx);
    for busy in [true, false] {
        if !busy {
            app.rx = None;
        }
        let frame = ctx.run(Default::default(), |ctx| app.tray_tick(ctx, !busy));
        assert_eq!(
            frame
                .viewport_output
                .values()
                .flat_map(|v| &v.commands)
                .any(|c| matches!(c, egui::ViewportCommand::Close)),
            !busy
        );
    }
}

#[test]
fn restoring_does_not_discard_tray_commands() {
    let ctx = egui::Context::default();
    trigger(&ctx, "pull");
    trigger(&ctx, "show");
    trigger(&ctx, "quit");
    assert!(instance::take_show(&ctx));
    assert_eq!(next_action(&ctx), "pull");
    assert_eq!(next_action(&ctx), "quit");
    assert_eq!(next_action(&ctx), "");
}

#[test]
fn mac_icon_has_transparent_margins() {
    let pixels = include_bytes!("../assets/ilmek-mac.rgba");
    let bounds: Vec<_> = pixels
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, px)| px[3] >= 128)
        .map(|(i, _)| i % 128)
        .collect();
    assert_eq!(bounds.iter().min(), Some(&13));
    assert_eq!(bounds.iter().max(), Some(&114));
}

#[test]
#[ignore = "Contacts the public Ilmek GitHub release API"]
fn public_release_smoke_test() {
    let message = check_release("guraysenova/Ilmek").unwrap();
    println!("{message}");
    assert!(message.starts_with("Up to date") || message.contains("available"));
}

#[test]
fn public_check_does_not_install() {
    let installed = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    let current = format!(r#"{{"tag_name":"v{installed}"}}"#);
    assert!(release_info(current.as_bytes())
        .unwrap()
        .starts_with("Up to date"));
    let mut next = installed;
    next.patch += 1;
    let upcoming = format!(r#"{{"tag_name":"v{next}"}}"#);
    assert_eq!(
        release_info(upcoming.as_bytes()).unwrap(),
        format!("Version {next} available. Nothing was installed.")
    );
    assert!(release_info(br#"{"tag_name":"v99.2.3"}"#)
        .unwrap()
        .contains("available"));
    assert!(release_info(br#"{"tag_name":"0.0.1"}"#)
        .unwrap()
        .contains("Up to date"));
    assert!(release_info(br#"{"tag_name":"unversioned"}"#).is_err());
}

#[test]
fn background_fetch_preserves_checkout() {
    let root = std::env::temp_dir().join(format!("tray-fetch-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    output(&root, &["init", "-b", "main", "remote"]).unwrap();
    let origin = root.join("remote");
    let commit = |msg: &str| {
        output(
            &origin,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-m",
                msg,
            ],
        )
        .unwrap()
    };
    commit("initial");
    output(&root, &["clone", "remote", "copy"]).unwrap();
    let repo = root.join("copy");
    let head = output(&repo, &["rev-parse", "HEAD"]).unwrap();
    fs::write(repo.join("notes"), "local").unwrap();
    commit("incoming");
    let mut app = Dashboard::default();
    app.begin_sync(
        vec![repo.clone()],
        SyncAction::Fetch,
        Some(Defaults::default()),
    );
    assert!(app.tray_background);
    assert_eq!(app.completion, Some(("Fetch".into(), 1)));
    let events = app.rx.take().unwrap().into_iter().collect::<Vec<_>>();
    assert!(events
        .iter()
        .any(|e| matches!(e,Event::Status(_,Ok(info)) if info.counts==Some((0,1)))));
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::Result(_, true, _))));
    assert_eq!(output(&repo, &["rev-parse", "HEAD"]).unwrap(), head);
    assert_eq!(fs::read_to_string(repo.join("notes")).unwrap(), "local");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn tray_filters_count_repositories_and_clear_unrelated_constraints() {
    let mut app = Dashboard::default();
    for (name, ahead, behind, changed) in [
        ("both", 3, 5, 12),
        ("incoming", 0, 4, 0),
        ("dirty", 0, 0, 2),
        ("clean", 0, 0, 0),
        ("old", 1, 1, 3),
    ] {
        app.details.insert(
            name.into(),
            Ok(RepoStatus {
                counts: Some((ahead, behind)),
                changed,
                ..Default::default()
            }),
        );
        if name != "old" {
            app.repos.push(name.into())
        }
    }
    app.repos.push("unknown".into());
    app.settings.selected.insert("clean".into());
    assert_eq!(status_counts(&app), [2, 1, 2]);
    for ((_, _, filter), expected) in FILTERS.into_iter().zip(["Behind", "Ahead", "Modified"]) {
        app.category = Some(0);
        app.editing = true;
        app.desk.page = "Branches".into();
        app.nav.selected_only = true;
        app.settings.prefs.query = "old".into();
        app.nav.tray_filter = Some(filter);
        assert!(app.apply_tray_filter());
        assert!(app.desk.page.is_empty() && app.category.is_none() && !app.editing);
        assert!(app.settings.prefs.query.is_empty() && !app.nav.selected_only);
        assert_eq!(app.settings.prefs.filter, expected);
        assert!(app.settings.selected.contains(Path::new("clean")));
        assert!(!app.apply_tray_filter());
    }
    app.repos.clear();
    assert_eq!(status_counts(&app), [0; 3]);
}

#[cfg(target_os = "macos")]
mod macos;
