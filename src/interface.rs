use super::*;
use egui::{Button, Ui};
use shortcuts::Action;
#[derive(Default)]
pub struct Navigation {
    pub tray_filter: Option<&'static str>,
    pub focus: bool,
    pub category_name: String,
    pub show_ignored: bool,
    pub anchor: Option<PathBuf>,
    pub selected_only: bool,
    pub shortcuts: shortcuts::Editor,
    pub file_filter: String,
    pub focus_actions: bool,
    pub settings_query: String,
    pub activity_filter: String,
    pub activity_result: Option<bool>,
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
    ui.visuals().hyperlink_color
}
pub fn tab(ui: &mut Ui, active: bool, name: impl Into<String>) -> egui::Response {
    let mut label = RichText::new(name.into()).strong();
    if active {
        label = label.color(themes::on_accent(accent(ui)));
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
                .color(themes::on_accent(accent(ui))),
        )
        .fill(accent(ui)),
    )
}
pub(super) fn select_range(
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
        let available = unlocked && !self.capture_shortcut(ctx);
        let home = self.desk.page.is_empty();
        let back = available
            && !home
            && !ctx.wants_keyboard_input()
            && Action::Back.pressed(ctx, &self.settings.prefs);
        if available
            && self.desk.page == "History"
            && self.extra.expanded
            && !ctx.wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.extra.expanded = false;
        } else if back {
            self.desk = Default::default()
        }
        if available && Action::Preferences.pressed(ctx, &self.settings.prefs) {
            self.nav.settings_query.clear();
            self.open_desk(vec![], "Workspace");
        }
        if available
            && home
            && self.editing
            && !ctx.wants_keyboard_input()
            && Action::Back.pressed(ctx, &self.settings.prefs)
        {
            self.editing = false;
        }
        if available && home && Action::Find.pressed(ctx, &self.settings.prefs) {
            if self.editing {
                self.category_ui.focus = true;
            } else {
                self.nav.focus = true;
            }
        }
        if available && home && Action::Refresh.pressed(ctx, &self.settings.prefs) {
            self.scan_view(true)
        }
        if available && !home && Action::Actions.pressed(ctx, &self.settings.prefs) {
            self.nav.focus_actions = true
        }
        egui::TopBottomPanel::top("navigation")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(8., 6.);
                ui.spacing_mut().item_spacing.x = 5.;
                ui.horizontal_wrapped(|ui| {
                    let id = egui::Id::new("ilmek-brand");
                    let mark = ui
                        .ctx()
                        .data(|d| d.get_temp::<egui::TextureHandle>(id))
                        .unwrap_or_else(|| {
                            let image = egui::ColorImage::from_rgba_unmultiplied(
                                [128, 128],
                                include_bytes!("../assets/loop.rgba"),
                            );
                            let texture =
                                ui.ctx()
                                    .load_texture("ilmek", image, egui::TextureOptions::LINEAR);
                            ui.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
                            texture
                        });
                    ui.add(
                        egui::Image::new((mark.id(), egui::vec2(26., 26.)))
                            .tint(ui.visuals().text_color()),
                    );
                    if !home || ui.available_width() > 650. {
                        ui.label(RichText::new("Ilmek").strong().size(18.).color(accent(ui)));
                    }
                    ui.separator();
                    ui.add_enabled_ui(unlocked && self.rx.is_none(), |ui| {
                        if !home
                            && ui
                                .button("Back to list")
                                .on_hover_text(format!(
                                    "Return to the repository list · {}",
                                    Action::Back.label(&self.settings.prefs)
                                ))
                                .clicked()
                        {
                            self.desk = Default::default()
                        }
                        let mut app_menu = |ui: &mut Ui| {
                            if ui.button("+ Clone / New").clicked() {
                                if home {
                                    ui.close_menu();
                                }
                                self.open_desk(vec![], "Clone / Init")
                            }
                            if ui
                                .button("Settings")
                                .on_hover_text(format!(
                                    "Settings · {}",
                                    Action::Preferences.label(&self.settings.prefs)
                                ))
                                .clicked()
                            {
                                if home {
                                    ui.close_menu();
                                }
                                self.nav.settings_query.clear();
                                self.open_desk(vec![], "Workspace")
                            }
                            ui.menu_button("Hosting", |ui| {
                                for (page, label) in [
                                    ("GitHub browser", "Browse & clone"),
                                    ("Accounts", "Sign-in & accounts"),
                                ] {
                                    if ui.button(label).clicked() {
                                        self.open_desk(vec![], page);
                                        ui.close_menu();
                                    }
                                }
                            });
                            if !self.settings.prefs.options.layout.no_tabs
                                && !self.settings.prefs.tabs.is_empty()
                            {
                                ui.menu_button("Recent", |ui| {
                                    for p in self.settings.prefs.tabs.clone().into_iter().rev() {
                                        if !self.repos.contains(&p) {
                                            continue;
                                        }
                                        if ui
                                            .button(
                                                p.file_name().unwrap_or_default().to_string_lossy(),
                                            )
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
                                self.nav.settings_query.clear();
                                self.open_desk(vec![], "Schedules")
                            }
                            if home {
                                ui.separator();
                                if ui.button("Quit Ilmek").clicked() {
                                    self.studio.quit = true;
                                    ui.close_menu();
                                }
                            }
                        };
                        if home {
                            ui.menu_button("Menu", &mut app_menu);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    self.repository_toolbar(ui);
                                },
                            );
                        } else {
                            app_menu(ui);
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
                if ui
                    .add_enabled(
                        unlocked && self.rx.is_none(),
                        egui::Button::new("Shortcuts").small(),
                    )
                    .clicked()
                {
                    self.nav.settings_query.clear();
                    self.open_desk(vec![], "Shortcuts");
                }
            });
        });
    }
    pub fn batch_bar(&mut self, ui: &mut Ui, visible: &[PathBuf], chosen: &[PathBuf]) {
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
        if visible.is_empty() {
            return;
        }
        let shortcut = Action::Actions.pressed(ui.ctx(), &self.settings.prefs);
        if shortcut && !chosen.is_empty() {
            self.open_desk(chosen.to_vec(), "Changes");
            self.nav.focus_actions = true
        }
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
        #[derive(Clone, Copy, Default)]
        enum Page {
            #[default]
            Actions,
            Categories,
            Location,
            Removal,
        }
        // Forget navigation when this popup stops rendering, including outside clicks.
        let id = ui.make_persistent_id(("repo-menu", p));
        let pass = ui.ctx().cumulative_pass_nr();
        let mut page = ui
            .data(|data| data.get_temp::<(u64, Page)>(id))
            .filter(|(last, _)| last + 1 == pass)
            .map(|(_, page)| page)
            .unwrap_or_default();
        ui.set_min_width(200.);
        if !matches!(page, Page::Actions) {
            let back = ui.button("← Back").clicked();
            ui.separator();
            match page {
                Page::Categories => self.category_menu(ui, &[p.to_owned()]),
                Page::Location => self.location_menu(ui, p),
                Page::Removal => self.removal_menu(ui, p),
                Page::Actions => unreachable!(),
            }
            if back {
                page = Page::Actions;
            }
        } else {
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
            for (label, next) in [
                ("Categories…", Page::Categories),
                ("Open or copy", Page::Location),
                ("Remove or ignore", Page::Removal),
            ] {
                if ui.add(Button::new(label).shortcut_text("›")).clicked() {
                    page = next;
                }
            }
        }
        ui.data_mut(|data| data.insert_temp(id, (pass, page)));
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
                } else if self.category.is_none() && self.settings.root.is_none() {
                    ui.heading("Add your projects");
                    ui.label(
                        "Choose or drop a parent folder to find Git repositories in all of its subfolders.",
                    );
                } else if self.category.is_none() && self.repos.is_empty() {
                    ui.heading("No saved repositories");
                    ui.label("Choose Scan to discover repositories, or use Menu → Clone / New.");
                } else {
                    ui.heading("No matching repositories");
                    if ui.button("Reset search and filters").clicked() {
                        self.nav.selected_only = false;
                        self.settings.prefs.filter.clear();
                        self.settings.prefs.query.clear();
                        self.persist()
                    }
                    if let Some(i) = self.category.filter(|_| ui.button("Edit category members").clicked()) {
                        self.edit_category(i)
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
                        let mut checked = self.settings.selected.contains(p);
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
                                        select_range(
                                            &mut self.settings.selected,
                                            visible,
                                            anchor,
                                            index,
                                            checked,
                                            None,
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
                                                let warn = ui.visuals().warn_fg_color;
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
    fn repo_menu_returns_to_actions_at_right_edge() {
        for dark in [true, false] {
            let ctx = egui::Context::default();
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut app = Dashboard::default();
            app.settings.categories.push(Category {
                name: "Games".into(),
                ..Default::default()
            });
            let mut render = |events| {
                let frame = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(640., 480.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.menu_button("More", |ui| {
                                        app.row_menu(ui, Path::new("sample"))
                                    });
                                },
                            );
                        });
                    },
                );
                frame
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            for label in [
                "More",
                "Categories…",
                "← Back",
                "Open or copy",
                "← Back",
                "Remove or ignore",
                "← Back",
                "Categories…",
            ] {
                render(vec![]);
                let texts = render(vec![]);
                let pos = texts
                    .iter()
                    .find(|(name, _)| name == label)
                    .unwrap_or_else(|| panic!("{label} {texts:?}"))
                    .1;
                assert!(pos.x < 640. && pos.y < 480.);
                let click = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                render(vec![egui::Event::PointerMoved(pos), click(true)]);
                render(vec![click(false)]);
            }
            render(vec![]);
            assert!(render(vec![]).iter().any(|(name, _)| name == "Games"));
        }
    }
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
    for (width, editing, category) in [
        (470., false, false),
        (920., false, false),
        (470., false, true),
        (920., false, true),
        (470., true, true),
        (920., true, true),
    ] {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        let root = PathBuf::from("/sample");
        let p = root.join("long-project-name".repeat(10));
        ctx.set_visuals(if width == 470. {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        });
        if category {
            app.category = Some(0);
            app.editing = editing;
            app.settings.categories.push(Category {
                name: "Work".into(),
                folders: BTreeSet::from([p.clone()]),
                members: BTreeSet::from([p.clone()]),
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
        let frame = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.panel(ui, true, &mut vec![p.clone()]);
                assert!(
                    ui.min_rect().right() <= width + 1.,
                    "{width} {:?}",
                    ui.min_rect()
                );
            });
        });
        assert!(!frame.shapes.is_empty());
    }
}

#[test]
fn interface_symbols_have_glyphs() {
    let ctx = egui::Context::default();
    configure_fonts(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        let missing: String = ctx.fonts(|fonts| {
            "·…→•⌘▼×−★☆↑↓↗‹🗋🔍↻⛶🗀"
                .chars()
                .filter(|&c| !fonts.has_glyph(&egui::FontId::proportional(14.), c))
                .collect()
        });
        assert!(missing.is_empty(), "Missing glyphs: {missing}");
    });
}
