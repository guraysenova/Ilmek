use super::*;
use egui::{Align, Button, Layout, ScrollArea, TextEdit, Ui};
#[derive(Default)]
pub struct Pane {
    pub summary: review::summary::Summary,
    pub gallery: review::gallery::Gallery,
    pub tab: String,
    pub items: Vec<String>,
    load_error: Option<String>,
    pub query: String,
    pub file: String,
    pub staged: bool,
    pub text: Option<review::HistoryLoad<review::Preview>>,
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
        Some(b'T') => "Type changed",
        _ => "Edited",
    }
}
fn sources(file: &str, status: u8, staged: bool, new: bool, conflict: bool) -> [review::Source; 2] {
    use review::Source::*;
    let before = if conflict {
        Blob(format!(":2:{file}"))
    } else if new || status == b'A' {
        Absent
    } else if staged {
        Blob(format!("HEAD:{file}"))
    } else {
        Blob(format!(":0:{file}"))
    };
    let after = if status == b'D' {
        Absent
    } else if staged {
        Blob(format!(":0:{file}"))
    } else {
        Disk(file.to_owned())
    };
    [before, after]
}
pub(crate) fn patch(p: &Path, file: &str, staged: bool, new: bool) -> Result<String, String> {
    preview_patch(p, file, staged, new, &|| false)
}
fn preview_patch(
    p: &Path,
    file: &str,
    staged: bool,
    new: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<String, String> {
    if new {
        let path = review::Source::checked_path(p, file)?;
        if path.is_symlink() || !path.is_file() {
            return Ok("No regular file to preview.".into());
        }
        if path.metadata().map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
            return Ok("Large file · no inline diff.".into());
        }
    }
    let mut cmd = review::preview_git(p);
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
    let o = review::collect_patch(&mut cmd, cancelled)?;
    if !(o.status.success() || new && o.status.code() == Some(1)) {
        return Err("Patch unavailable locally.".into());
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}
fn staging(unstage: bool, file: Option<&str>) -> Vec<String> {
    // Path-limited reset restores only the index. Git uses the empty tree
    // on an unborn branch, avoiding a synchronous HEAD probe in the UI.
    let mut args = if unstage {
        vec!["git", "reset", "-q"]
    } else {
        vec!["git", "add", "-A"]
    };
    args.extend(["--", file.unwrap_or(".")]);
    args.into_iter().map(String::from).collect()
}
fn pull_command() -> Vec<String> {
    std::iter::once("git")
        .chain(PULL_ARGS)
        .map(String::from)
        .collect()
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
pub(crate) enum FileReview {
    Applied(String),
    Conflict(Box<desk::Conflict>),
    Draft(String),
}
pub(crate) enum FileWork {
    Apply(Box<review::Preview>, String, bool, review::LineAction),
    Resolve(String),
    Draft,
}
impl FileWork {
    fn run(self, p: &Path) -> Result<FileReview, String> {
        checkout(p)?;
        match self {
            Self::Apply(view, file, new, action) => {
                view.apply(p, &file, new, action)?;
                Ok(FileReview::Applied(format!("{action:?} · {file}")))
            }
            Self::Resolve(file) => {
                desk::load_conflict(p, &file).map(|c| FileReview::Conflict(Box::new(c)))
            }
            Self::Draft => {
                let mut cmd = review::preview_git(p);
                cmd.args([
                    "diff",
                    "--cached",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                ]);
                let out = review::collect_patch(&mut cmd, &|| false)?;
                if !out.status.success() {
                    return Err("Could not read the staged patch.".into());
                }
                Ok(FileReview::Draft(
                    String::from_utf8_lossy(&out.stdout)
                        .chars()
                        .take(24000)
                        .collect(),
                ))
            }
        }
    }
}
impl Dashboard {
    pub(crate) fn file_work(&mut self, path: PathBuf, work: FileWork) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        self.error.clear();
        self.status = match &work {
            FileWork::Apply(..) => "Applying selected lines…",
            FileWork::Resolve(_) => "Loading conflict…",
            FileWork::Draft => "Reading staged changes…",
        }
        .into();
        self.rx = Some(rx);
        thread::spawn(move || {
            tools::pool(
                vec![(path, work)],
                1,
                |(p, _)| p.clone(),
                |(p, work)| {
                    let refresh = matches!(&work, FileWork::Apply(..));
                    let result = work.run(&p);
                    if refresh {
                        let _ = tx.send(Event::Status(p.clone(), inspect(&p, false)));
                        let _ = tx.send(Event::Files(p.clone(), desk::changes(&p)));
                    }
                    let _ = tx.send(Event::FileReview(p, result));
                },
            )
        });
    }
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
        self.pane.summary = Default::default();
        self.pane.file.clear();
        self.pane.extra = false;
    }
    pub fn sync_buttons(&mut self, ui: &mut Ui, path: &Path) {
        let locked = self.show_conflict_tab();
        let pull = ui
            .add_enabled(!locked, Button::new("Pull"))
            .on_hover_text("Fast-forward from upstream without rebasing or stashing")
            .clicked();
        let push = ui
            .add_enabled(!locked, Button::new("Push"))
            .on_hover_text("Push existing commits only")
            .clicked();
        if ui
            .button("Reload")
            .on_hover_text("Refresh local changes without fetching")
            .clicked()
        {
            self.pane.summary = Default::default();
            let (tx, rx) = channel();
            let p = path.to_owned();
            self.rx = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(Event::Status(p.clone(), inspect(&p, false)));
                let _ = tx.send(Event::Files(p.clone(), desk::changes(&p)));
            });
            return;
        }
        let command = if pull {
            pull_command()
        } else if push {
            vec!["git".into(), "push".into()]
        } else {
            return;
        };
        self.error.clear();
        self.desk.pending = vec![(path.to_owned(), vec![command])];
        self.run_jobs();
    }
    pub fn split_changes(&mut self, ui: &mut Ui) {
        let p = self.desk.paths[0].clone();
        if self.desk.files.is_empty() {
            self.pane.file.clear();
            self.pane.text = None;
            match self.details.get(&p) {
                Some(Ok(info)) if info.changed == 0 => {
                    let detail = match info.counts {
                        Some((0,0)) => "Your branch matches its last fetched upstream. Open History to review commits.",
                        Some((0,_)) => "Incoming commits are available. Pull to fast-forward this branch.",
                        Some((_,0)) => "You have local commits ready to push. Review them in History.",
                        Some(_) => "Your branch and its upstream have diverged. Open Sync to review both sides.",
                        None if info.upstream.is_none() => "No upstream is configured. Make your first change or open Branches to publish this branch.",
                        None => "Open History to review commits or edit a file and reload to see changes.",
                    };
                    interface::state_panel(ui, "Working tree clean", detail);
                }
                Some(Err(error)) => interface::state_panel(ui, "Status unavailable", error),
                _ => interface::state_panel(
                    ui,
                    "No changed files to display",
                    "Reload to check the working tree, or open History to review commits.",
                ),
            }
            return;
        }
        let mut job = None;
        let mut resolve = None;
        let mut line_action = None;
        let mut draft = false;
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
        // The workbench header can wrap. Leave one row for the actions toggle
        // below the split, and let the page scroll on very short windows.
        let spacing = ui.spacing();
        let footer = spacing
            .interact_size
            .y
            .max(ui.text_style_height(&egui::TextStyle::Button) + 2. * spacing.button_padding.y);
        let h = (ui.available_height() - footer - spacing.item_spacing.y).max(370.);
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
                review::chrome::configure(ui);
                let controls_top = ui.cursor().top();
                ui.add(
                    TextEdit::singleline(&mut self.nav.file_filter)
                        .desired_width(f32::INFINITY)
                        .hint_text("Find changed files"),
                );
                ui.horizontal_wrapped(|ui| {
                    pane.summary.toggle(ui);
                    pane.gallery.toggle(ui, &p);
                });
                pane.summary.show(ui, &p, || {
                    let mut items = Vec::new();
                    for (code, file) in &self.desk.files {
                        for staged in [false, true] {
                            if includes(code, staged) {
                                items.push(sources(
                                    file,
                                    code.as_bytes()[usize::from(!staged)],
                                    staged,
                                    code == "??",
                                    conflicted(code),
                                ))
                            }
                        }
                    }
                    items
                });
                if pane.gallery.enabled() {
                    let query = self.nav.file_filter.to_lowercase();
                    let mut entries = Vec::new();
                    for (i, (code, file)) in self.desk.files.iter().enumerate() {
                        if !file.to_lowercase().contains(&query) {
                            continue;
                        }
                        for group in [false, true] {
                            if !includes(code, group) {
                                continue;
                            }
                            let deleted = change_label(code, group) == "Deleted";
                            use review::Source::*;
                            let src = match (group, deleted) {
                                (true, true) => Blob(format!("HEAD:{file}")),
                                (false, false) => Disk(file.clone()),
                                _ => Blob(format!(":0:{file}")),
                            };
                            if review::gallery::picture(&src) {
                                entries.push((
                                    i * 2 + usize::from(group),
                                    format!(
                                        "{} · {} · {file}",
                                        if group { "Staged" } else { "Working" },
                                        change_label(code, group)
                                    ),
                                    src,
                                ))
                            }
                        }
                    }
                    let mut action = None;
                    let selected = pane.gallery.interactive(ui, entries, 105., |ui, key| {
                        let (code, file) = &self.desk.files[key / 2];
                        let group = key % 2 == 1;
                        let caption = if conflicted(code) {
                            "Resolve"
                        } else if group {
                            "Unstage"
                        } else {
                            "Stage"
                        };
                        if ui.button(caption).on_hover_text(file).clicked() {
                            if conflicted(code) {
                                resolve = Some(file.clone());
                            } else {
                                job = Some(vec![staging(group, Some(file))]);
                                action = Some(key ^ 1);
                            }
                            ui.close_menu();
                        }
                    });
                    if let Some(key) = action.or(selected) {
                        pane.file = self.desk.files[key / 2].1.clone();
                        pane.staged = key % 2 == 1;
                        pane.text = None;
                    }
                }
                ScrollArea::vertical()
                    .id_salt("index")
                    .auto_shrink([false, false])
                    .max_height((h - (ui.cursor().top() - controls_top) - 215.).max(112.))
                    .show(ui, |ui| {
                        for (group, n) in [(false, working), (true, staged)] {
                            if n == 0 {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                ui.strong(format!(
                                    "{}  {n}",
                                    if group { "Staged" } else { "Changes" }
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled(
                                            !locked,
                                            Button::new(if group {
                                                "Unstage all"
                                            } else {
                                                "Stage all"
                                            }),
                                        )
                                        .on_hover_text(
                                            "Applies to every file including filtered rows",
                                        )
                                        .clicked()
                                    {
                                        job = Some(vec![staging(group, None)])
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
                                        .inner_margin(6)
                                        .corner_radius(7.)
                                        .stroke(if selected {
                                            egui::Stroke::new(1.5_f32, green)
                                        } else {
                                            ui.visuals().widgets.noninteractive.bg_stroke
                                        })
                                        .fill(if selected {
                                            ui.visuals().selection.bg_fill
                                        } else {
                                            fill
                                        })
                                        .show(ui, |ui| {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(ui.available_width(), 36.),
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    let caption = change_label(code, group);
                                                    let action = if conflicted(code) {
                                                        "Resolve"
                                                    } else if group {
                                                        "Unstage"
                                                    } else {
                                                        "Stage"
                                                    };
                                                    let clicked = ui.button(action).clicked();
                                                    let width = ui.available_width();
                                                    let area = ui
                                                        .allocate_ui_with_layout(
                                                            egui::vec2(width, 34.),
                                                            Layout::top_down(Align::Min),
                                                            |ui| {
                                                                ui.set_width(width);
                                                                let name = file
                                                                    .rsplit('/')
                                                                    .next()
                                                                    .unwrap_or(file);
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        RichText::new(name)
                                                                            .strong(),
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
                                                                            ui.visuals()
                                                                                .text_color()
                                                                        }),
                                                                    )
                                                                    .truncate(),
                                                                );
                                                            },
                                                        )
                                                        .response
                                                        .rect;
                                                    if ui
                                                        .interact(
                                                            area,
                                                            ui.id().with("choose"),
                                                            egui::Sense::click(),
                                                        )
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text(file)
                                                        .clicked()
                                                    {
                                                        pane.file = file.clone();
                                                        pane.staged = group;
                                                        pane.text = None
                                                    }
                                                    if clicked {
                                                        if conflicted(code) {
                                                            resolve = Some(file.clone())
                                                        } else {
                                                            job = Some(vec![staging(
                                                                group,
                                                                Some(file),
                                                            )]);
                                                            pane.file = file.clone();
                                                            pane.staged = !group
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                });
                            }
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
                        draft = true;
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
                    review::chrome::configure(ui);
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
                    let path = p.clone();
                    let selected = pane.file.clone();
                    let staged = pane.staged;
                    let status = self
                        .desk
                        .files
                        .iter()
                        .find(|(_, f)| f == &selected)
                        .map(|(c, _)| c.as_bytes()[usize::from(!staged)])
                        .unwrap_or_default();
                    let Some(view) = pane.text.get_or_insert_with(Default::default).request(
                        ui,
                        false,
                        move |cancelled| {
                            let file = &selected;
                            Ok(review::Preview::new(
                                preview_patch(&path, file, staged, new, cancelled)
                                    .unwrap_or_else(|e| e),
                                new,
                                sources(file, status, staged, new, conflict),
                            ))
                        },
                    ) else {
                        return;
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::Label::new(RichText::new(&pane.file).strong().size(16.))
                                .truncate(),
                        )
                        .on_hover_text(&pane.file);
                        if self.settings.prefs.ai.enabled && ui.button("AI review").clicked() {
                            self.assistant.prepare(&p, false, view.text.clone());
                        }
                        if !pane.staged
                            && !new
                            && !locked
                            && view.text.contains("@@ ")
                            && ui.button("Stage hunks").clicked()
                        {
                            self.desk.diff = Some(desk::parse_diff(pane.file.clone(), &view.text))
                        }
                    });
                    if let Some(action) = view.actions(ui, pane.staged, locked, pane.mode) {
                        line_action = Some((new, action));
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
        if let Some((new, action)) = line_action {
            if self.rx.is_some() {
                return;
            }
            let file = pane.file.clone();
            if let Some(review::HistoryLoad::Ready(Ok(view))) = pane.text.take() {
                self.file_work(p, FileWork::Apply(Box::new(view), file, new, action));
            }
            return;
        }
        if let Some(file) = resolve {
            self.file_work(p, FileWork::Resolve(file));
            return;
        }
        if draft {
            self.file_work(p, FileWork::Draft);
            return;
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
        let links = if matches!(page.as_str(), "GitHub browser" | "Accounts") {
            vec![
                ("GitHub browser", "Browse & clone"),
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
            "GitHub browser" => {
                "Open a local copy, manage its categories or clone a repository into the folder below."
            }
            "Clone / Init" => {
                "Choose how to start, then check the destination before confirming."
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
            ui.heading(if page == "Advanced" {
                "Worktrees & tools"
            } else {
                page
            });
            ui.weak(help);
            if ui.small_button("Reload").clicked() {
                self.pane.tab.clear()
            }
        });
        if self.pane.tab != page {
            self.pane.tab = page.into();
            self.pane.query.clear();
            self.pane.load_error = None;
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
                    self.pane.load_error = Some(e);
                    vec![]
                }
            };
        }
        if let Some(error) = &self.pane.load_error {
            interface::state_panel(
                ui,
                &format!("Could not load {}", page.to_lowercase()),
                error,
            );
            return;
        }
        if self.pane.items.len() > 5 {
            ui.add(
                TextEdit::singleline(&mut self.pane.query)
                    .hint_text(format!("Filter {}", page.to_lowercase())),
            );
        }
        if self.pane.items.is_empty() {
            let (title, detail) = match page {
                "Tags" => (
                    "No tags yet",
                    "Choose Create tag below to mark a release or another commit.",
                ),
                "Stashes" => (
                    "No saved changes",
                    "Use Stash changes below to set your edits aside temporarily.",
                ),
                "Remotes" => (
                    "No remotes configured",
                    "Choose Add remote below to connect this repository to a server.",
                ),
                "Recovery" => (
                    "No recent branch movements",
                    "Commits and branch switches will appear here.",
                ),
                _ => ("No entries found", "Reload to check this repository again."),
            };
            interface::state_panel(ui, title, detail);
            return;
        }
        let query = self.pane.query.to_lowercase();
        if !self
            .pane
            .items
            .iter()
            .any(|item| item.to_lowercase().contains(&query))
        {
            interface::state_panel(
                ui,
                "No matching entries",
                "Clear the search to see the complete list.",
            );
            if ui.button("Clear search").clicked() {
                self.pane.query.clear();
            }
            return;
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
                    .filter(|s| s.to_lowercase().contains(&query))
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
    fn changes_fills_workbench_and_keeps_actions_visible() {
        for (width, height, inset, theme) in [
            (740., 760., 70., egui::Visuals::light()),
            (1440., 900., 44., egui::Visuals::dark()),
            (1600., 1700., 90., egui::Visuals::light()),
        ] {
            let ctx = egui::Context::default();
            ctx.set_visuals(theme);
            let mut app = Dashboard::default();
            app.desk.page = "Changes".into();
            app.desk.paths.push("/sample/project".into());
            app.desk.files = vec![(" M".into(), "sample.txt".into())];
            app.pane.file = "sample.txt".into();
            app.pane.text = Some(review::HistoryLoad::Ready(Ok(review::Preview::new(
                "sample".into(),
                false,
                [review::Source::Absent, review::Source::Absent],
            ))));
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, height),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(inset);
                        app.desk_ui(ui);
                    });
                },
            );
            let footer = frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == "More Git actions & workflows" => {
                        Some(t.pos.y + t.galley.size().y)
                    }
                    _ => None,
                })
                .expect("visible actions toggle");
            assert!(
                (0.0..32.).contains(&(height - footer)),
                "{width} × {height}, footer at {footer}"
            );
        }
    }

    #[test]
    fn staged_rows_keep_actions_aligned() {
        for (width, theme) in [
            (550., egui::Visuals::light()),
            (1800., egui::Visuals::dark()),
        ] {
            let ctx = egui::Context::default();
            interface::configure_fonts(&ctx);
            ctx.set_visuals(theme);
            let mut app = Dashboard::default();
            app.desk.paths.push("/sample/project".into());
            app.desk.files = (0..19)
                .map(|i| {
                    (
                        "M ".into(),
                        format!("src/very-long-directory-name/file-{i}.rs"),
                    )
                })
                .collect();
            app.pane.file = app.desk.files[0].1.clone();
            app.pane.staged = true;
            app.pane.text = Some(review::HistoryLoad::Ready(Ok(review::Preview::new(
                "@@ -1 +1 @@\n-old\n+new".into(),
                false,
                [review::Source::Absent, review::Source::Absent],
            ))));
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 1550.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.split_changes(ui));
                },
            );
            let positions: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Unstage" => Some(t.pos.x),
                    _ => None,
                })
                .collect();
            assert!(positions.len() > 10, "{positions:?}");
            assert!(
                positions.iter().all(|x| (x - positions[0]).abs() < 1.),
                "{positions:?}"
            );
        }
    }

    #[test]
    fn more_pages_offer_relevant_actions_without_empty_lists() {
        let mut app = Dashboard::default();
        app.desk.paths.push("/sample/project".into());
        for (page, empty, action) in [
            ("Stashes", "No saved changes", "Stash changes"),
            ("Tags", "No tags yet", "Create tag"),
            ("Remotes", "No remotes configured", "Add remote"),
            (
                "Recovery",
                "No recent branch movements",
                "More actions & workflows",
            ),
        ] {
            app.desk.page = page.into();
            app.pane.tab = page.into();
            for (width, theme) in [
                (470., egui::Visuals::light()),
                (1024., egui::Visuals::dark()),
            ] {
                let ctx = egui::Context::default();
                ctx.set_visuals(theme);
                let frame = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 720.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
                    },
                );
                let labels: Vec<_> = frame
                    .shapes
                    .iter()
                    .filter_map(|s| {
                        if let egui::Shape::Text(t) = &s.shape {
                            Some(t.galley.text())
                        } else {
                            None
                        }
                    })
                    .collect();
                assert!(
                    labels.contains(&empty) && labels.contains(&action),
                    "{labels:?}"
                );
                assert!(!labels.contains(&"All actions"));
            }
        }
    }

    #[test]
    fn clean_repository_keeps_sync_controls_visible() {
        for (width, theme) in [
            (470., egui::Visuals::light()),
            (1024., egui::Visuals::dark()),
        ] {
            let ctx = egui::Context::default();
            ctx.set_visuals(theme);
            let mut app = Dashboard::default();
            let path = PathBuf::from("/sample/project");
            app.desk.paths.push(path.clone());
            app.desk.page = "Changes".into();
            app.details.insert(
                path,
                Ok(RepoStatus {
                    branch: "main".into(),
                    ..Default::default()
                }),
            );
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
            });
            let labels: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t)
                        if t.pos.x + t.galley.size().x <= width && t.pos.y < 600. =>
                    {
                        Some(t.galley.text())
                    }
                    _ => None,
                })
                .collect();
            for label in ["Pull", "Push", "Reload", "Working tree clean"] {
                assert!(labels.contains(&label), "{width}: {labels:?}");
            }
            assert!(!labels.contains(&"Commit staged"));
        }
    }

    #[test]
    fn partial_stage_push_and_fast_forward_pull() {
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
        run(staging(false, Some(file)));
        run(staging(true, Some(file)));
        assert_eq!(desk::changes(&p)[0].0, "??");
        run(staging(false, None));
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
        run(staging(false, Some(file)));
        run(staging(true, None));
        assert_eq!(desk::changes(&p)[0].0, " M");
        output(&root, &["clone", "remote.git", "writer"]).unwrap();
        let writer = root.join("writer");
        let advance = || {
            output(
                &writer,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.org",
                    "commit",
                    "--no-gpg-sign",
                    "--allow-empty",
                    "-m",
                    "remote",
                ],
            )
            .unwrap();
            output(&writer, &["push"]).unwrap();
        };
        advance();
        run(pull_command());
        assert_eq!(
            output(&p, &["rev-parse", "HEAD"]).unwrap(),
            output(&writer, &["rev-parse", "HEAD"]).unwrap()
        );
        assert_eq!(fs::read_to_string(p.join(file)).unwrap(), "two\n");
        output(&p, &["commit", "--allow-empty", "-m", "local"]).unwrap();
        let local = output(&p, &["rev-parse", "HEAD"]).unwrap();
        advance();
        assert!(desk::execute_step(&p, &pull_command()).is_err());
        assert_eq!(output(&p, &["rev-parse", "HEAD"]).unwrap(), local);
        fs::remove_dir_all(root).unwrap()
    }
    #[test]
    fn cancelled_patch_and_unsafe_untracked_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(
            preview_patch(root, "example", false, false, &|| true).unwrap_err(),
            "Cancelled"
        );
        assert!(patch(root, "../outside", false, true).is_err());
        assert!(patch(root, ".git/config", false, true).is_err());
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
