use super::*;
use egui::{Align, Button, Layout, ScrollArea, TextEdit, Ui};
#[derive(Default)]
pub struct Pane {
    pub tab: String,
    pub items: Vec<String>,
    pub query: String,
    pub file: String,
    pub staged: bool,
    pub text: Option<review::Preview>,
    pub mode: review::Mode,
    pub extra: bool,
    pub drafts: BTreeMap<PathBuf, Defaults>,
    pub title: String,
    pub body: String,
    pub width: f32,
    pub committing: bool,
}
pub(crate) fn conflicted(code: &str) -> bool {
    code.contains('U') || matches!(code, "AA" | "DD")
}
fn includes(code: &str, staged: bool) -> bool {
    if conflicted(code) || code == "??" {
        return !staged;
    }
    code.as_bytes()
        .get(if staged { 0 } else { 1 })
        .is_some_and(|b| *b != b' ')
}
fn change_label(code: &str, staged: bool) -> &'static str {
    if conflicted(code) {
        return "Conflict";
    }
    match code.as_bytes().get(if staged { 0 } else { 1 }) {
        Some(b'?') => "New",
        Some(b'D') => "Deleted",
        Some(b'A') => "Added",
        _ => "Edited",
    }
}
pub(crate) fn patch(p: &Path, file: &str, staged: bool, new: bool) -> Result<String, String> {
    if new {
        let path = p.join(file);
        if path.is_symlink() || !path.is_file() {
            return Ok("No regular file to preview.".into());
        }
        if path.metadata().map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
            return Ok("Large file · no inline diff.".into());
        }
    }
    let mut cmd = git(p);
    cmd.args([
        "--literal-pathspecs",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--unified=3",
        "--output-indicator-new=+",
        "--output-indicator-old=-",
        "--output-indicator-context= ",
    ]);
    if staged {
        cmd.arg("--cached");
    }
    if new {
        cmd.args(["--no-index", "--", "/dev/null", file]);
    } else {
        cmd.args(["--", file]);
    }
    let o = cmd.output().map_err(|e| e.to_string())?;
    if !(o.status.success() || new && o.status.code() == Some(1)) {
        return Err(String::from_utf8_lossy(&o.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}
fn staging(p: &Path, unstage: bool, file: Option<&str>) -> Vec<String> {
    let mut args = if !unstage {
        vec!["git", "add", "-A"]
    } else if git(p)
        .args(["rev-parse", "--verify", "HEAD"])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        vec!["git", "restore", "--staged"]
    } else {
        vec!["git", "rm", "--cached", "-r", "--ignore-unmatch"]
    };
    args.extend(["--", file.unwrap_or(".")]);
    args.into_iter().map(String::from).collect()
}
fn commit(title: &str, body: &str, push: bool) -> Vec<Vec<String>> {
    let mut args = vec![
        "git".to_owned(),
        "commit".into(),
        "-m".into(),
        title.trim().into(),
    ];
    if !body.trim().is_empty() {
        args.extend(["-m".into(), body.trim().into()])
    }
    let mut steps = vec![args];
    if push {
        steps.push(vec!["git".into(), "push".into()])
    }
    steps
}
impl Dashboard {
    pub fn init_pane(&mut self, p: &Path) {
        let d = self
            .pane
            .drafts
            .get(p)
            .cloned()
            .unwrap_or_else(|| self.defaults());
        self.pane.mode = if self.settings.prefs.unified_diff {
            review::Mode::Unified
        } else {
            review::Mode::Split
        };
        self.pane.title = d.title;
        self.pane.body = d.body;
        self.pane.text = None;
        self.pane.file.clear();
        self.pane.extra = false;
    }
    pub fn split_changes(&mut self, ui: &mut Ui) {
        let p = self.desk.paths[0].clone();
        let mut job = None;
        let mut resolve = None;
        let mut line_result = None;
        let locked = self.desk.files.iter().any(|(c, _)| conflicted(c));
        let count = |staged| {
            self.desk
                .files
                .iter()
                .filter(|(c, _)| includes(c, staged))
                .count()
        };
        let (working, staged) = (count(false), count(true));
        let pane = &mut self.pane;
        if !self
            .desk
            .files
            .iter()
            .any(|(code, file)| *file == pane.file && includes(code, pane.staged))
        {
            if let Some((c, f)) = self
                .desk
                .files
                .iter()
                .find(|(_, f)| *f == pane.file)
                .or_else(|| self.desk.files.iter().find(|(c, _)| includes(c, false)))
                .or_else(|| self.desk.files.first())
            {
                pane.file = f.clone();
                pane.staged = !includes(c, false)
            } else {
                pane.file.clear()
            }
            pane.text = None;
        }
        let total = ui.available_width();
        let h = (ui.ctx().screen_rect().height() - 255.).clamp(370., 1200.);
        let left = if pane.width == 0. {
            total * 0.34
        } else {
            pane.width
        };
        let left = left.clamp(230., (total * 0.58).max(230.));
        let fill = ui.visuals().faint_bg_color;
        let green = crate::interface::accent(ui);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(left, h), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left);
                ui.horizontal(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.nav.file_filter)
                            .desired_width((left - 88.).max(70.))
                            .hint_text("Find changed files"),
                    );
                    if ui.button("Reload").clicked() {
                        self.desk.files = desk::changes(&p);
                        pane.text = None;
                        self.details.insert(p.clone(), inspect(&p, false));
                    }
                });
                ScrollArea::vertical()
                    .id_salt("index")
                    .auto_shrink([false, false])
                    .max_height(h - 205.)
                    .show(ui, |ui| {
                        for (group, n) in [(false, working), (true, staged)] {
                            ui.horizontal(|ui| {
                                ui.strong(format!(
                                    "{}  {n}",
                                    if group { "Staged" } else { "Changes" }
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled(
                                            n > 0 && !locked,
                                            Button::new(if group {
                                                "Unstage all"
                                            } else {
                                                "Stage all"
                                            })
                                            .small(),
                                        )
                                        .on_hover_text(
                                            "Applies to every file including filtered rows",
                                        )
                                        .clicked()
                                    {
                                        job = Some(vec![staging(&p, group, None)])
                                    }
                                });
                            });
                            ui.separator();
                            for (code, file) in &self.desk.files {
                                if !includes(code, group)
                                    || !file
                                        .to_lowercase()
                                        .contains(&self.nav.file_filter.to_lowercase())
                                {
                                    continue;
                                }
                                let selected = pane.file == *file && pane.staged == group;
                                ui.push_id((file, group), |ui| {
                                    egui::Frame::new()
                                        .inner_margin(4)
                                        .corner_radius(5.)
                                        .fill(if selected {
                                            ui.visuals().selection.bg_fill
                                        } else {
                                            fill
                                        })
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let caption = change_label(code, group);
                                                let action = if conflicted(code) {
                                                    "Resolve"
                                                } else if group {
                                                    "Unstage"
                                                } else {
                                                    "Stage"
                                                };
                                                let width = (ui.available_width() - 74.).max(70.);
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(width, 34.),
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        ui.set_width(width);
                                                        let name =
                                                            file.rsplit('/').next().unwrap_or(file);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(name).strong(),
                                                            )
                                                            .truncate(),
                                                        );
                                                        let dir = file
                                                            .rsplit_once('/')
                                                            .map_or("", |v| v.0);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(format!(
                                                                    "{caption}   {dir}"
                                                                ))
                                                                .small()
                                                                .color(if group {
                                                                    green
                                                                } else {
                                                                    ui.visuals().text_color()
                                                                }),
                                                            )
                                                            .truncate(),
                                                        );
                                                    },
                                                );
                                                let area = egui::Rect::from_min_size(
                                                    ui.min_rect().min,
                                                    egui::vec2(width, 36.),
                                                );
                                                if ui
                                                    .interact(
                                                        area,
                                                        ui.id().with("choose"),
                                                        egui::Sense::click(),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(file)
                                                    .clicked()
                                                {
                                                    pane.file = file.clone();
                                                    pane.staged = group;
                                                    pane.text = None
                                                }
                                                if ui.small_button(action).clicked() {
                                                    if conflicted(code) {
                                                        resolve = Some(file.clone())
                                                    } else {
                                                        job = Some(vec![staging(
                                                            &p,
                                                            group,
                                                            Some(file),
                                                        )]);
                                                        pane.file = file.clone();
                                                        pane.staged = !group
                                                    }
                                                }
                                            });
                                        });
                                });
                            }
                        }
                        if self.desk.files.is_empty() {
                            ui.weak("Working tree clean");
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong("Commit staged");
                    ui.weak(format!("{} / 72", pane.title.chars().count()));
                    if self.settings.prefs.ai.enabled
                        && staged > 0
                        && ui
                            .small_button("Draft")
                            .on_hover_text("Review the staged diff before asking your model")
                            .clicked()
                    {
                        match output(
                            &p,
                            &[
                                "diff",
                                "--cached",
                                "--no-ext-diff",
                                "--no-textconv",
                                "--no-color",
                            ],
                        ) {
                            Ok(text) => self.assistant.prepare(&p, true, text),
                            Err(e) => self.error = e,
                        }
                    }
                });
                let edited = ui
                    .add(
                        TextEdit::singleline(&mut pane.title)
                            .hint_text("Commit title")
                            .desired_width(f32::INFINITY),
                    )
                    .changed();
                if ui
                    .add(
                        TextEdit::multiline(&mut pane.body)
                            .hint_text("Description (optional)")
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                    || edited
                {
                    pane.drafts.insert(
                        p.clone(),
                        Defaults {
                            title: pane.title.clone(),
                            body: pane.body.clone(),
                        },
                    );
                }
                let info = self.details.get(&p).and_then(|s| s.as_ref().ok());
                let title = desk::expand(&pane.title, &p, info);
                let body = desk::expand(&pane.body, &p, info);
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(staged > 0 && !title.trim().is_empty() && !locked, |ui| {
                        let save =
                            crate::interface::primary(ui, format!("Commit ({staged})")).clicked();
                        let send = ui.button("Commit & push").clicked();
                        if save || send {
                            job = Some(commit(&title, &body, send));
                            pane.committing = true;
                        }
                    });
                    if ui
                        .add_enabled(!locked, Button::new("Push"))
                        .on_hover_text("Push existing commits only")
                        .clicked()
                    {
                        job = Some(vec![vec!["git".into(), "push".into()]])
                    }
                });
                if locked {
                    ui.colored_label(Color32::LIGHT_RED, "Resolve conflicts first");
                } else if staged == 0 {
                    ui.weak("Stage files to include them in a commit.");
                }
            });
            let (grip, r) = ui.allocate_exact_size(egui::vec2(5., h), egui::Sense::drag());
            ui.painter().vline(
                grip.center().x,
                grip.y_range(),
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
            if r.on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .dragged()
            {
                pane.width = left + ui.input(|i| i.pointer.delta().x)
            }
            let remaining = ui.available_width();
            ui.allocate_ui_with_layout(
                egui::vec2(remaining, h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(remaining);
                    if pane.file.is_empty() {
                        ui.add_space(80.);
                        ui.vertical_centered(|ui| {
                            ui.heading("No pending changes");
                            ui.weak("Select History to inspect previous commits.");
                        });
                        return;
                    }
                    let new = self
                        .desk
                        .files
                        .iter()
                        .any(|(c, f)| *c == "??" && *f == pane.file);
                    let conflict = self
                        .desk
                        .files
                        .iter()
                        .any(|(c, f)| *f == pane.file && conflicted(c));
                    if pane.text.is_none() {
                        use review::Source::*;
                        let file = &pane.file;
                        let status = self
                            .desk
                            .files
                            .iter()
                            .find(|(_, f)| f == file)
                            .map(|(c, _)| c.as_bytes()[usize::from(!pane.staged)])
                            .unwrap_or_default();
                        let before = if conflict {
                            Blob(format!(":2:{file}"))
                        } else if new || status == b'A' {
                            Absent
                        } else if pane.staged {
                            Blob(format!("HEAD:{file}"))
                        } else {
                            Blob(format!(":0:{file}"))
                        };
                        let after = if status == b'D' {
                            Absent
                        } else if pane.staged {
                            Blob(format!(":0:{file}"))
                        } else {
                            Disk(file.clone())
                        };
                        pane.text = Some(review::Preview::new(
                            patch(&p, file, pane.staged, new).unwrap_or_else(|e| e),
                            new,
                            [before, after],
                        ));
                    }
                    let view = pane.text.as_mut().unwrap();
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&pane.file).strong().size(16.))
                                .truncate(),
                        )
                        .on_hover_text(&pane.file);
                        if self.settings.prefs.ai.enabled && ui.small_button("AI review").clicked()
                        {
                            self.assistant.prepare(&p, false, view.text.clone());
                        }
                        if !pane.staged
                            && !new
                            && !locked
                            && view.text.contains("@@ ")
                            && ui.small_button("Stage hunks").clicked()
                        {
                            self.desk.diff = Some(desk::parse_diff(pane.file.clone(), &view.text))
                        }
                    });
                    if let Some(action) = view.actions(ui, pane.staged, locked, pane.mode) {
                        line_result = Some(
                            view.apply(&p, &pane.file, new, action)
                                .map(|_| format!("{action:?} · {}", pane.file)),
                        );
                    }
                    let labels = if conflict {
                        ["Our version", "Working tree"]
                    } else if pane.staged {
                        ["Last commit", "Staged"]
                    } else {
                        ["Index", "Working tree"]
                    };
                    ui.push_id((&p, &pane.file, pane.staged), |ui| {
                        view.draw(ui, &p, &mut pane.mode, labels, h - 145.)
                    });
                },
            );
        });
        if let Some(result) = line_result {
            pane.text = None;
            self.desk.files = desk::changes(&p);
            self.details.insert(p.clone(), inspect(&p, false));
            match result {
                Ok(message) => {
                    self.status = message;
                    self.error.clear();
                }
                Err(e) => self.error = e,
            }
            return;
        }
        if let Some(file) = resolve {
            match desk::load_conflict(&p, &file) {
                Ok(c) => self.desk.conflict = Some(c),
                Err(e) => self.error = e,
            }
        }
        if let Some(steps) = job {
            self.error.clear();
            self.desk.pending = vec![(p, steps)];
            self.run_jobs()
        }
    }
}

impl Dashboard {
    pub fn page_intro(&mut self, ui: &mut Ui) {
        if !self.desk.paths.is_empty() {
            return;
        }
        let page = self.desk.page.clone();
        if page == "Activity" {
            return;
        }
        let links = if matches!(page.as_str(), "GitHub browser" | "Accounts") {
            vec![
                ("GitHub browser", "Repositories"),
                ("Accounts", "Sign-in & accounts"),
            ]
        } else if page == "Clone / Init" {
            vec![]
        } else {
            vec![
                ("Workspace", "Folders"),
                ("Automation", "Sync"),
                ("Schedules", "Schedules"),
                ("Desktop", "Tray & startup"),
                ("Activity", "Activity"),
            ]
        };
        ui.horizontal_wrapped(|ui| {
            for (key, label) in links {
                if ui
                    .add_enabled(
                        self.rx.is_none(),
                        egui::Button::new(label).selected(key == page),
                    )
                    .clicked()
                {
                    self.open_desk(vec![], key)
                }
            }
        });
        let help = match self.desk.page.as_str() {
            "Workspace" => "Manage scan locations, exclusions and preferences.",
            "Automation" => "Decide what runs in the background and which changes need review.",
            "Desktop" => "Customize your workspace, tray and signed updates.",
            "Activity" => "Search recent operations and export the log for troubleshooting.",
            "GitHub browser" => {
                "Open a local copy, manage its categories or clone a repository into the folder below."
            }
            "Clone / Init" => {
                "Choose a source and a new local folder. Leave the URL blank for a new repository."
            }
            _ => "Manage cloud accounts and self-hosted servers.",
        };
        ui.weak(help);
        ui.separator();
    }
    pub fn browse_tab(&mut self, ui: &mut Ui) {
        let p = &self.desk.paths[0];
        let page = self.desk.page.as_str();
        let (help, args): (&str, &[&str]) = match page {
            "Tags" => (
                "Browse recent tags and compare revisions.",
                &[
                    "tag",
                    "--sort=-creatordate",
                    "--format=%(refname:short)%09%(subject)",
                ],
            ),
            "Remotes" => ("Review fetch and push destinations.", &["remote", "-v"]),
            "Stashes" => (
                "Inspect a saved worktree before applying or restoring it.",
                &["stash", "list", "--format=%gd%09%s"],
            ),
            "Advanced" => (
                "Worktrees, submodules, large files and maintenance.",
                &["worktree", "list"],
            ),
            "Recovery" => (
                "Recent HEAD movements. Verify the revision before changing history.",
                &["reflog", "-20", "--format=%h%09%gs"],
            ),
            _ => return,
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(page);
            ui.weak(help);
            if ui.small_button("Reload").clicked() {
                self.pane.tab.clear()
            }
        });
        if self.pane.tab != page {
            self.pane.tab = page.into();
            self.pane.query.clear();
            self.pane.items = match output(p, args) {
                Ok(v) => v
                    .lines()
                    .filter(|row| {
                        page != "Remotes"
                            || !row.ends_with(" (push)")
                            || !v.contains(&row.replace(" (push)", " (fetch)"))
                    })
                    .map(desk::clean)
                    .collect(),
                Err(e) => {
                    self.error = e;
                    vec![]
                }
            };
        }
        if self.pane.items.len() > 5 {
            ui.add(
                TextEdit::singleline(&mut self.pane.query)
                    .hint_text(format!("Filter {}", page.to_lowercase())),
            );
        }
        if self.pane.items.is_empty() {
            ui.weak(match page {
                "Tags" => "No tags yet. Create a tag to mark a release.",
                "Stashes" => "No saved changes. Stash your work to set it aside.",
                "Remotes" => "No remotes configured. Add a remote to publish a branch.",
                "Recovery" => "No recent branch movements.",
                _ => "No entries found.",
            });
        }
        let mut picked = None;
        ScrollArea::vertical()
            .id_salt(("index", page))
            .max_height(210.)
            .show(ui, |ui| {
                for row in self
                    .pane
                    .items
                    .iter()
                    .filter(|s| s.to_lowercase().contains(&self.pane.query.to_lowercase()))
                {
                    let parts = row.split('\t').collect::<Vec<_>>();
                    let (short, note) = (parts[0], parts.get(1).copied().unwrap_or(""));
                    ui.push_id(row, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(short);
                            let options: &[(&str, &str, &str)] = match page {
                                "Tags" => &[
                                    ("Inspect", "Inspect commit", "Revision"),
                                    ("Push", "Push tag", "Tag"),
                                ],
                                "Stashes" => &[
                                    ("View", "Show stash", "Stash"),
                                    ("Apply", "Apply stash", "Stash"),
                                    ("Pop", "Pop stash", "Stash"),
                                ],
                                "Remotes" => &[("Edit URL", "Change URL", "Remote")],
                                "Recovery" => &[
                                    ("Inspect", "Inspect commit", "Revision"),
                                    ("Recover branch", "Create recovery branch", "Revision"),
                                ],
                                _ => &[],
                            };
                            if let Some((first, more)) = options.split_first() {
                                if ui.small_button(first.0).clicked() {
                                    picked = Some((first.1, first.2, short.to_owned()));
                                }
                                if !more.is_empty() {
                                    ui.menu_button("More", |ui| {
                                        for (button, action, key) in more {
                                            if ui.button(*button).clicked() {
                                                picked = Some((*action, *key, short.to_owned()));
                                                ui.close_menu()
                                            }
                                        }
                                    });
                                }
                            }
                            if !note.is_empty() {
                                ui.weak(note);
                            }
                        })
                    });
                    ui.separator();
                }
            });
        if let Some((action, key, value)) = picked {
            if let Some(line) = include_str!("actions.txt")
                .lines()
                .find(|l| l.split('|').nth(1) == Some(action))
            {
                self.desk.action = line.split('|').nth(2).unwrap().into();
                self.desk.values.insert(key.into(), value);
                self.desk.search.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_stage_and_push() {
        let root = std::env::temp_dir().join(format!("split-view-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        output(&root, &["init", "--bare", "remote.git"]).unwrap();
        output(&root, &["clone", "remote.git", "repo"]).unwrap();
        let p = root.join("repo");
        for (k, v) in [
            ("user.name", "Test"),
            ("user.email", "test@example.org"),
            ("commit.gpgsign", "false"),
        ] {
            output(&p, &["config", k, v]).unwrap();
        }
        let run = |args: Vec<String>| desk::execute_step(&p, &args).unwrap();
        let file = "notes [1].txt";
        fs::write(p.join(file), "one\n").unwrap();
        assert!(patch(&p, file, false, true).unwrap().contains("+one"));
        run(staging(&p, false, Some(file)));
        run(staging(&p, true, Some(file)));
        assert_eq!(desk::changes(&p)[0].0, "??");
        run(staging(&p, false, None));
        fs::write(p.join(file), "two\n").unwrap();
        let code = &desk::changes(&p)[0].0;
        assert!(includes(code, true) && includes(code, false));
        assert!(patch(&p, file, true, false).unwrap().contains("+one"));
        assert!(patch(&p, file, false, false).unwrap().contains("+two"));
        for args in commit("First", "Body", true) {
            run(args);
        }
        assert_eq!(output(&p, &["show", "@{u}:notes [1].txt"]).unwrap(), "one");
        assert_eq!(desk::changes(&p)[0].0, " M");
        run(staging(&p, false, Some(file)));
        run(staging(&p, true, None));
        assert_eq!(desk::changes(&p)[0].0, " M");
        fs::remove_dir_all(root).unwrap()
    }
    #[test]
    fn conflicts_are_not_staged() {
        for code in ["UU", "DD", "AA", "AU"] {
            assert!(conflicted(code));
            assert!(!includes(code, true));
            assert!(includes(code, false));
        }
    }
}
