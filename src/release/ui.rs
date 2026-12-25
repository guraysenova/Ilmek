use super::*;
use egui::{Frame, TextEdit, Ui};

impl Dashboard {
    pub(crate) fn begin_release(&mut self, start: bool) {
        if self.desk.paths.len() != 1 || self.rx.is_some() {
            return;
        }
        if start {
            self.workbench_page("Releases".into());
        }
        self.release = State {
            root: self.desk.paths[0].clone(),
            account: self.release_account(),
            start,
            ..Default::default()
        };
        self.release_task(Task::Load)
    }
    pub(crate) fn release_finished(&mut self, state: State) {
        self.status = state.info.clone();
        if self.desk.paths.as_slice() == std::slice::from_ref(&state.root)
            && !state.error.is_empty()
        {
            self.status = "Release needs attention".into()
        }
        self.release = state;
    }
    pub(crate) fn release_page(&mut self, ui: &mut Ui) -> bool {
        let actions = self.desk.page == "Actions";
        if actions && self.settings.prefs.providers.current().is_none() {
            return false;
        }
        if self.rx.is_some() {
            ui.spinner();
            ui.label("Checking repository and provider…");
            return true;
        }
        if self.release.root != self.desk.paths[0] || self.release.account != self.release_account()
        {
            self.begin_release(false);
            return true;
        }
        if self.release.view == View::List && self.account_picker(ui) {
            self.begin_release(false);
            return true;
        }
        if self.nav.focus_actions {
            self.release.search = true;
        }
        if self.release.search {
            let mut open = false;
            ui.horizontal_wrapped(|ui| {
                let field =
                    ui.add(TextEdit::singleline(&mut self.desk.search).hint_text("Find an action"));
                if self.nav.focus_actions {
                    field.request_focus();
                    self.nav.focus_actions = false
                }
                if "releases create release".contains(&self.desk.search.trim().to_lowercase()) {
                    open = ui.button("Releases  /  Create release").clicked()
                        || field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                }
                if ui.small_button("Close").clicked() {
                    self.release.search = false;
                    self.desk.search.clear()
                }
            });
            if open {
                self.begin_release(true);
                return true;
            }
        }
        if self.release.confirm.is_none() {
            if let Some(rx) = &self.release.poll {
                match rx.try_recv() {
                    Ok(board) => {
                        self.release.poll = None;
                        self.release.accept(board);
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => self.release.poll = None,
                    Err(_) => ui.ctx().request_repaint_after(Duration::from_millis(300)),
                }
            }
        }
        let mut reload = false;
        let mut create = false;
        let s = &mut self.release;
        let mut task = None;
        ui.horizontal_wrapped(|ui| {
            ui.heading(if actions {
                "Workflow runs"
            } else {
                match s.view {
                    View::List => "Releases",
                    View::Edit => "Create release",
                    View::Review => "Review release",
                    View::Pending => "Local release",
                    View::Monitor => "Release activity",
                }
            });
            ui.weak(&s.account);
            if !actions && s.view != View::List {
                ui.monospace(s.tag());
                reload = ui.button("All releases").clicked();
            } else {
                reload = ui.button("Reload").clicked();
                if !actions {
                    create = interface::primary(ui, "+ Create release").clicked()
                }
            }
        });
        if !s.info.is_empty() {
            ui.colored_label(interface::accent(ui), &s.info);
        }
        if !s.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &s.error);
        }
        ui.separator();
        if create || reload {
            self.begin_release(create);
            return true;
        }
        if s.head.is_empty() {
            return true;
        }
        if let Some(t) = s.confirm.clone() {
            task = s.confirmation(ui, t);
        } else if actions {
            s.host_status(ui);
            task = s.builds(ui);
        } else {
            match s.view {
                View::List => {
                    s.host_status(ui);
                    if !s.board.releases.is_empty() {
                        ui.strong("Hosted releases");
                        for r in &s.board.releases {
                            ui.push_id(&r.tag, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.monospace(&r.tag);
                                    ui.weak(if r.draft { "Draft" } else { "Published" });
                                    if !r.link.is_empty() {
                                        ui.hyperlink_to("Open", &r.link);
                                    }
                                    if s.tags.contains(&r.tag)
                                        && ui.small_button("View release").clicked()
                                    {
                                        task = Some(Task::Resume(r.tag.clone()))
                                    }
                                    ui.label(r.notes.lines().next().unwrap_or_default());
                                })
                            });
                        }
                    }
                    ui.add_space(10.);
                    ui.strong("Local tags");
                    if s.tags.is_empty() {
                        ui.weak("No tags yet. Create your first release above.");
                    }
                    egui::ScrollArea::vertical()
                        .max_height(300.)
                        .show(ui, |ui| {
                            for tag in &s.tags {
                                ui.horizontal_wrapped(|ui| {
                                    ui.monospace(tag);
                                    if tag
                                        .strip_prefix('v')
                                        .is_some_and(|v| Version::parse(v).is_ok())
                                        && ui.small_button("View runs & release").clicked()
                                    {
                                        task = Some(Task::Resume(tag.clone()))
                                    }
                                });
                            }
                        });
                }
                View::Edit => task = s.editor(ui),
                View::Review => {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("‹ Edit release").clicked() {
                            s.view = View::Edit
                        }
                        if ui
                            .button(if s.push {
                                "Review & push…"
                            } else {
                                "Review local tag…"
                            })
                            .clicked()
                        {
                            s.confirm = Some(Task::Ship)
                        }
                    });
                    s.summary(ui);
                    for e in &s.edits {
                        ui.push_id(&e.file, |ui| {
                            ui.collapsing(format!("{}  ·  Preview edits", e.file), |ui| {
                                diff(ui, e)
                            })
                        });
                    }
                    ui.collapsing("Release notes", |ui| {
                        ui.label(&s.notes);
                    });
                }
                View::Pending => {
                    ui.label(
                        "The commit and annotated tag are local. Pushing again will reuse them.",
                    );
                    s.summary(ui);
                    if !s.origin.is_empty() {
                        ui.checkbox(
                            &mut s.separate,
                            "Push separately if origin does not support atomic updates",
                        );
                    }
                    if !s.origin.is_empty() && ui.button("Push branch and tag…").clicked() {
                        s.confirm = Some(Task::Push)
                    }
                }
                View::Monitor => {
                    s.host_status(ui);
                    task = s.builds(ui);
                    s.publication(ui, &mut task);
                }
            }
        }
        if s.confirm.is_none()
            && (actions || s.view == View::Monitor)
            && s.monitor
            && task.is_none()
        {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            if s.poll.is_none() && s.next.is_some_and(|t| t <= Instant::now()) {
                let (tx, rx) = channel();
                s.poll = Some(rx);
                let origin = s.origin.clone();
                let sha = s.head.clone();
                let tag = if s.view == View::Monitor {
                    s.tag()
                } else {
                    String::new()
                };
                let host = self.release_host();
                thread::spawn(move || {
                    let _ = tx.send(host.board(&origin, &sha, tag));
                });
                return true;
            }
        }
        if let Some(t) = task {
            self.release_task(t);
            return true;
        }
        if s.view == View::List && s.board.cli && !actions {
            ui.separator();
            ui.toggle_value(&mut self.pane.extra, "More GitHub release actions");
            return !self.pane.extra;
        }
        true
    }
}
fn panel(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::group(ui.style())
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(14)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 9.;
                content(ui);
            });
        });
}
fn diff(ui: &mut Ui, e: &project::Edit) {
    let before = e
        .before
        .as_deref()
        .unwrap_or("")
        .lines()
        .collect::<Vec<_>>();
    let after = e.after.lines().collect::<Vec<_>>();
    let first = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let last = before[first..]
        .iter()
        .rev()
        .zip(after[first..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    egui::ScrollArea::both().max_height(270.).show(ui, |ui| {
        ui.monospace(format!("@@ line {} @@", first + 1));
        for (sign, color, lines) in [
            ("-", ui.visuals().error_fg_color, &before),
            ("+", interface::accent(ui), &after),
        ] {
            for line in &lines[first..lines.len() - last] {
                ui.label(
                    RichText::new(format!("{sign} {line}"))
                        .monospace()
                        .color(color),
                );
            }
        }
    });
}
impl State {
    fn host_status(&self, ui: &mut Ui) {
        if self.origin.is_empty() {
            ui.weak("Local repository · No origin configured.");
        }
        for issue in &self.board.issues {
            ui.colored_label(ui.visuals().warn_fg_color, issue);
        }
        if !self.board.link.is_empty() {
            ui.hyperlink_to(format!("Open on {}", self.board.service), &self.board.link);
        }
    }
    fn summary(&self, ui: &mut Ui) {
        Frame::group(ui.style()).show(ui, |ui| {
            ui.strong(if self.edits.is_empty() {
                "Tag the current commit".into()
            } else {
                self.title()
            });
            ui.monospace(format!(
                "{}  ·  {}  ·  {}",
                self.branch,
                self.tag(),
                &self.head[..8]
            ));
            if self.push || self.view == View::Pending {
                ui.label(format!(
                    "{} · {}",
                    if self.separate {
                        "Separate pushes · Branch may succeed without the tag"
                    } else {
                        "Atomic push to origin"
                    },
                    providers::identity(&self.origin).unwrap_or_else(|| "Git remote".into())
                ));
            } else {
                ui.weak("Local only · No push");
            }
            for e in &self.edits {
                ui.monospace(&e.file);
            }
        });
    }
    fn editor(&mut self, ui: &mut Ui) -> Option<Task> {
        let mut task = None;
        let mut tabs = vec!["Release settings".to_string()];
        if let Some(p) = self.projects.get(self.index) {
            tabs.push(p.file.clone());
            if p.name == "Rust" && self.locks.iter().any(|f| f == "Cargo.lock") {
                tabs.push("Cargo.lock".into())
            }
            if p.name == "Node.js" && self.locks.iter().any(|f| f == "package-lock.json") {
                tabs.push("package-lock.json".into())
            }
        } else if self.index > self.projects.len() {
            tabs.push("Custom file".into())
        }
        tabs.extend(["CHANGELOG.md".into(), "Commit & push".into()]);
        let notes = tabs.len() - 2;
        let end = notes + 1;
        let nav = |ui: &mut Ui, tab: &mut usize| {
            for (i, label) in tabs.iter().enumerate() {
                ui.selectable_value(tab, i, label);
            }
        };
        let mut content = |ui: &mut Ui, s: &mut State| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.heading(&tabs[s.tab]);
                ui.weak(format!("{} / {}", s.tab + 1, tabs.len()));
            });
            ui.separator();
            if s.dirty {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Commit or stash your changes before preparing a release.",
                );
            }
            if s.tab == 0 {
                s.edits.clear();
                let mut list: Vec<_> = s
                    .projects
                    .iter()
                    .map(|p| format!("{} · {}", p.name, p.file))
                    .collect();
                list.extend(["Tag only".into(), "Custom version file".into()]);
                let old = s.index;
                egui::ComboBox::from_label("Project")
                    .selected_text(&list[s.index])
                    .show_ui(ui, |ui| {
                        for (i, name) in list.iter().enumerate() {
                            ui.selectable_value(&mut s.index, i, name);
                        }
                    });
                if old != s.index {
                    s.version = bump(&s.current(), 0);
                    s.log = s.index != s.projects.len();
                }
                if s.index > s.projects.len() {
                    ui.label("Relative path to a UTF-8 file");
                    ui.text_edit_singleline(&mut s.custom);
                    ui.label("Field before = or :  ·  Leave blank for a single version");
                    ui.text_edit_singleline(&mut s.field);
                } else {
                    let current = s.current();
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(format!("Current  v{current}  →"));
                        ui.colored_label(
                            interface::accent(ui),
                            RichText::new(s.tag()).strong().size(18.),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (i, label) in ["Patch", "Minor", "Major"].iter().enumerate() {
                            let v = bump(&current, i);
                            if ui
                                .selectable_label(s.version == v, format!("{label}  {v}"))
                                .clicked()
                            {
                                s.version = v
                            }
                        }
                    });
                }
                ui.label("Next version · Add -rc.1 for a release candidate");
                ui.horizontal_wrapped(|ui| {
                    ui.text_edit_singleline(&mut s.version);
                    ui.monospace(s.tag());
                });
                if s.tags.contains(&s.tag()) {
                    ui.colored_label(ui.visuals().error_fg_color, "This tag already exists.");
                }
                ui.checkbox(&mut s.log, "Update CHANGELOG.md");
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Target");
                    ui.monospace(&s.branch);
                    ui.weak(providers::identity(&s.origin).unwrap_or_else(|| {
                        if s.origin.is_empty() {
                            "Local only".into()
                        } else {
                            "origin".into()
                        }
                    }));
                });
                if !s.dirty {
                    ui.colored_label(interface::accent(ui), "Working tree clean");
                }
                ui.weak("Review the file previews and release notes before committing.");
            } else if s.tab == notes {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut s.log, "Include in commit");
                    if ui.button("Use commit subjects").clicked() {
                        s.notes = s.generated.clone()
                    }
                });
                edit_notes(ui, &mut s.notes);
            } else if s.tab == end {
                ui.label("Commit and annotated tag title");
                let title = format!("Release {}", s.tag());
                ui.add(
                    TextEdit::singleline(&mut s.commit)
                        .hint_text(title)
                        .desired_width(f32::INFINITY),
                );
                ui.add_enabled(
                    !s.origin.is_empty(),
                    egui::Checkbox::new(&mut s.push, "Push branch and annotated tag together"),
                );
                ui.weak("Release notes are reviewed separately before public posting.");
                s.summary(ui);
            } else {
                ui.weak("Preview only · Files remain unchanged until confirmation.");
                ui.monospace(format!("{} → {}", s.current(), s.version));
                if let Some(e) = s.edits.iter().find(|e| {
                    e.file == tabs[s.tab] || (tabs[s.tab] == "Custom file" && e.file == s.custom)
                }) {
                    diff(ui, e)
                }
                if s.edits.is_empty() && s.error.is_empty()
                    || ui.button("Refresh file preview").clicked()
                {
                    task = Some(Task::Preview)
                }
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if s.tab > 0 && ui.button("‹ Back").clicked() {
                    s.tab -= 1
                }
                if s.tab < end {
                    if interface::primary(ui, format!("Next · {} ›", tabs[s.tab + 1])).clicked()
                    {
                        s.tab += 1
                    }
                } else if interface::primary(ui, "Prepare release").clicked() {
                    task = Some(Task::Prepare)
                }
            });
        };
        if ui.available_width() < 720. {
            ui.horizontal_wrapped(|ui| nav(ui, &mut self.tab));
            ui.separator();
            content(ui, self);
        } else {
            ui.horizontal_top(|ui| {
                panel(ui, |ui| {
                    ui.set_width(185.);
                    ui.strong("Workspace");
                    nav(ui, &mut self.tab);
                    ui.separator();
                    ui.weak("Recent changes");
                    for line in self.generated.lines().take(5) {
                        ui.label(RichText::new(line).size(12.));
                    }
                });
                panel(ui, |ui| content(ui, self));
            });
        }
        task
    }
    fn builds(&mut self, ui: &mut Ui) -> Option<Task> {
        let mut task = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Builds");
            if self.poll.is_some() {
                ui.spinner();
            }
            if ui.button("Refresh").clicked() {
                task = Some(Task::Refresh)
            }
            ui.checkbox(&mut self.monitor, "Monitor every 18 s");
        });
        if self.board.runs.is_empty() {
            ui.weak("No matching runs reported. A tag build may take a moment to appear.");
        }
        for (i, run) in self.board.runs.iter().enumerate() {
            ui.push_id(i, |ui| {
                Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("#{}  {}", run.id, run.name));
                        ui.weak(&run.reference);
                        ui.colored_label(
                            if run.passed() {
                                interface::accent(ui)
                            } else {
                                ui.visuals().warn_fg_color
                            },
                            &run.status,
                        );
                        if !run.link.is_empty() {
                            ui.hyperlink_to("Open run", &run.link);
                        }
                        if self.board.retry && run.retryable() && run.id != 0 {
                            if ui.button("Retry run…").clicked() {
                                self.confirm = Some(Task::Retry(i, false))
                            }
                            if run.failed_only && ui.button("Retry failed jobs…").clicked() {
                                self.confirm = Some(Task::Retry(i, true))
                            }
                        }
                    })
                });
            });
        }
        task
    }
    fn publication(&mut self, ui: &mut Ui, task: &mut Option<Task>) {
        ui.separator();
        let b = &self.board;
        if !b.publish {
            ui.weak("This account has no accessible hosted release API. The Git tag can be used independently.");
            return;
        }
        if let Some(r) = &b.current {
            if !r.link.is_empty() {
                ui.hyperlink_to("View on provider", &r.link);
            }
            if !r.draft {
                ui.strong("Published");
                ui.label(&r.notes);
                return;
            }
            ui.heading("Release draft");
            if ui.small_button("Use draft notes").clicked() {
                self.notes = r.notes.clone()
            }
        } else {
            ui.heading("Release notes");
        }
        edit_notes(ui, &mut self.notes);
        let manifest = b.assets.iter().any(|a| a == "SHA256SUMS");
        if !b.assets.is_empty() {
            ui.collapsing(format!("{} assets", b.assets.len()), |ui| {
                for a in &b.assets {
                    ui.monospace(a);
                }
            });
            if manifest {
                if b.cli && ui.button("Download and verify checksums").clicked() {
                    *task = Some(Task::Verify(None))
                }
                if ui.button("Verify downloaded folder…").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        *task = Some(Task::Verify(Some(dir)))
                    }
                }
                if self.verified {
                    ui.colored_label(interface::accent(ui), "Checksums verified");
                }
            }
        }
        let ready = b.runs.iter().all(|r| r.passed()) && (!manifest || self.verified);
        if !ready {
            ui.weak("Resolve unfinished builds and verify available checksums before publishing.");
        }
        ui.horizontal_wrapped(|ui| {
            if b.draft && ui.button("Save draft…").clicked() {
                self.confirm = Some(Task::Save)
            }
            if ui
                .add_enabled(
                    ready && !self.notes.trim().is_empty(),
                    egui::Button::new("Publish release…"),
                )
                .clicked()
            {
                self.confirm = Some(Task::Publish)
            }
        });
    }
    fn confirmation(&mut self, ui: &mut Ui, t: Task) -> Option<Task> {
        let mut answer = None;
        Frame::group(ui.style()).show(ui, |ui| {
            let label = match t {
                Task::Retry(i, failed) => {
                    let r = &self.board.runs[i];
                    ui.heading(format!("Retry #{} · {}?", r.id, r.name));
                    ui.label(
                        "This may run deployment jobs again. No commit or tag will be pushed.",
                    );
                    if failed {
                        "Retry failed jobs"
                    } else {
                        "Retry run"
                    }
                }
                Task::Publish | Task::Save => {
                    ui.heading(format!("{} · {}", self.board.service, self.tag()));
                    ui.label(&self.notes);
                    if t == Task::Publish {
                        if self.board.runs.is_empty(){ui.colored_label(ui.visuals().warn_fg_color,"No matching CI results were reported. Confirm the build separately before publishing.");}
                        ui.label(format!("{} attached assets",self.board.assets.len()));
                        ui.strong(
                            "Make this release visible to everyone who can read the repository?",
                        );
                        "Publish release"
                    } else {
                        "Save draft"
                    }
                }
                _ => {
                    self.summary(ui);
                    if t == Task::Push {
                        "Push existing commit and tag"
                    } else if self.push {
                        "Create and push release"
                    } else {
                        "Create local release"
                    }
                }
            };
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = None
                }
                if ui.button(label).clicked() {
                    answer = Some(t.clone())
                }
            });
        });
        answer
    }
}
fn edit_notes(ui: &mut Ui, notes: &mut String) {
    let editor = |ui: &mut Ui, text: &mut String| {
        ui.add(
            TextEdit::multiline(text)
                .desired_width(f32::INFINITY)
                .desired_rows(11)
                .code_editor(),
        );
    };
    let preview = |ui: &mut Ui, text: &str| {
        ui.strong("Preview");
        for l in text.lines() {
            if l.starts_with('#') {
                ui.strong(l.trim_start_matches('#').trim());
            } else if let Some(x) = l.strip_prefix("- ") {
                ui.label(format!("• {x}"));
            } else {
                ui.label(l);
            }
        }
    };
    if ui.available_width() > 600. {
        ui.columns(2, |cols| {
            cols[0].strong("Markdown");
            editor(&mut cols[0], notes);
            preview(&mut cols[1], notes);
        });
    } else {
        editor(ui, notes);
        ui.collapsing("Preview", |ui| preview(ui, notes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn github_release_commands_have_one_toggle() {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        app.desk.page = "Releases".into();
        app.release.root = "sample".into();
        app.desk.paths.push(app.release.root.clone());
        app.release.account = app.release_account();
        app.release.head = "0123456789".into();
        app.release.board.cli = true;
        for open in [false, true] {
            app.pane.extra = open;
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
            });
            let has = |label: &str| {
                frame.shapes.iter().any(
                    |shape| matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()==label),
                )
            };
            assert!(has("More GitHub release actions"));
            assert!(!has("More actions & workflows"));
            assert_eq!(has("Draft release"), open);
            assert_eq!(has("All actions"), open);
        }
    }
    #[test]
    fn release_workspace_keeps_the_review_step_reachable() {
        for (width, visuals) in [
            (710., egui::Visuals::light()),
            (1210., egui::Visuals::dark()),
        ] {
            let ctx = egui::Context::default();
            ctx.set_visuals(visuals);
            let mut s = State {
                view: View::Edit,
                head: "123456789".into(),
                branch: "main".into(),
                version: "1.2.3".into(),
                notes: "## Fixes\n- Sprites".into(),
                ..Default::default()
            };
            for (i, expected) in ["Working tree clean", "Preview", "Prepare release"]
                .iter()
                .enumerate()
            {
                s.tab = i;
                let frame = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 620.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            assert!(s.editor(ui).is_none());
                        });
                    },
                );
                assert!(frame.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()==*expected && t.pos.x+t.galley.size().x<=width)),"{expected} at {width}");
            }
        }
    }
}
