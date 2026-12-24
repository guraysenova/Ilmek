use super::*;
use egui::{ScrollArea, TextEdit, Ui};

#[derive(Default)]
pub struct Branches {
    pub current: String,
    refs: Vec<Branch>,
    filter: String,
    remote: bool,
    pub selected: String,
    create: bool,
    name: String,
    comparison: Option<Result<Compare, String>>,
    strategy: usize,
    pub loaded: bool,
    load_error: Option<String>,
}
struct Branch {
    full: String,
    name: String,
    remote: bool,
    subject: String,
    upstream: String,
    oid: String,
}
#[derive(PartialEq)]
struct Compare {
    ahead: usize,
    behind: usize,
    stat: String,
    log: String,
    dirty: bool,
}
fn list(p: &Path) -> Result<Vec<Branch>, String> {
    let data = output(
        p,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%09%(objectname)%09%(upstream:short)%09%(symref)%09%(subject)",
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    Ok(data
        .lines()
        .filter_map(|line| {
            let mut row = line.splitn(5, '\t');
            let full = row.next()?;
            let remote = full.starts_with("refs/remotes/");
            let name = full.strip_prefix(if remote {
                "refs/remotes/"
            } else {
                "refs/heads/"
            })?;
            let oid = row.next()?.to_string();
            let upstream = row.next().unwrap_or_default().to_string();
            if !row.next().unwrap_or_default().is_empty() {
                return None;
            }
            Some(Branch {
                full: full.into(),
                name: name.into(),
                remote,
                oid,
                upstream,
                subject: row.next().unwrap_or_default().into(),
            })
        })
        .collect())
}
fn compare(p: &Path, oid: &str) -> Result<Compare, String> {
    let range = format!("HEAD...{oid}");
    let counts = output(p, &["rev-list", "--left-right", "--count", &range, "--"])?;
    let mut counts = counts.split_whitespace().map(|v| v.parse().unwrap_or(0));
    let behind = counts.next().ok_or("No comparison")?;
    let ahead = counts.next().ok_or("No comparison")?;
    let dirty = !output(p, &["status", "--porcelain"])?.is_empty();
    let log = output(
        p,
        &["log", "--oneline", "-12", &format!("HEAD..{oid}"), "--"],
    )?;
    let stat = output(
        p,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--stat",
            &range,
            "--",
        ],
    )?;
    Ok(Compare {
        ahead,
        behind,
        log,
        stat,
        dirty,
    })
}
fn switch(branch: &Branch) -> Vec<String> {
    let mut command = vec!["git".into(), "switch".into()];
    if branch.remote {
        command.push("--track".into());
    }
    command.extend([
        "--".into(),
        if branch.remote {
            branch.full.clone()
        } else {
            branch.name.clone()
        },
    ]);
    command
}
fn create(p: &Path, name: &str, base: Option<&Branch>) -> Result<Vec<String>, String> {
    let name = name.trim();
    if name.starts_with('-')
        || name.is_empty()
        || name == "HEAD"
        || name.contains("@{")
        || output(p, &["check-ref-format", &format!("refs/heads/{name}")]).is_err()
    {
        return Err("Enter a valid new branch name.".into());
    }
    let mut args = vec!["git".into(), "switch".into(), "-c".into(), name.into()];
    if let Some(b) = base {
        args.push(b.oid.clone())
    }
    Ok(args)
}
fn merge(branch: &Branch, strategy: usize) -> Vec<String> {
    let flag = ["--ff", "--ff-only", "--no-ff", "--squash"][strategy];
    vec![
        "git".into(),
        "merge".into(),
        "--no-edit".into(),
        flag.into(),
        branch.oid.clone(),
    ]
}
impl Dashboard {
    fn branch_job(&mut self, p: PathBuf, command: Vec<String>) {
        self.desk.pending = vec![(p, vec![command])];
        self.error.clear();
        self.review_steps();
    }
    pub fn branch_picker(&mut self, ui: &mut Ui, p: &Path) {
        let name = self
            .details
            .get(p)
            .and_then(|s| s.as_ref().ok())
            .map(|s| s.branch.as_str())
            .unwrap_or("Branch");
        let state = &mut self.desk.branches;
        let mut action = None;
        let mut manage = false;
        ui.menu_button(
            egui::RichText::new(format!("Branch  {name}")).color(interface::accent(ui)),
            |ui| {
                if !state.loaded {
                    match list(p) {
                        Ok(items) => state.refs = items,
                        Err(e) => self.error = e,
                    }
                    state.loaded = true;
                }
                ui.set_min_width(235.);
                ui.add(
                    TextEdit::singleline(&mut state.filter)
                        .hint_text("Find a local branch")
                        .desired_width(225.),
                );
                ScrollArea::vertical().max_height(235.).show(ui, |ui| {
                    for branch in state.refs.iter().filter(|b| {
                        !b.remote && b.name.to_lowercase().contains(&state.filter.to_lowercase())
                    }) {
                        if ui
                            .selectable_label(branch.name == name, &branch.name)
                            .on_hover_text(&branch.subject)
                            .clicked()
                        {
                            if name != branch.name {
                                action = Some(switch(branch));
                            }
                            ui.close_menu();
                        }
                    }
                });
                ui.separator();
                if ui.button("Create, track or merge…").clicked() {
                    manage = true;
                    ui.close_menu();
                }
            },
        );
        if manage {
            self.desk.page = "Branches".into();
            self.pane.tab.clear();
            self.desk.action.clear();
            self.desk.search.clear();
            state.filter.clear();
        }
        if let Some(args) = action {
            self.branch_job(p.to_owned(), args)
        }
    }
    pub fn branch_view(&mut self, ui: &mut Ui) {
        let p = self.desk.paths[0].clone();
        let b = &mut self.desk.branches;
        if self.pane.tab != "Branches" {
            self.pane.tab = "Branches".into();
            b.current = output(&p, &["symbolic-ref", "--short", "HEAD"])
                .unwrap_or_else(|_| "Detached HEAD".into());
            b.load_error = None;
            b.refs = match list(&p) {
                Ok(v) => v,
                Err(e) => {
                    b.load_error = Some(e);
                    vec![]
                }
            };
            b.loaded = true;
            b.comparison = None;
            if !b.refs.iter().any(|r| r.full == b.selected) {
                b.selected.clear();
            }
        }
        if let Some(error) = &b.load_error {
            interface::state_panel(ui, "Could not load branches", error);
            if ui.button("Try again").clicked() {
                self.pane.tab.clear();
            }
            return;
        }
        let mut job = None;
        let local = b.refs.iter().filter(|r| !r.remote).count();
        let remote = b.refs.len() - local;
        ui.horizontal_wrapped(|ui| {
            for (is_remote, title) in [
                (false, format!("Local ({local})")),
                (true, format!("Remote ({remote})")),
            ] {
                if interface::tab(ui, b.remote == is_remote, title).clicked()
                    && b.remote != is_remote
                {
                    b.remote = is_remote;
                    b.selected.clear();
                    b.comparison = None;
                    b.create = false;
                    b.filter.clear();
                }
            }
            if !b.refs.is_empty() || !b.filter.is_empty() {
                ui.add(
                    TextEdit::singleline(&mut b.filter)
                        .hint_text("Search branches")
                        .desired_width(160.),
                );
            }
            if !b.create
                && (local > 0 || b.current == "Detached HEAD")
                && interface::primary(ui, "New branch").clicked()
            {
                b.create = true;
                b.name.clear();
                b.selected.clear();
            }
            if ui.small_button("Refresh").clicked() {
                self.pane.tab.clear();
            }
            if ui
                .small_button("Fetch")
                .on_hover_text("Update remote branches")
                .clicked()
            {
                job = Some(vec!["git".into(), "fetch".into(), "--all".into()]);
            }
        });
        let query = b.filter.trim().to_lowercase();
        let entries: Vec<_> = b
            .refs
            .iter()
            .filter(|r| r.remote == b.remote && r.name.to_lowercase().contains(&query))
            .collect();
        if entries.is_empty() && !b.create {
            if !query.is_empty() {
                interface::state_panel(
                    ui,
                    "No matching branches",
                    "Try another branch name or clear the search to see all branches in this list.",
                );
                if ui.button("Clear search").clicked() {
                    b.filter.clear();
                }
            } else if b.remote {
                interface::state_panel(ui,"No remote branches","Fetch to update remote branches. If you haven't connected a remote, choose More → Remotes to add one.");
            } else {
                interface::state_panel(ui,"No local branches yet",&format!("Your first commit in Changes will create {}. You can also track an existing branch from Remote.",b.current));
            }
            if let Some(args) = job {
                self.branch_job(p, args);
            }
            return;
        }
        if !b.create && !entries.iter().any(|r| r.full == b.selected) {
            b.selected = entries
                .iter()
                .find(|r| !r.remote && r.name == b.current)
                .map(|r| r.full.clone())
                .unwrap_or_default();
            b.comparison = None;
        }
        let width = ui.available_width();
        let left = (width * 0.36).clamp(180., 340.);
        let h = (ui.ctx().screen_rect().height() - 412.).clamp(230., 650.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(left, h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(left);
                    ScrollArea::vertical()
                        .id_salt(("refs", b.remote))
                        .max_height(h)
                        .auto_shrink([false, false])
                        .show_rows(ui, 26., entries.len(), |ui, range| {
                            for r in &entries[range] {
                                let current = !r.remote && r.name == b.current;
                                let text = if current {
                                    format!("Current  ·  {}", r.name)
                                } else {
                                    r.name.clone()
                                };
                                if ui
                                    .add(
                                        egui::Button::new(text)
                                            .frame(false)
                                            .selected(b.selected == r.full)
                                            .min_size(egui::vec2(ui.available_width(), 26.))
                                            .truncate(),
                                    )
                                    .on_hover_text(format!("{}\n{}", r.name, r.subject))
                                    .clicked()
                                {
                                    b.selected = r.full.clone();
                                    b.comparison = None;
                                    b.create = false;
                                    b.strategy = 0;
                                }
                            }
                        });
                },
            );
            ui.separator();
            let w = ui.available_width();
            ui.allocate_ui_with_layout(
                egui::vec2(w, h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(w);
                    let branch = b.refs.iter().find(|r| r.full == b.selected);
                    if b.create {
                        ui.heading("Create and switch");
                        ui.weak(format!(
                            "Starting from {}",
                            branch.map_or(&b.current, |r| &r.name)
                        ));
                        ui.add(TextEdit::singleline(&mut b.name).hint_text("feature/name"));
                        ui.horizontal_wrapped(|ui| {
                            if interface::primary(ui, "Review creation").clicked() {
                                match create(&p, &b.name, branch) {
                                    Ok(args) => {
                                        job = Some(args);
                                        b.create = false
                                    }
                                    Err(e) => self.error = e,
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                b.create = false;
                            }
                        });
                        return;
                    }
                    let Some(r) = branch else {
                        interface::state_panel(ui,&format!("Compare with {}",b.current),"Choose a branch to preview incoming commits and file changes before switching or merging.");
                        return;
                    };
                    ui.heading(&r.name);
                    ui.label(&r.subject);
                    if !r.upstream.is_empty() {
                        ui.weak(format!("Tracking {}", r.upstream));
                    }
                    let current = !r.remote && r.name == b.current;
                    ui.horizontal_wrapped(|ui| {
                        if !current
                            && interface::primary(
                                ui,
                                if r.remote {
                                    "Track and switch"
                                } else {
                                    "Switch branch"
                                },
                            )
                            .clicked()
                        {
                            job = Some(switch(r));
                        }
                        if !current && ui.button("Branch from here").clicked() {
                            b.create = true;
                            b.name.clear();
                        }
                        if ui.small_button("Copy name").clicked() {
                            ui.ctx().copy_text(r.name.clone());
                        }
                    });
                    if current {
                        ui.separator();
                        ui.strong("Current branch");
                        ui.monospace(format!("Latest commit  {}", &r.oid[..8]));
                        if r.upstream.is_empty() {
                            ui.label("No upstream configured. Use Publish branch under More Git actions to set one.");
                        }
                        ui.weak("Select another branch to compare commits and changed files.");
                        return;
                    }
                    ui.separator();
                    let c = match b.comparison.get_or_insert_with(|| compare(&p, &r.oid)) {
                        Ok(c) => c,
                        Err(e) => {
                            ui.weak(e.as_str());
                            return;
                        }
                    };
                    ui.strong(format!("Merge {} into {}", r.name, b.current));
                    ui.weak(format!(
                        "{} incoming · {} only on {}",
                        c.ahead, c.behind, b.current
                    ));
                    if c.ahead == 0 {
                        ui.label("Already included in the current branch.");
                        return;
                    }
                    ui.horizontal_wrapped(|ui| {
                        let modes = [
                            "Merge",
                            "Fast-forward only",
                            "Create merge commit",
                            "Squash",
                        ];
                        egui::ComboBox::from_id_salt("strategy")
                            .selected_text(modes[b.strategy])
                            .show_ui(ui, |ui| {
                                for (i, label) in modes.iter().enumerate() {
                                    ui.selectable_value(&mut b.strategy, i, *label);
                                }
                            });
                        if ui
                            .add_enabled(
                                !c.dirty && !(c.behind > 0 && b.strategy == 1),
                                egui::Button::new("Review merge"),
                            )
                            .clicked()
                        {
                            if compare(&p, &r.oid).as_ref().is_ok_and(|fresh| fresh == c)
                                && output(&p, &["rev-parse", &r.full]).as_ref() == Ok(&r.oid)
                                && output(&p, &["symbolic-ref", "--short", "HEAD"]).as_ref()
                                    == Ok(&b.current)
                            {
                                job = Some(merge(r, b.strategy));
                            } else {
                                self.error =
                                    "Branch changed or HEAD detached. Refresh before merging."
                                        .into();
                            }
                        }
                    });
                    if c.dirty {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "Commit or stash changes before merging.",
                        );
                    } else if b.strategy == 1 && c.behind > 0 {
                        ui.weak("Branches have diverged. Fast-forward is unavailable.");
                    } else if b.strategy == 3 {
                        ui.weak("Stages combined changes for a new commit.");
                    }
                    ScrollArea::both()
                        .id_salt("compare-branch")
                        .max_height((h - 225.).max(105.))
                        .show(ui, |ui| {
                            ui.monospace(&c.log);
                            ui.separator();
                            ui.monospace(&c.stat);
                        });
                },
            );
        });
        if let Some(args) = job {
            self.branch_job(p, args);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repository_tabs_explain_empty_and_filtered_results() {
        let root = std::env::temp_dir().join(format!("ilmek-view-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        output(&root, &["init", "-b", "main"]).unwrap();
        let render = |app: &mut Dashboard, width: f32| {
            let ctx = egui::Context::default();
            ctx.set_visuals(if width < 600. {
                egui::Visuals::light()
            } else {
                egui::Visuals::dark()
            });
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 740.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
            });
            let labels = frame
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.pos.x + t.galley.size().x <= width + 1. => {
                        Some(t.galley.text())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(
                    "
",
                );
            if width < 925. {
                assert!(
                    labels.contains(&format!("{}  ▾", app.desk.page)),
                    "{labels}"
                );
            } else {
                for tab in ["Changes", "History", "Branches", "Sync"] {
                    assert!(labels.contains(tab), "{labels}");
                }
            }
            labels
        };
        let mut app = Dashboard::default();
        app.desk.paths.push(root.clone());
        app.desk.page = "Branches".into();
        for width in [470., 1024.] {
            assert!(render(&mut app, width).contains("No local branches yet"));
            app.desk.branches.remote = true;
            assert!(render(&mut app, width).contains("No remote branches"));
            app.desk.branches.remote = false;
        }
        output(
            &root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "commit",
                "--no-gpg-sign",
                "--allow-empty",
                "-m",
                "First commit",
            ],
        )
        .unwrap();
        app.pane.tab.clear();
        for width in [470., 1024.] {
            app.desk.page = "Branches".into();
            assert!(render(&mut app, width).contains("First commit"));
            app.desk.branches.filter = "missing".into();
            assert!(render(&mut app, width).contains("No matching branches"));
            app.desk.branches.filter.clear();
            app.desk.page = "History".into();
            app.extra.source = root.clone();
            app.extra.graph_filtered = false;
            assert!(render(&mut app, width).contains("No commits yet"));
            app.extra.graph_filtered = true;
            assert!(render(&mut app, width).contains("No matching commits"));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn branch_lifecycle_and_remote_tracking() {
        let root = std::env::temp_dir().join(format!("gd-branches-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let run = |a: &[&str]| output(&root, a).unwrap();
        run(&["init", "-b", "main"]);
        run(&["config", "user.name", "Tester"]);
        run(&["config", "user.email", "test@example.com"]);
        run(&["config", "commit.gpgsign", "false"]);
        run(&["commit", "--allow-empty", "-m", "Base"]);
        assert!(create(&root, "--force", None).is_err());
        desk::execute_step(&root, &create(&root, "feature/test", None).unwrap()).unwrap();
        fs::write(root.join("sample"), "demo").unwrap();
        run(&["add", "sample"]);
        run(&["commit", "-m", "Feature"]);
        let branches = list(&root).unwrap();
        let main = branches.iter().find(|b| b.name == "main").unwrap();
        let feature = branches.iter().find(|b| b.name == "feature/test").unwrap();
        desk::execute_step(&root, &switch(main)).unwrap();
        let c = compare(&root, &feature.oid).unwrap();
        assert_eq!((c.ahead, c.behind, c.dirty), (1, 0, false));
        assert!(c.stat.contains("sample"));
        desk::execute_step(&root, &merge(feature, 1)).unwrap();
        assert_eq!(run(&["rev-parse", "HEAD"]), feature.oid);
        run(&["init", "--bare", ".git/upstream.git"]);
        run(&["remote", "add", "origin", ".git/upstream.git"]);
        desk::execute_step(&root, &create(&root, "next", None).unwrap()).unwrap();
        let publish = ["git", "push", "-u", "origin", "HEAD"].map(String::from);
        desk::execute_step(&root, &publish).unwrap();
        assert_eq!(run(&["rev-parse", "@{upstream}"]), feature.oid);
        desk::execute_step(&root, &switch(main)).unwrap();
        run(&["branch", "-d", "next"]);
        run(&["branch", "-rd", "origin/next"]);
        desk::execute_step(&root, &["git".into(), "fetch".into()]).unwrap();
        let remote = list(&root).unwrap().into_iter().find(|b| b.remote).unwrap();
        desk::execute_step(&root, &switch(&remote)).unwrap();
        assert_eq!(run(&["branch", "--show-current"]), "next");
        assert_eq!(run(&["rev-parse", "@{upstream}"]), feature.oid);
        fs::remove_dir_all(root).unwrap();
    }
}
