use super::*;
use egui::{Button, Key, Ui};

impl Settings {
    fn change_workspace_folder(&mut self, old: &Path, replacement: Option<PathBuf>) {
        if self.root.as_deref() == Some(old) {
            self.root = replacement.or_else(|| self.prefs.roots.pop_first());
            if let Some(primary) = &self.root {
                self.prefs.roots.remove(primary);
            }
        } else {
            self.prefs.roots.remove(old);
            self.add_folders(replacement.into_iter().collect(), None);
        }
    }
}

impl Dashboard {
    fn toolbar_targets(&self) -> Vec<PathBuf> {
        let mut paths = self.repos.clone();
        self.retain_scope(&mut paths);
        self.filter_paths(&mut paths);
        paths
    }

    // Right-to-left layout keeps the search and message controls anchored.
    pub fn repository_toolbar(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let compact = width < 720.;
        let tiny = width < 500.;
        if compact {
            ui.spacing_mut().button_padding.x = 5.;
            ui.spacing_mut().item_spacing.x = 4.;
        }
        let scope = self
            .category
            .map_or("Repositories", |i| &self.settings.categories[i].name)
            .to_owned();
        if !self.editing {
            ui.menu_button(
                if tiny {
                    "🗋"
                } else if compact {
                    "Message ▼"
                } else {
                    "🗋 Commit message ▼"
                },
                |ui| {
                    ui.set_width(295.);
                    ui.strong(format!("Commit message · {scope}"));
                    self.message_fields(ui);
                },
            )
            .response
            .on_hover_text("Edit commit defaults for this view");
            let find = shortcuts::Action::Find.label(&self.settings.prefs);
            let query = &mut self.settings.prefs.query;
            let search = ui
                .add(
                    egui::TextEdit::singleline(query)
                        .hint_text("🔍 Search")
                        .desired_width((width - 660.).clamp(78., 220.))
                        .margin(egui::Margin::symmetric(8, 6)),
                )
                .on_hover_text(format!("Search repositories or branches · {find}"));
            if std::mem::take(&mut self.nav.focus) {
                search.request_focus();
            }
            let clear = search.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape));
            if clear {
                query.clear();
            }
            if clear || search.changed() {
                self.persist();
            }

            let sync_size = egui::vec2(
                if tiny {
                    46.
                } else if compact {
                    60.
                } else {
                    84.
                },
                30.,
            );
            let push = ui
                .add(
                    Button::new(RichText::new(if tiny { "Push" } else { "↑ Push" }).strong())
                        .min_size(sync_size),
                )
                .on_hover_text("Commit & Push · Review all shown repositories");
            let pull = ui
                .add(
                    Button::new(RichText::new(if tiny { "Pull" } else { "↓ Pull" }).strong())
                        .min_size(sync_size),
                )
                .on_hover_text("Pull · Fast-forward all shown repositories");
            if push.clicked() || pull.clicked() {
                let paths = self.toolbar_targets();
                if paths.is_empty() {
                    self.status = "No repositories shown".into();
                } else if push.clicked() {
                    self.review(paths);
                } else {
                    self.start(paths, false);
                }
            }
            let can_fetch = self.category.map_or_else(
                || !self.repos.is_empty() || !self.unavailable.is_empty(),
                |i| {
                    self.repos
                        .iter()
                        .chain(self.unavailable.keys())
                        .any(|p| self.settings.categories[i].includes(p))
                },
            );
            if ui
                .add_enabled(
                    can_fetch,
                    Button::new(if tiny {
                        "↻"
                    } else if compact {
                        "Fetch"
                    } else {
                        "↻ Fetch all"
                    }),
                )
                .on_hover_text(format!(
                    "Fetch saved repositories in {scope}, regardless of filters"
                ))
                .clicked()
            {
                self.check_scope(false, true, BTreeSet::new(), self.category);
            }
            let can_scan = self.category.map_or(self.settings.root.is_some(), |i| {
                !self.settings.categories[i].folders.is_empty()
            });
            if ui
                .add_enabled(
                    can_scan,
                    Button::new(if tiny {
                        "⛶"
                    } else if compact {
                        "Scan"
                    } else {
                        "⛶ Scan"
                    }),
                )
                .on_hover_text(format!(
                    "Discover and fetch in {scope} · {}",
                    shortcuts::Action::Refresh.label(&self.settings.prefs)
                ))
                .clicked()
            {
                self.scan_view(true);
            }
            ui.menu_button(
                if tiny {
                    "🗀"
                } else if compact {
                    "Folders"
                } else {
                    "🗀 Folders ▼"
                },
                |ui| {
                    self.folder_rules(ui, Some(&scope));
                },
            )
            .response
            .on_hover_text(format!("Folders and ignored folders · {scope}"));
        }
        if self.editing {
            ui.strong("Category settings");
        } else if !tiny {
            ui.add(
                egui::Label::new(
                    RichText::new(&scope)
                        .size(if compact { 15. } else { 18. })
                        .strong(),
                )
                .truncate(),
            )
            .on_hover_text(scope);
        }
    }

    pub(super) fn message_fields(&mut self, ui: &mut Ui) {
        let d = if let Some(i) = self.category {
            &mut self.settings.categories[i].defaults
        } else {
            &mut self.settings.main
        };
        let title = ui.add(
            egui::TextEdit::singleline(&mut d.title)
                .background_color(ui.visuals().faint_bg_color)
                .hint_text("Commit title")
                .desired_width(f32::INFINITY),
        );
        let body = ui.add(
            egui::TextEdit::multiline(&mut d.body)
                .background_color(ui.visuals().faint_bg_color)
                .desired_rows(3)
                .hint_text("Description (optional)")
                .desired_width(f32::INFINITY),
        );
        ui.weak("Defaults save automatically. Use {repo} for the repository name.");
        if title.changed() || body.changed() {
            self.persist();
        }
    }

    pub(super) fn folder_rules(&mut self, ui: &mut Ui, menu: Option<&str>) {
        if let Some(scope) = menu {
            ui.set_width(330.);
            ui.strong(scope);
        }
        let (folders, ignored) = if let Some(i) = self.category {
            let c = &self.settings.categories[i];
            (c.folders.iter().cloned().collect::<Vec<_>>(), &c.ignored)
        } else {
            (
                self.settings
                    .root
                    .iter()
                    .chain(&self.settings.prefs.roots)
                    .cloned()
                    .collect(),
                &self.settings.ignored,
            )
        };
        if menu.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut self.nav.show_ignored,
                    false,
                    format!("Folders ({})", folders.len()),
                );
                ui.selectable_value(
                    &mut self.nav.show_ignored,
                    true,
                    format!("Ignored ({})", ignored.len()),
                );
            });
        }
        let skip = self.nav.show_ignored;
        let paths = if skip {
            ignored.iter().cloned().collect()
        } else {
            folders
        };
        let mut additions = Vec::new();
        let mut remove = None;
        if ui
            .button(if skip {
                "+ Ignore folders…"
            } else {
                "+ Add folders…"
            })
            .clicked()
        {
            additions = rfd::FileDialog::new().pick_folders().unwrap_or_default();
        }
        if menu.is_none() && !skip && !paths.is_empty() && ui.button("Scan category").clicked() {
            self.scan_view(true);
        }
        ui.weak(match (self.category, skip) {
            (Some(_), true) => "Hidden only in this category.",
            (Some(_), false) => "Unlink keeps existing members. Scan to discover new repositories.",
            (None, true) => "Workspace exclusions apply to all categories.",
            (None, false) => "Workspace folders are independent of category folders.",
        });
        egui::ScrollArea::vertical()
            .id_salt(("folder rules", self.category, skip))
            .max_height(if menu.is_some() {
                215.
            } else {
                ui.available_height()
            })
            .show(ui, |ui| {
                for path in &paths {
                    ui.separator();
                    if !skip && self.category.is_none() && self.settings.root.as_ref() == Some(path)
                    {
                        ui.small("Primary folder");
                    }
                    ui.add(egui::Label::new(path.display().to_string()).wrap());
                    ui.horizontal(|ui| {
                        if ui.small_button("Change…").clicked() {
                            if let Some(new) = rfd::FileDialog::new().pick_folder() {
                                remove = Some(path.clone());
                                additions.push(new);
                            }
                        }
                        if ui
                            .small_button(if skip { "Include" } else { "Unlink" })
                            .clicked()
                        {
                            remove = Some(path.clone());
                        }
                    });
                }
            });
        if remove.is_some() || !additions.is_empty() {
            if let Some(i) = self.category {
                let c = &mut self.settings.categories[i];
                let set = if skip { &mut c.ignored } else { &mut c.folders };
                if let Some(old) = remove {
                    set.remove(&old);
                }
                set.extend(additions);
                self.persist();
            } else {
                if skip {
                    if let Some(old) = remove {
                        self.settings.ignored.remove(&old);
                    }
                    for path in additions {
                        self.ignore_folder(path);
                    }
                } else if let Some(old) = remove {
                    self.settings.change_workspace_folder(&old, additions.pop());
                } else {
                    self.settings.add_folders(additions, None);
                }
                self.persist();
                self.check_workspace(!skip, false, BTreeSet::new());
            }
            if menu.is_some() {
                ui.close_menu();
            }
            return;
        }
        if let Some(i) = self.category.filter(|_| menu.is_some()) {
            ui.separator();
            if ui.button("Category settings").clicked() {
                self.edit_category(i);
                ui.close_menu();
            }
            if ui.button("Clone into category…").clicked() {
                self.open_desk(vec![], "GitHub browser");
                ui.close_menu();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_scope_and_folder_changes() {
        let mut app = Dashboard::default();
        let root = std::env::temp_dir();
        let game = root.join("game");
        let work = root.join("work");
        app.repos = vec![game.clone(), work.clone()];
        app.settings.add_folders(app.repos.clone(), None);
        app.settings.categories.push(Category {
            folders: BTreeSet::from([game.clone()]),
            members: app.repos.iter().cloned().collect(),
            ignored: BTreeSet::from([work.clone()]),
            ..Default::default()
        });
        assert_eq!(app.toolbar_targets(), app.repos);
        app.category = Some(0);
        assert_eq!(app.toolbar_targets(), [game.clone()]);
        app.settings.prefs.query = "work".into();
        assert!(app.toolbar_targets().is_empty());
        app.settings.change_workspace_folder(&game, None);
        assert_eq!(app.settings.root, Some(work.clone()));
        assert!(app.settings.prefs.roots.is_empty());
        assert!(app.settings.categories[0].folders.contains(&game));
        app.category = None;
        assert_eq!(app.toolbar_targets(), [work]);
    }

    #[test]
    fn dropdowns_open_for_workspace_and_category() {
        for category in [None, Some(0)] {
            for (button, expected) in [
                ("Folders", "Ignored (0)"),
                ("Commit message", "Commit title"),
            ] {
                let ctx = egui::Context::default();
                let mut app = Dashboard::default();
                app.settings.categories.push(Category {
                    name: "Games".into(),
                    ..Default::default()
                });
                app.category = category;
                let mut render = |events| {
                    let frame = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(1160., 720.),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ctx| app.navigation(ctx, true),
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
                let pos = render(vec![])
                    .into_iter()
                    .find(|(label, _)| label.contains(button))
                    .unwrap()
                    .1;
                let click = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                render(vec![egui::Event::PointerMoved(pos), click(true)]);
                render(vec![click(false)]);
                let open = render(vec![]);
                assert!(
                    open.iter().any(|(text, p)| text == expected && p.x < 1160.),
                    "{button}: {open:?}"
                );
            }
        }
    }
    #[test]
    fn toolbar_fits_both_views() {
        for width in [700., 920., 1160.] {
            for category in [None, Some(0)] {
                let ctx = egui::Context::default();
                interface::configure_fonts(&ctx);
                ctx.set_visuals(if category.is_some() {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                let mut app = Dashboard::default();
                app.settings.categories.push(Category {
                    name: "Games".into(),
                    ..Default::default()
                });
                app.category = category;
                app.repos.push("sample".into());
                let frame = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 690.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        app.navigation(ctx, true);
                    },
                );
                let labels: Vec<_> = frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text(), t.pos.x, t.pos.y, t.galley.size().x))
                        }
                        _ => None,
                    })
                    .collect();
                for label in [
                    "Menu",
                    "🔍 Search",
                    if width == 700. { "Scan" } else { "⛶ Scan" },
                    "↑ Push",
                    "↓ Pull",
                    if category.is_some() {
                        "Games"
                    } else {
                        "Repositories"
                    },
                    if width == 700. {
                        "Fetch"
                    } else {
                        "↻ Fetch all"
                    },
                ] {
                    assert!(
                        labels.iter().any(|(t, x, y, w)| *t == label
                            && *x >= 0.
                            && *x + *w < width
                            && *y < 32.),
                        "{width} {label}: {labels:?}"
                    );
                }
                assert!(labels.iter().any(|(t, _, _, _)| t.contains("Folders")));
                assert!(
                    labels
                        .iter()
                        .any(|(t, x, _, w)| t.contains("▼") && x + w > width - 30.),
                    "{labels:?}"
                );
                assert!(labels
                    .iter()
                    .any(|(t, _, _, _)| t.to_lowercase().contains("message")));
            }
        }
    }
}
