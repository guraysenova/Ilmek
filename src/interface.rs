use super::*;
use egui::{Button, Key, Ui};
#[derive(Default)]
pub struct Navigation {
    pub tray_filter: Option<&'static str>,
    pub focus: bool,
    pub category_name: String,
    pub member_query: String,
    pub members_only: bool,
    pub anchor: Option<PathBuf>,
    pub selected_only: bool,
    pub help: bool,
    pub file_filter: String,
    pub focus_actions: bool,
    pub settings_query: String,
}
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // Use the bundled code font for symbols missing from the UI fonts.
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .push("Hack".into());
    ctx.set_fonts(fonts);
}

pub fn accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        GREEN
    } else {
        Color32::from_rgb(0, 104, 83)
    }
}
pub fn tab(ui: &mut Ui, active: bool, name: impl Into<String>) -> egui::Response {
    let mut label = RichText::new(name.into()).strong();
    if active {
        label = label.color(if ui.visuals().dark_mode {
            Color32::from_rgb(10, 34, 36)
        } else {
            Color32::WHITE
        });
    }
    let button = Button::new(label)
        .min_size(egui::vec2(68., 32.))
        .selected(active);
    if active {
        ui.add(button.fill(accent(ui)).stroke(egui::Stroke::NONE))
    } else {
        ui.add(button.stroke(ui.visuals().widgets.noninteractive.bg_stroke))
    }
}

pub fn state_panel(ui: &mut Ui, title: &str, detail: &str) {
    egui::Frame::group(ui.style())
        .inner_margin(18)
        .fill(ui.visuals().faint_bg_color)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading(title);
            ui.label(detail);
        });
}

pub fn primary(ui: &mut Ui, label: impl Into<String>) -> egui::Response {
    ui.add(
        Button::new(
            RichText::new(label.into())
                .strong()
                .color(Color32::from_rgb(10, 34, 36)),
        )
        .fill(GREEN),
    )
}
fn select_range(
    set: &mut BTreeSet<PathBuf>,
    paths: &[PathBuf],
    anchor: Option<&PathBuf>,
    index: usize,
    checked: bool,
    category: Option<&mut Category>,
) {
    let start = anchor
        .and_then(|a| paths.iter().position(|p| p == a))
        .unwrap_or(index);
    let range = &paths[start.min(index)..=start.max(index)];
    if let Some(category) = category {
        for path in range {
            category.set_member(path, checked);
        }
        return;
    }
    for path in range {
        if checked {
            set.insert(path.clone());
        } else {
            set.remove(path);
        }
    }
}
fn compact_label(ui: &mut Ui, width: f32, text: &str, color: Color32) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 22.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add(egui::Label::new(RichText::new(text).color(color)).truncate())
                .on_hover_text(text);
        },
    );
}
impl Dashboard {
    pub fn navigation(&mut self, ctx: &egui::Context, unlocked: bool) {
        let home = self.desk.page.is_empty();
        let dark = ctx.style().visuals.dark_mode;
        let panel = if dark {
            Color32::from_rgb(22, 29, 40)
        } else {
            Color32::from_rgb(247, 249, 252)
        };
        if ctx.style().visuals.panel_fill != panel {
            ctx.style_mut(|s| {
                s.visuals.panel_fill = panel;
                s.visuals.window_fill = panel;
                s.visuals.faint_bg_color = if dark {
                    Color32::from_rgb(29, 38, 52)
                } else {
                    Color32::from_rgb(235, 240, 247)
                };
                s.visuals.widgets.inactive.bg_fill = if dark {
                    Color32::from_rgb(44, 57, 75)
                } else {
                    Color32::from_rgb(225, 233, 243)
                };
                s.visuals.widgets.inactive.weak_bg_fill = s.visuals.widgets.inactive.bg_fill;
                s.visuals.override_text_color = Some(if dark {
                    Color32::from_rgb(220, 229, 242)
                } else {
                    Color32::from_rgb(28, 44, 66)
                });
                s.spacing.button_padding = egui::vec2(9., 5.);
                s.text_styles
                    .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
                s.text_styles
                    .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
            });
        }
        let back = unlocked
            && !home
            && !ctx.wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(Key::Escape));
        if back {
            self.desk = Default::default()
        }
        if unlocked && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Comma)) {
            self.nav.settings_query.clear();
            self.open_desk(vec![], "Workspace");
        }
        if unlocked && home && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
            self.nav.focus = true
        }
        if unlocked && home && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::R)) {
            self.refresh(true)
        }
        if unlocked && !home && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::K)) {
            self.nav.focus_actions = true
        }
        egui::TopBottomPanel::top("navigation")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(12),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(10., 6.);
                ui.horizontal_wrapped(|ui| {
                    let id = egui::Id::new("ilmek-brand");
                    let mark = ui
                        .ctx()
                        .data(|d| d.get_temp::<egui::TextureHandle>(id))
                        .unwrap_or_else(|| {
                            let image = egui::ColorImage::from_rgba_unmultiplied(
                                [128, 128],
                                include_bytes!("../assets/ilmek.rgba"),
                            );
                            let texture =
                                ui.ctx()
                                    .load_texture("ilmek", image, egui::TextureOptions::LINEAR);
                            ui.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
                            texture
                        });
                    ui.image((mark.id(), egui::vec2(26., 26.)));
                    ui.label(RichText::new("Ilmek").strong().size(18.).color(accent(ui)));
                    ui.separator();
                    ui.add_enabled_ui(unlocked && self.rx.is_none(), |ui| {
                        if !home
                            && ui
                                .button("Back to list")
                                .on_hover_text("Return to the repository list · Esc")
                                .clicked()
                        {
                            self.desk = Default::default()
                        }
                        if ui.button("+ Clone / New").clicked() {
                            self.open_desk(vec![], "Clone / Init")
                        }
                        if ui
                            .button("Settings")
                            .on_hover_text("Settings · Ctrl / Cmd ,")
                            .clicked()
                        {
                            self.nav.settings_query.clear();
                            self.open_desk(vec![], "Workspace")
                        }
                        for (name, pages) in [
                            ("Hosting", &["GitHub browser", "Accounts"][..]),
                            ("Manage", &["Activity", "Schedules"][..]),
                        ] {
                            ui.menu_button(name, |ui| {
                                for page in pages {
                                    let label = match *page {
                                        "Schedules" => "Workflows",
                                        "GitHub browser" => "Browse & clone",
                                        other => other,
                                    };
                                    if ui.button(label).clicked() {
                                        self.nav.settings_query.clear();
                                        self.open_desk(vec![], page);
                                        ui.close_menu()
                                    }
                                }
                                if name == "Manage" {
                                    ui.separator();
                                    if ui.button("Keyboard shortcuts").clicked() {
                                        self.nav.help = true;
                                        ui.close_menu()
                                    }
                                    ui.separator();
                                    if ui.button("Quit Ilmek").clicked() {
                                        self.studio.quit = true;
                                        ui.close_menu();
                                        ui.ctx().request_repaint();
                                    }
                                }
                            });
                        }
                        if !self.settings.prefs.options.layout.no_tabs
                            && !self.settings.prefs.tabs.is_empty()
                        {
                            ui.menu_button("Recent", |ui| {
                                for p in self.settings.prefs.tabs.clone().into_iter().rev() {
                                    if !self.repos.contains(&p) {
                                        continue;
                                    }
                                    if ui
                                        .button(p.file_name().unwrap_or_default().to_string_lossy())
                                        .on_hover_text(p.display().to_string())
                                        .clicked()
                                    {
                                        self.open_desk(vec![p], "Changes");
                                        ui.close_menu()
                                    }
                                }
                            });
                        }
                        let due = self
                            .settings
                            .prefs
                            .options
                            .schedules
                            .iter()
                            .filter(|s| s.waiting)
                            .count();
                        if due > 0 && ui.button(format!("{due} due")).clicked() {
                            self.open_desk(vec![], "Automation")
                        }
                    });
                });
            });
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.rx.is_some() {
                    ui.spinner();
                }
                if !self.extra.running.is_empty() {
                    ui.label(format!("{} running", self.extra.running.len()));
                    use std::sync::atomic::Ordering::Relaxed;
                    if ui
                        .small_button(if self.desk.paused.load(Relaxed) {
                            "Resume"
                        } else {
                            "Pause"
                        })
                        .clicked()
                    {
                        self.desk.paused.fetch_xor(true, Relaxed);
                    }
                    if ui.small_button("Cancel pending").clicked() {
                        self.desk.stopped.store(true, Relaxed)
                    }
                }
                ui.weak(&self.status);
                if self.details.len() < self.repos.len() {
                    ui.label(format!(
                        "{} / {} checked",
                        self.details.len(),
                        self.repos.len()
                    ));
                }
                if ui.small_button("Shortcuts").clicked() {
                    self.nav.help = true
                }
            });
        });
        egui::Window::new("Shortcuts & tips")
            .open(&mut self.nav.help)
            .resizable(false)
            .show(ctx, |ui| {
                for (k, v) in [
                    ("Ctrl / ⌘ F", "Find a repository"),
                    ("Ctrl / ⌘ R", "Rescan and fetch"),
                    ("Ctrl / ⌘ K", "Search actions for checked rows in this view"),
                    ("Shift + click", "Select or clear a range of checkboxes"),
                    ("Esc", "Return to repositories outside text fields"),
                    ("Right-click", "Open quick actions on a repository name"),
                ] {
                    ui.horizontal(|ui| {
                        ui.monospace(k);
                        ui.label(v);
                    });
                }
            });
    }
    pub fn batch_bar(&mut self, ui: &mut Ui, visible: &[PathBuf], chosen: &[PathBuf]) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{} shown", visible.len()));
            ui.colored_label(accent(ui), format!("{} checked", chosen.len()));
            let outside = self
                .repos
                .iter()
                .filter(|p| self.settings.selected.contains(*p))
                .count()
                .saturating_sub(chosen.len());
            if outside > 0 {
                ui.weak(format!("+ {outside} hidden"))
                    .on_hover_text("Hidden checks are preserved and excluded from these actions");
            }
            if !chosen.is_empty() {
                ui.menu_button("Categories…", |ui| self.category_menu(ui, chosen));
            }
            ui.menu_button("Selection", |ui| {
                for label in ["Check all", "Clear", "Invert"] {
                    if ui.small_button(label).clicked() {
                        for p in visible {
                            let set = &mut self.settings.selected;
                            if label == "Check all" || label == "Invert" && !set.contains(p) {
                                set.insert(p.clone());
                            } else {
                                set.remove(p);
                            }
                        }
                        self.persist();
                        ui.close_menu();
                    }
                }
            });
        });
        if visible.is_empty() {
            return;
        }
        let shortcut = ui.input(|i| i.modifiers.command && i.key_pressed(Key::K));
        if shortcut && !chosen.is_empty() {
            self.open_desk(chosen.to_vec(), "Changes");
            self.nav.focus_actions = true
        }
        ui.horizontal_wrapped(|ui| {
            if !chosen.is_empty() {
                if ui
                    .button(format!("Pull checked ({})", chosen.len()))
                    .clicked()
                {
                    self.start(chosen.to_vec(), false)
                }
                if primary(ui, format!("Push checked ({})", chosen.len()))
                    .on_hover_text("Preview outgoing commits and proposed new commits")
                    .clicked()
                {
                    self.review(chosen.to_vec())
                }
            }
            ui.menu_button(format!("All shown ({})", visible.len()), |ui| {
                for label in [
                    "Pull all",
                    "Push all",
                    "Commit all",
                    "Commit & push all",
                    "New branch",
                    "Switch branch",
                    "Stash changes",
                    "More actions",
                ] {
                    if ui.button(label).clicked() {
                        match label {
                            "Pull all" => self.start(visible.to_vec(), false),
                            "Push all" => self.review(visible.to_vec()),
                            _ => self.quick(visible.to_vec(), label),
                        }
                        ui.close_menu()
                    }
                }
            });
            if chosen.is_empty() {
                return;
            }
            ui.menu_button("Actions · checked", |ui| {
                for label in [
                    "Commit all",
                    "Commit & push all",
                    "New branch",
                    "Switch branch",
                    "Stash changes",
                    "More actions",
                ] {
                    if ui.button(label).clicked() {
                        self.quick(chosen.to_vec(), label);
                        ui.close_menu()
                    }
                }
            });
        });
    }
    fn quick(&mut self, paths: Vec<PathBuf>, label: &str) {
        let name = if label == "Commit & push all" {
            "Commit and push all"
        } else {
            label
        };
        self.open_desk(paths, "Changes");
        for line in include_str!("actions.txt").lines() {
            let mut cols = line.split('|');
            let page = cols.next().unwrap();
            if cols.next() == Some(name) {
                self.desk.page = page.into();
                self.desk.action = cols.next().unwrap().into();
                self.pane.extra = true;
                break;
            }
        }
    }
    fn row_menu(&mut self, ui: &mut Ui, p: &Path) {
        for item in [
            "Changes",
            "History",
            "Branches",
            "Conflicts",
            "Pull",
            "Push",
            "Commit all",
        ] {
            if item == "Conflicts" && !self.has_conflicts(p) {
                continue;
            }
            if item == "Pull" {
                ui.separator();
            }
            if ui.button(item).clicked() {
                let paths = vec![p.to_owned()];
                match item {
                    "Pull" => self.start(paths, false),
                    "Push" => self.review(paths),
                    "Commit all" => self.quick(paths, item),
                    _ => self.open_desk(paths, item),
                }
                ui.close_menu()
            }
        }
        ui.separator();
        ui.menu_button("Categories…", |ui| {
            self.category_menu(ui, &[p.to_owned()])
        });
        ui.menu_button("Open or copy", |ui| self.location_menu(ui, p));
        ui.menu_button("Remove or ignore", |ui| self.removal_menu(ui, p));
    }
    pub fn has_conflicts(&self, path: &Path) -> bool {
        matches!(self.details.get(path), Some(Ok(info)) if info.conflicts)
    }
    pub fn location_menu(&mut self, ui: &mut Ui, p: &Path) {
        for label in [
            "Open folder",
            "Open terminal",
            "Open in VS Code",
            "Copy path",
        ] {
            if ui.button(label).clicked() {
                match label {
                    "Open folder" => desk::folder(p, false),
                    "Open terminal" => desk::folder(p, true),
                    "Open in VS Code" => {
                        if let Err(e) = std::process::Command::new("code").arg(p).spawn() {
                            self.error = e.to_string()
                        }
                    }
                    _ => ui.ctx().copy_text(p.display().to_string()),
                }
                ui.close_menu()
            }
        }
        if let Some(Ok(info)) = self.details.get(p) {
            if !info.branch.is_empty() && ui.button("Copy branch").clicked() {
                ui.ctx().copy_text(info.branch.clone());
                ui.close_menu()
            }
        }
    }
    fn removal_menu(&mut self, ui: &mut Ui, p: &Path) {
        if ui
            .button("Remove from list")
            .on_hover_text("Hide until the next scan. Files stay on disk.")
            .clicked()
        {
            self.repos.retain(|r| r != p);
            if let Some(saved) = &mut self.settings.repositories {
                saved.remove(p);
            }
            self.persist();
            ui.close_menu();
        }
        if ui
            .button("Ignore repository")
            .on_hover_text(
                "Skip this folder and nested repositories until restored in Workspace settings.",
            )
            .clicked()
        {
            self.ignore_folder(p.to_owned());
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Delete local repository…").clicked() {
            self.preview_delete(p.to_owned());
            ui.close_menu();
        }
    }
    pub fn rows(&mut self, ui: &mut Ui, visible: &[PathBuf], unlocked: bool) {
        if visible.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(28.);
                if self.rx.is_some() {
                    ui.spinner();
                    ui.label(if self.status.is_empty() {
                        "Looking for repositories…"
                    } else {
                        &self.status
                    });
                } else if self.editing {
                    ui.weak("No matching repositories.");
                    if ui.button("Show all repositories").clicked() {
                        self.nav.member_query.clear();
                        self.nav.members_only = false;
                    }
                } else if self.settings.root.is_none() {
                    ui.heading("Add your projects");
                    ui.label(
                        "Choose or drop a parent folder to find Git repositories in all of its subfolders.",
                    );
                } else if self.repos.is_empty() {
                    ui.heading("No saved repositories");
                    ui.label("Choose Rescan folders to discover repositories, or use Clone / New.");
                } else {
                    ui.heading("No matching repositories");
                    if ui.button("Reset search and filters").clicked() {
                        self.nav.selected_only = false;
                        self.settings.prefs.filter.clear();
                        self.settings.prefs.query.clear();
                        self.persist()
                    }
                    if self.category.is_some() && ui.button("Edit category members").clicked() {
                        self.editing = true
                    }
                }
            });
            return;
        }
        let mut dirty = false;
        let layout = self.settings.prefs.options.layout.clone();
        let wide = ui.available_width() > 610. && !layout.no_status;
        let name_width = (ui.available_width() - 455.).max(120.);
        if wide {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.;
                ui.add_space(59.);
                let width = name_width;
                for (field, w) in [
                    ("Name", width),
                    ("Branch", 112.),
                    ("Changes", 65.),
                    ("Ahead", 48.),
                    ("Behind", 48.),
                ] {
                    let l = &mut self.settings.prefs.options.layout;
                    let arrow = if l.sort != field {
                        ""
                    } else if l.reverse {
                        " -"
                    } else {
                        " +"
                    };
                    if ui
                        .allocate_ui_with_layout(
                            egui::vec2(w, 20.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_width(w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{field}{arrow}")).small().strong(),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!("Sort by {field}"))
                                .clicked()
                            },
                        )
                        .inner
                    {
                        l.reverse = l.sort == field && !l.reverse;
                        l.sort = field.into();
                        dirty = true
                    }
                }
            });
        }
        egui::ScrollArea::vertical()
            .id_salt("repository rows")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, p) in visible.iter().enumerate() {
                    ui.push_id(p, |ui| {
                        let set = if self.editing {
                            &mut self.settings.categories[self.category.unwrap()].members
                        } else {
                            &mut self.settings.selected
                        };
                        let mut checked = set.contains(p);
                        let fill = if checked {
                            ui.visuals().selection.bg_fill.gamma_multiply(0.27)
                        } else if index % 2 == 0 {
                            ui.visuals().faint_bg_color
                        } else {
                            Color32::TRANSPARENT
                        };
                        egui::Frame::new()
                            .fill(fill)
                            .corner_radius(5.)
                            .inner_margin(if layout.compact { 3 } else { 7 })
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.spacing_mut().item_spacing = egui::vec2(7., 4.);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            unlocked,
                                            egui::Checkbox::new(&mut checked, ""),
                                        )
                                        .on_hover_text("Shift-click to select a range")
                                        .changed()
                                    {
                                        let anchor = if ui.input(|i| i.modifiers.shift) {
                                            self.nav.anchor.as_ref()
                                        } else {
                                            None
                                        };
                                        let category = self.editing.then(|| {
                                            &mut self.settings.categories[self.category.unwrap()]
                                        });
                                        select_range(
                                            &mut self.settings.selected,
                                            visible,
                                            anchor,
                                            index,
                                            checked,
                                            category,
                                        );
                                        self.nav.anchor = Some(p.clone());
                                        dirty = true
                                    }
                                    let star = self.settings.prefs.favorites.contains(p);
                                    if ui
                                        .add_enabled(
                                            unlocked,
                                            Button::new(
                                                RichText::new(if star { "★" } else { "☆" }).color(
                                                    if star {
                                                        Color32::GOLD
                                                    } else {
                                                        ui.visuals().weak_text_color()
                                                    },
                                                ),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text("Toggle favorite")
                                        .clicked()
                                    {
                                        if !self.settings.prefs.favorites.remove(p) {
                                            self.settings.prefs.favorites.insert(p.clone());
                                        }
                                        dirty = true
                                    }
                                    let width = (ui.available_width()
                                        - if wide { 370. } else { 48. })
                                    .max(82.);
                                    let width = if wide { name_width } else { width };
                                    let mut open = false;
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(width, 22.),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(width);
                                            let r = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(
                                                            p.file_name()
                                                                .unwrap_or_default()
                                                                .to_string_lossy(),
                                                        )
                                                        .strong()
                                                        .size(15.),
                                                    )
                                                    .truncate()
                                                    .sense(egui::Sense::click()),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(format!(
                                                    "Open changes · {}",
                                                    p.display()
                                                ));
                                            open = r.clicked() && unlocked;
                                            if unlocked {
                                                r.context_menu(|ui| self.row_menu(ui, p));
                                            }
                                            if !layout.no_path {
                                                let path = p
                                                    .strip_prefix(
                                                        self.settings.root.as_deref().unwrap_or(p),
                                                    )
                                                    .unwrap_or(p);
                                                let label = if path.as_os_str().is_empty() {
                                                    "Workspace root".into()
                                                } else {
                                                    path.display().to_string()
                                                };
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(label).weak().small(),
                                                    )
                                                    .truncate(),
                                                )
                                                .on_hover_text(p.display().to_string());
                                            }
                                        },
                                    );
                                    if open {
                                        self.open_desk(vec![p.clone()], "Changes")
                                    }
                                    if wide {
                                        match self.details.get(p) {
                                            Some(Ok(info)) => {
                                                compact_label(ui, 112., &info.branch, accent(ui));
                                                let warn = if ui.visuals().dark_mode {
                                                    Color32::from_rgb(246, 188, 105)
                                                } else {
                                                    Color32::from_rgb(157, 74, 14)
                                                };
                                                let muted = ui.visuals().text_color();
                                                compact_label(
                                                    ui,
                                                    65.,
                                                    &if info.conflicts {
                                                        "Conflict".into()
                                                    } else if info.changed == 0 {
                                                        "Clean".into()
                                                    } else {
                                                        info.changed.to_string()
                                                    },
                                                    if info.changed == 0 { muted } else { warn },
                                                );
                                                if let Some((a, b)) = info.counts {
                                                    compact_label(
                                                        ui,
                                                        48.,
                                                        &a.to_string(),
                                                        if a > 0 { accent(ui) } else { muted },
                                                    );
                                                    compact_label(
                                                        ui,
                                                        48.,
                                                        &b.to_string(),
                                                        if b > 0 { warn } else { muted },
                                                    );
                                                } else {
                                                    compact_label(
                                                        ui,
                                                        103.,
                                                        if info.upstream.is_some() {
                                                            "Unavailable"
                                                        } else {
                                                            "No upstream"
                                                        },
                                                        muted,
                                                    )
                                                }
                                            }
                                            Some(Err(msg)) => {
                                                ui.colored_label(
                                                    Color32::LIGHT_RED,
                                                    "Status unavailable",
                                                )
                                                .on_hover_text(msg);
                                            }
                                            None => {
                                                ui.weak("Checking…");
                                            }
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add_enabled_ui(unlocked, |ui| {
                                                ui.menu_button("•••", |ui| {
                                                    self.row_menu(ui, p)
                                                });
                                            });
                                        },
                                    );
                                });
                                if !layout.no_status && !wide {
                                    if let Some(Ok(info)) = self.details.get(p) {
                                        ui.monospace(&info.branch);
                                    }
                                    show_status(ui, self.details.get(p))
                                }
                                if wide {
                                    if let Some(Ok(s)) = self.details.get(p) {
                                        if let Some(e) = &s.fetch_error {
                                            ui.colored_label(
                                                Color32::LIGHT_RED,
                                                "Fetch failed · showing cached counts",
                                            )
                                            .on_hover_text(e);
                                        }
                                    }
                                }
                                if self.extra.running.contains(p) {
                                    ui.spinner();
                                } else if let Some((ok, msg)) = self.results.get(p) {
                                    egui::CollapsingHeader::new(
                                        RichText::new(if *ok { "Success" } else { "Failed" })
                                            .color(if *ok {
                                                accent(ui)
                                            } else {
                                                Color32::LIGHT_RED
                                            }),
                                    )
                                    .default_open(!ok)
                                    .show(ui, |ui| {
                                        ui.monospace(msg);
                                        if ui.button("Copy output").clicked() {
                                            ui.ctx().copy_text(msg.clone())
                                        }
                                    });
                                }
                            });
                    });
                }
            });
        if dirty {
            self.persist()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_respects_filtered_order() {
        let paths = ["b", "a", "c"].map(PathBuf::from);
        let mut checked = BTreeSet::from([PathBuf::from("hidden")]);
        select_range(&mut checked, &paths, Some(&paths[2]), 0, true, None);
        assert_eq!(checked.len(), 4);
        select_range(&mut checked, &paths, Some(&paths[0]), 1, false, None);
        assert!(checked.contains(&paths[2]));
        assert!(checked.contains(Path::new("hidden")));
    }
    #[test]
    fn quick_commands_preserve_target() {
        let mut dashboard = Dashboard::default();
        let paths = vec![PathBuf::from("one"), PathBuf::from("two")];
        dashboard.quick(paths.clone(), "Commit & push all");
        assert_eq!(dashboard.desk.paths, paths);
        assert!(dashboard.desk.action.ends_with("git push"));
        dashboard.quick(paths, "New branch");
        assert_eq!(dashboard.desk.page, "Branches");
    }
}

#[test]
fn narrow_and_wide_lists_fit() {
    for (width, editing) in [(470., false), (920., false), (470., true), (920., true)] {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        let root = PathBuf::from("/sample");
        let p = root.join("long-project-name".repeat(10));
        ctx.set_visuals(if width == 470. {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        });
        if editing {
            app.category = Some(0);
            app.editing = true;
            app.settings.categories.push(Category {
                name: "Work".into(),
                folders: BTreeSet::from([p.clone()]),
                ..Default::default()
            });
        }
        app.settings.root = Some(root);
        app.repos.push(p.clone());
        app.details.insert(
            p.clone(),
            Ok(RepoStatus {
                branch: "topic".into(),
                counts: Some((1, 3)),
                ..Default::default()
            }),
        );
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 720.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.panel(ui, true, &mut vec![p.clone()]);
                assert!(
                    ui.min_rect().right() <= width + 1.,
                    "{width} {:?}",
                    ui.min_rect()
                );
            });
        });
    }
}

#[test]
fn interface_symbols_have_glyphs() {
    let ctx = egui::Context::default();
    configure_fonts(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        let missing: String = ctx.fonts(|fonts| {
            "·…→•⌘▼×−★☆↑↓↗‹"
                .chars()
                .filter(|&c| !fonts.has_glyph(&egui::FontId::proportional(14.), c))
                .collect()
        });
        assert!(missing.is_empty(), "Missing glyphs: {missing}");
    });
}
