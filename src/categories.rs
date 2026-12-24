use super::*;
use egui::{Button, Ui};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Tab {
    #[default]
    Repositories,
    Folders,
    Ignored,
    Message,
}

#[derive(Default)]
pub(super) struct Editor {
    tab: Tab,
    query: String,
    members_only: bool,
    anchor: Option<PathBuf>,
    pub focus: bool,
    pub dialog: Option<Dialog>,
}

pub(super) enum Dialog {
    New(String),
    Rename(usize, String),
    Delete(usize, String),
}

fn danger(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::LIGHT_RED
    } else {
        Color32::from_rgb(166, 34, 48)
    }
}

fn action(ui: &mut Ui, delete: bool, name: &str) -> bool {
    let verb = if delete {
        "Delete category"
    } else {
        "Category settings"
    };
    let response = ui
        .add_sized([24., 24.], Button::new("").frame(false))
        .on_hover_text(format!("{verb} · {name}"));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            format!("{verb} {name}"),
        )
    });
    let p = response.rect.center();
    let color = if delete {
        danger(ui)
    } else {
        ui.visuals().text_color()
    };
    let stroke = egui::Stroke::new(if response.hovered() { 2. } else { 1.5_f32 }, color);
    let draw = |points: &[(f32, f32)]| {
        ui.painter().add(egui::Shape::line(
            points.iter().map(|&(x, y)| p + egui::vec2(x, y)).collect(),
            stroke,
        ));
    };
    if delete {
        draw(&[(-7., -4.), (7., -4.)]);
        draw(&[(-2., -4.), (-2., -7.), (2., -7.), (2., -4.)]);
        draw(&[(-5., -4.), (-4., 7.), (4., 7.), (5., -4.)]);
        for x in [-1.5, 1.5] {
            draw(&[(x, -1.), (x, 4.)]);
        }
    } else {
        // Draw the cog directly so it works with every platform font.
        let teeth = (0..=32)
            .map(|n| {
                let radius = if n % 4 < 2 { 7.6 } else { 5.7 };
                p + egui::Vec2::angled(std::f32::consts::TAU * n as f32 / 32.) * radius
            })
            .collect();
        ui.painter().add(egui::Shape::line(teeth, stroke));
        ui.painter().circle_stroke(p, 2.4, stroke);
    }
    response.clicked()
}

impl Dashboard {
    fn select_category(&mut self, i: usize) {
        self.category = Some(i);
        self.nav.show_ignored = false;
        self.nav.selected_only = false;
        self.settings.prefs.query.clear();
        self.settings.prefs.filter.clear();
        self.editing = false;
    }

    pub(super) fn edit_category(&mut self, i: usize) {
        if self.category != Some(i) {
            self.select_category(i);
        }
        self.editing = true;
        self.category_ui = Editor {
            members_only: !self.settings.categories[i].members.is_empty(),
            ..Default::default()
        };
    }

    pub(super) fn category_sidebar(&mut self, ui: &mut Ui, unlocked: bool) {
        ui.label(RichText::new("CATEGORIES").weak().small().strong());
        egui::ScrollArea::vertical()
            .id_salt("category list")
            .max_height((ui.available_height() - 44.).max(42.))
            .show(ui, |ui| {
                for i in 0..self.settings.categories.len() {
                    let c = &self.settings.categories[i];
                    let active = self.category == Some(i);
                    let rect = egui::Rect::from_min_size(
                        ui.cursor().min,
                        egui::vec2(ui.available_width(), 26.),
                    );
                    let controls = active || ui.rect_contains_pointer(rect);
                    let mut edit = false;
                    let mut delete = false;
                    let row = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.;
                            let count = (c.count(&self.repos)
                                + self.unavailable.keys().filter(|p| c.includes(p)).count())
                            .to_string();
                            let count_width = 8. * count.len() as f32;
                            let w = (ui.available_width()
                                - if controls { 58. } else { 6. }
                                - count_width)
                                .max(24.);
                            let row = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(w, 26.),
                                    egui::Layout::left_to_right(egui::Align::Center)
                                        .with_main_align(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(w);
                                        ui.add(
                                            Button::new(&c.name)
                                                .min_size(egui::vec2(w, 26.))
                                                .selected(active)
                                                .fill(if active {
                                                    ui.visuals().selection.bg_fill
                                                } else {
                                                    Color32::TRANSPARENT
                                                })
                                                .stroke(egui::Stroke::NONE)
                                                .truncate(),
                                        )
                                        .on_hover_text(&c.name)
                                    },
                                )
                                .inner;
                            ui.monospace(count);
                            if controls {
                                edit = action(ui, false, &c.name);
                                delete = action(ui, true, &c.name);
                            }
                            row
                        })
                        .inner;
                    if delete {
                        self.category_ui.dialog = Some(Dialog::Delete(i, c.name.clone()));
                    } else if edit {
                        self.edit_category(i);
                    } else if row.clicked()
                        || (unlocked
                            && row.contains_pointer()
                            && ui.input(|input| {
                                input
                                    .raw
                                    .dropped_files
                                    .iter()
                                    .any(|f| f.path.as_ref().is_some_and(|p| p.is_dir()))
                            }))
                    {
                        self.select_category(i);
                    }
                }
            });
        ui.separator();
        if ui.button("+ New category").clicked() {
            self.category_ui.dialog = Some(Dialog::New(String::new()));
        }
    }

    fn remove_category(&mut self, i: usize, name: &str) {
        if self.rx.is_some()
            || !self
                .settings
                .categories
                .get(i)
                .is_some_and(|c| c.name == name)
        {
            return;
        }
        self.settings.categories.remove(i);
        let adjust = |index: Option<usize>| {
            index.and_then(|n| {
                if n == i {
                    None
                } else {
                    Some(if n > i { n - 1 } else { n })
                }
            })
        };
        self.desk.browser.category = adjust(self.desk.browser.category);
        if self.category == Some(i) {
            self.nav.selected_only = false;
            self.settings.prefs.filter.clear();
            self.settings.prefs.query.clear();
            self.editing = false;
            self.nav.show_ignored = false;
            self.category_ui = Editor::default();
        }
        self.category = adjust(self.category);
        self.persist();
    }

    pub(super) fn category_dialog(&mut self, ctx: &egui::Context, unlocked: bool) {
        let Some(mut dialog) = self.category_ui.dialog.take() else {
            return;
        };
        let mut cancel = false;
        let mut accept = false;
        let modal = egui::Modal::new(egui::Id::new("category dialog"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(18.))
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 56.).clamp(120., 420.));
                ui.spacing_mut().item_spacing.y = 10.;
                let mut valid = unlocked;
                let deleting = matches!(dialog, Dialog::Delete(..));
                let index = match &dialog {
                    Dialog::Rename(i, _) => Some(*i),
                    _ => None,
                };
                let label = match &mut dialog {
                    Dialog::Delete(i, name) => {
                        let Some(c) = self.settings.categories.get(*i).filter(|c| c.name == *name)
                        else {
                            cancel = true;
                            return;
                        };
                        ui.heading(format!("Delete “{name}”?"));
                        ui.label(concat!(
                            "The category, folder rules and default commit message ",
                            "will be removed. This can’t be undone."
                        ));
                        ui.label(format!(
                            "Repositories in this category · {}",
                            c.members.len()
                        ));
                        ui.strong("All repositories stay in your workspace and on disk.");
                        "Delete category"
                    }
                    Dialog::New(name) | Dialog::Rename(_, name) => {
                        ui.heading(if index.is_some() {
                            "Rename category"
                        } else {
                            "New category"
                        });
                        let entry = ui.add(
                            egui::TextEdit::singleline(name)
                                .hint_text("Category name")
                                .desired_width(f32::INFINITY),
                        );
                        if ctx.memory(|m| m.focused().is_none()) {
                            entry.request_focus();
                        }
                        valid &= !name.trim().is_empty();
                        if self.settings.categories.iter().enumerate().any(|(i, c)| {
                            Some(i) != index && c.name.eq_ignore_ascii_case(name.trim())
                        }) {
                            valid = false;
                            ui.colored_label(danger(ui), "This name is already in use.");
                        }
                        accept = valid
                            && entry.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if index.is_some() {
                            "Rename"
                        } else {
                            "Create category"
                        }
                    }
                };
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let back = ui.button("Cancel");
                    cancel = back.clicked();
                    let mut button = Button::new(label);
                    if deleting {
                        if ctx.memory(|m| m.focused().is_none()) {
                            back.request_focus();
                        }
                        let fill = danger(ui);
                        let text = RichText::new(label).color(themes::on_accent(fill));
                        button = Button::new(text).fill(fill);
                    }
                    accept |= ui.add_enabled(valid, button).clicked();
                });
            });
        if cancel || modal.should_close() {
            return;
        }
        if !accept {
            self.category_ui.dialog = Some(dialog);
            return;
        }
        match dialog {
            Dialog::Delete(i, name) => self.remove_category(i, &name),
            Dialog::New(name) => {
                let i = self.settings.categories.len();
                self.settings.categories.push(Category {
                    name: name.trim().into(),
                    ..Default::default()
                });
                self.edit_category(i);
                self.persist();
            }
            Dialog::Rename(i, name) => {
                self.settings.categories[i].name = name.trim().into();
                self.persist();
            }
        }
    }

    pub(super) fn category_settings(&mut self, ui: &mut Ui, i: usize) {
        let name = &self.settings.categories[i].name;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 165.).max(38.);
            ui.allocate_ui(egui::vec2(width.min(240.), 26.), |ui| {
                ui.add(egui::Label::new(RichText::new(name).heading().strong()).truncate())
                    .on_hover_text(name);
            });
            if ui.button("Rename").clicked() {
                self.category_ui.dialog = Some(Dialog::Rename(i, name.clone()));
            }
            if interface::primary(ui, "Done").clicked() {
                self.editing = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (Tab::Repositories, "Repositories"),
                (Tab::Folders, "Scan folders"),
                (Tab::Ignored, "Ignored paths"),
                (Tab::Message, "Commit message"),
            ] {
                ui.selectable_value(&mut self.category_ui.tab, tab, label);
            }
        });
        ui.separator();
        match self.category_ui.tab {
            Tab::Repositories => self.membership(ui, i),
            Tab::Folders | Tab::Ignored => {
                self.nav.show_ignored = self.category_ui.tab == Tab::Ignored;
                if self.category_ui.tab == Tab::Folders {
                    let c = &self.settings.categories[i];
                    let blocked = self
                        .unavailable
                        .iter()
                        .filter(|(p, reason)| {
                            c.includes(p) && c.covers(p) && reason.as_str() == OWNERSHIP
                        })
                        .count();
                    if blocked > 0 {
                        ui.label(format!("{blocked} blocked by Git. Open Repositories to see the affected paths."));
                        ui.label(OWNERSHIP);
                    }
                }
                self.folder_rules(ui, None);
            }
            Tab::Message => {
                ui.label("Commit title");
                self.message_fields(ui);
            }
        }
    }

    fn membership(&mut self, ui: &mut Ui, i: usize) {
        let mut trust_path = None;
        let editor = &mut self.category_ui;
        let category = &mut self.settings.categories[i];
        ui.horizontal_wrapped(|ui| {
            let search = ui.add(
                egui::TextEdit::singleline(&mut editor.query)
                    .desired_width(ui.available_width().min(260.) - 16.)
                    .background_color(ui.visuals().faint_bg_color)
                    .hint_text("Search repositories"),
            );
            if std::mem::take(&mut editor.focus) {
                search.request_focus();
            }
            ui.checkbox(&mut editor.members_only, "Members only");
            if editor.members_only && ui.button("+ Add repositories").clicked() {
                editor.members_only = false;
                editor.query.clear();
                search.request_focus();
            }
        });
        let q = editor.query.trim().to_lowercase();
        let paths: Vec<_> = self
            .repos
            .iter()
            .chain(self.unavailable.keys())
            .filter(|p| {
                (!editor.members_only || category.members.contains(*p))
                    && p.to_string_lossy().to_lowercase().contains(&q)
            })
            .cloned()
            .collect();
        let mut bulk = None;
        let mut dirty = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{} members · {} shown",
                category.members.len(),
                paths.len()
            ));
            let add = ui
                .add_enabled(
                    paths.iter().any(|p| !category.members.contains(p)),
                    Button::new("Add shown"),
                )
                .clicked();
            let remove = ui
                .add_enabled(
                    paths.iter().any(|p| category.members.contains(p)),
                    Button::new("Remove shown"),
                )
                .clicked();
            bulk = trust::bulk_button(
                ui,
                paths.iter().filter(|p| {
                    category.includes(p)
                        && self.unavailable.get(*p).map(String::as_str) == Some(OWNERSHIP)
                }),
                self.rx.is_none(),
            );
            if add || remove {
                for p in &paths {
                    if category.members.contains(p) != add {
                        category.set_member(p, add);
                    }
                }
                dirty = true;
            }
        });
        ui.weak("Changes save automatically. Removing a repository keeps its files.");
        if paths.is_empty() {
            ui.label("No matching repositories.");
        }
        egui::ScrollArea::vertical()
            .id_salt(("members", i))
            .show(ui, |ui| {
                for (index, p) in paths.iter().enumerate() {
                    let member = category.members.contains(p);
                    ui.separator();
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 92.).max(32.);
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 22.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(width);
                                let full = p.display().to_string();
                                if width > 420. {
                                    ui.horizontal(|ui| {
                                        let name =
                                            p.file_name().unwrap_or_default().to_string_lossy();
                                        ui.allocate_ui(egui::vec2(width * 0.3, 20.), |ui| {
                                            ui.set_min_width(width * 0.3);
                                            ui.add(
                                                egui::Label::new(RichText::new(name).strong())
                                                    .truncate(),
                                            );
                                        });
                                        ui.add(
                                            egui::Label::new(RichText::new(&full).weak())
                                                .truncate(),
                                        )
                                        .on_hover_text(&full);
                                    });
                                } else {
                                    ui.add(egui::Label::new(full).truncate())
                                        .on_hover_text(p.display().to_string());
                                }
                                if repositories::ignored(p, &category.ignored) {
                                    ui.weak("Hidden by ignored path");
                                }
                                if let Some(reason) = self.unavailable.get(p) {
                                    ui.add(egui::Label::new(reason).wrap());
                                    if trust::button(ui, reason, self.rx.is_none()) {
                                        trust_path = Some(p.clone());
                                    }
                                }
                            },
                        );
                        if ui
                            .button(if member { "Remove" } else { "Add" })
                            .on_hover_text("Shift-click to apply to a range")
                            .clicked()
                        {
                            let anchor = if ui.input(|i| i.modifiers.shift) {
                                editor.anchor.as_ref()
                            } else {
                                None
                            };
                            interface::select_range(
                                &mut self.settings.selected,
                                &paths,
                                anchor,
                                index,
                                !member,
                                Some(category),
                            );
                            editor.anchor = Some(p.clone());
                            dirty = true;
                        }
                    });
                }
            });
        if let Some(paths) = bulk {
            self.request_trust_paths(paths);
        } else if let Some(path) = trust_path {
            self.request_trust(path);
        }
        if dirty {
            self.persist();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Dashboard {
        let mut app = Dashboard::default();
        app.repos = vec!["work/api".into(), "work/web".into()];
        app.settings.selected.insert(app.repos[0].clone());
        for name in ["Service", "Frontend"] {
            app.settings.categories.push(Category {
                name: name.into(),
                members: app.repos.iter().cloned().collect(),
                folders: BTreeSet::from(["work".into()]),
                ..Default::default()
            });
        }
        app.edit_category(0);
        app
    }

    #[test]
    fn delete_rechecks_target_and_preserves_other_views() {
        let mut app = sample();
        app.desk.browser.category = Some(1);
        app.remove_category(0, "stale");
        assert_eq!(app.settings.categories.len(), 2);
        app.remove_category(0, "Service");
        assert!(app.category.is_none() && !app.editing);
        assert_eq!(app.desk.browser.category, Some(0));
        assert_eq!(app.repos.len(), 2);
        assert_eq!(app.settings.categories[0].name, "Frontend");
        assert_eq!(app.settings.categories[0].members.len(), 2);
        assert!(app.settings.selected.contains(&app.repos[0]));
    }

    #[test]
    fn deletion_requires_an_explicit_click() {
        let mut app = sample();
        let ctx = egui::Context::default();
        let render = |app: &mut Dashboard, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(700., 480.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.category_dialog(ctx, true),
            )
        };
        for confirm in [false, true] {
            app.category_ui.dialog = Some(Dialog::Delete(0, "Service".into()));
            let _ = render(&mut app, vec![]);
            let frame = render(&mut app, vec![]);
            assert_eq!(app.settings.categories.len(), 2);
            let button = if confirm { "Delete category" } else { "Cancel" };
            let pos = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == button => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                let _ = render(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            assert!(app.category_ui.dialog.is_none());
            assert_eq!(app.settings.categories.len(), if confirm { 1 } else { 2 });
        }
    }

    #[test]
    fn tabs_fit_and_membership_is_separate_from_checked_repositories() {
        let ctx = egui::Context::default();
        let mut app = sample();
        let checked = app.settings.selected.clone();
        interface::select_range(
            &mut app.settings.selected,
            &app.repos,
            Some(&app.repos[0]),
            1,
            false,
            Some(&mut app.settings.categories[0]),
        );
        assert_eq!(app.settings.categories[0].excluded_members.len(), 2);
        assert_eq!(app.settings.selected, checked);
        for width in [310., 900.] {
            for tab in [Tab::Repositories, Tab::Folders, Tab::Ignored, Tab::Message] {
                app.category_ui.tab = tab;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 660.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            app.panel(ui, true, &mut vec![]);
                            assert!(ui.min_rect().right() <= width + 1., "{:?}", ui.min_rect());
                        });
                    },
                );
            }
        }
    }
}
