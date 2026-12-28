use super::*;
use egui::{Align, Layout, Ui};

const GROUPS: &[(&str, &[(&str, &str, &str)])] = &[
    (
        "Repository",
        &[
            ("Changes", "Changes", "▤"),
            ("History", "History", "◷"),
            ("Branches", "Branches", ""),
            ("Sync", "Sync", "⇄"),
            ("Conflicts", "Conflicts", "⚠"),
        ],
    ),
    (
        "Hosting",
        &[
            ("Reviews", "Reviews", "◫"),
            ("GitHub", "GitHub tools", "⌘"),
            ("Pull requests", "Pull requests", "↗"),
            ("Issues", "Issues", "◎"),
            ("Actions", "Workflow runs", "▷"),
            ("Releases", "Releases", "▣"),
        ],
    ),
    (
        "More",
        &[
            ("Stashes", "Stashes", "▥"),
            ("Tags", "Tags", "◇"),
            ("Remotes", "Remotes", "⇆"),
            ("Advanced", "Worktrees & tools", "⊞"),
            ("Recovery", "Recovery", "↶"),
        ],
    ),
];
fn title(key: &str) -> &str {
    GROUPS
        .iter()
        .flat_map(|(_, items)| items.iter())
        .find(|(page, _, _)| *page == key)
        .map_or(key, |(_, label, _)| *label)
}

impl Dashboard {
    pub(crate) fn workbench_page(&mut self, page: String) {
        if page != self.desk.page {
            self.providers.clear_review();
            self.desk.page = page;
            self.nav.file_filter.clear();
            self.pane.text = None;
            self.pane.extra = false;
            self.pane.tab.clear();
            self.desk.action.clear();
            self.desk.search.clear();
            self.extra.source.clear();
            self.extra.jump = None;
            if self.desk.paths.len() == 1 && self.desk.page == "Changes" {
                self.desk.files = changes(&self.desk.paths[0])
            }
        }
    }
    fn repo_links(&mut self, ui: &mut Ui, popup: bool) {
        let mut next = None;
        let provider = self.settings.prefs.providers.current().is_some();
        ui.spacing_mut().item_spacing.y = 3.;
        for &(group, items) in GROUPS {
            ui.add_space(6.);
            ui.weak(RichText::new(group.to_uppercase()).size(11.).strong());
            for &(key, label, mark) in items {
                if group == "Hosting"
                    && provider
                    && !matches!(key, "Reviews" | "Releases" | "Actions")
                {
                    continue;
                }
                let active = self.desk.page == key;
                let color = if active {
                    interface::accent(ui)
                } else {
                    ui.visuals().text_color()
                };
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 31.),
                    egui::Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        active,
                        label,
                    )
                });
                if active || response.hovered() || response.has_focus() {
                    let fill = if active {
                        ui.visuals().selection.bg_fill
                    } else {
                        ui.visuals().widgets.hovered.bg_fill
                    };
                    ui.painter().rect_filled(rect, 5, fill);
                }
                let ink = if active {
                    ui.visuals().selection.stroke.color
                } else {
                    color
                };
                let center = rect.left_center() + egui::vec2(16., 0.);
                if key == "Branches" {
                    let stroke = egui::Stroke::new(1.4_f32, ink);
                    let top = center + egui::vec2(-3., -5.);
                    let bottom = center + egui::vec2(-3., 5.);
                    let fork = center + egui::vec2(4., -4.);
                    ui.painter().line_segment([top, bottom], stroke);
                    ui.painter()
                        .line_segment([center + egui::vec2(-3., 2.), fork], stroke);
                    for point in [top, bottom, fork] {
                        ui.painter().circle_filled(point, 2., ink);
                    }
                } else {
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        mark,
                        egui::FontId::proportional(16.),
                        ink,
                    );
                }
                ui.painter().text(
                    rect.left_center() + egui::vec2(32., 0.),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::TextStyle::Body.resolve(ui.style()),
                    ink,
                );
                if key == "Conflicts" && self.has_conflicts(&self.desk.paths[0]) {
                    ui.painter().circle_filled(
                        rect.right_center() - egui::vec2(11., 0.),
                        3.,
                        ui.visuals().warn_fg_color,
                    );
                }
                if response.clicked() {
                    next = Some(key);
                    if popup {
                        ui.close_menu();
                    }
                }
            }
        }
        if let Some(key) = next {
            self.workbench_page(key.into());
        }
    }
    pub(super) fn workbench(&mut self, ui: &mut Ui) {
        if let Some(action) = review::RevisionAction::take(ui, &self.desk.paths[0]) {
            match action {
                review::RevisionAction::Open(hash) => {
                    self.workbench_page("History".into());
                    self.extra.jump = Some((self.desk.paths[0].clone(), hash));
                }
                review::RevisionAction::Restore { hash, path } => {
                    self.workbench_page("Recovery".into());
                    self.pane.extra = true;
                    self.desk.action = "git restore --source {Revision} -- {File}".into();
                    self.desk.values.insert("File".into(), path);
                    self.desk.values.insert("Revision".into(), hash);
                }
            }
        }
        if self.desk.page == "History" && self.extra.expanded && self.desk.pending.is_empty() {
            self.scroll_page(ui);
            return;
        }
        let narrow = ui.available_width() < 925.;
        ui.add_enabled_ui(self.rx.is_none(), |ui| {
            let p = self.desk.paths[0].clone();
            ui.horizontal_wrapped(|ui| {
                if narrow {
                    ui.menu_button(format!("{}  ▾", title(&self.desk.page)), |ui| {
                        ui.set_min_width(184.);
                        egui::ScrollArea::vertical()
                            .max_height((ui.ctx().screen_rect().height() - 155.).max(145.))
                            .show(ui, |ui| self.repo_links(ui, true));
                    });
                }
                ui.heading(p.file_name().unwrap_or_default().to_string_lossy())
                    .on_hover_text(p.display().to_string());
                self.branch_picker(ui, &p);
                if self.desk.page == "Changes" {
                    self.sync_buttons(ui, &p);
                }
                ui.menu_button("Repository", |ui| {
                    ui.collapsing("Categories…", |ui| {
                        self.category_menu(ui, std::slice::from_ref(&p))
                    });
                    self.location_menu(ui, &p);
                    ui.collapsing("Repository notes", |ui| {
                        if ui
                            .text_edit_multiline(
                                self.settings.prefs.notes.entry(p.clone()).or_default(),
                            )
                            .changed()
                        {
                            self.persist()
                        }
                    });
                });
                if self.desk.page != "Reviews"
                    && ui
                        .button("Find action…")
                        .on_hover_text(shortcuts::Action::Actions.label(&self.settings.prefs))
                        .clicked()
                {
                    self.nav.focus_actions = true;
                }
                if !narrow && self.desk.page != "Sync" && ui.available_width() > 280. {
                    show_status(ui, self.details.get(&p));
                }
            });
        });
        if !self.desk.pending.is_empty() {
            return;
        }
        ui.separator();
        if narrow {
            self.scroll_page(ui);
            return;
        }
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(182., height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(182.);
                    ui.add_enabled_ui(self.rx.is_none(), |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("repo-pages")
                            .max_height(height)
                            .show(ui, |ui| self.repo_links(ui, false));
                    });
                },
            );
            ui.separator();
            let w = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(w, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                self.scroll_page(ui);
            });
        });
    }
}
