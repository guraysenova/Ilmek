use super::*;
mod overview;
mod workbench;
pub(crate) use overview::Overview;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
type Args = Vec<String>;
type Jobs = Vec<(PathBuf, Vec<Args>)>;
const MENU: &str = include_str!("actions.txt");
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub shortcuts: BTreeMap<String, shortcuts::Binding>,
    pub providers: providers::Profiles,
    pub ai: assistant::Config,
    pub options: studio::Options,
    pub tabs: Vec<PathBuf>,
    pub roots: BTreeSet<PathBuf>,
    pub clone_destinations: BTreeMap<String, PathBuf>,
    pub favorites: BTreeSet<PathBuf>,
    pub light: bool,
    pub theme: String,
    pub themes: BTreeMap<String, themes::Palette>,
    pub unified_diff: bool,
    pub preview_pixel_perfect: bool,
    pub preview_wireframe: bool,
    pub preview_independent: bool,
    pub preview_grid: bool,
    pub preview_reduced_motion: bool,
    pub preview_options: review::Options,
    pub preview_perspective: bool,
    pub log: Vec<String>,
    pub filter: String,
    pub query: String,
    pub sort: bool,
    pub recipes: BTreeMap<String, Vec<String>>,
    pub notes: BTreeMap<PathBuf, String>,
    pub excluded: String,
    pub minutes: u32,
    pub workers: usize,
    pub focus_scan: bool,
    pub fetch: bool,
    pub auto_pull: BTreeSet<PathBuf>,
    pub notify: bool,
}
#[derive(Default)]
pub struct Desk {
    pub branches: branches::Branches,
    pub(crate) overview: Option<Overview>,
    pub diff: Option<Diff>,
    pub remote: BTreeMap<String, bool>,
    pub browser: library::Browser,
    snapshots: BTreeMap<PathBuf, String>,
    pub paths: Vec<PathBuf>,
    pub page: String,
    pub action: String,
    pub values: BTreeMap<String, String>,
    pub pending: Jobs,
    pub stopped: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub discover: bool,

    initialize: bool,
    url: String,
    name: String,
    branch: String,
    shallow: bool,
    recursive: bool,
    pub search: String,
    workflow: Vec<String>,
    recipe: String,
    pub conflict: Option<Conflict>,
    pub files: Vec<(String, String)>,
    pub report: String,
}
pub struct Conflict {
    path: PathBuf,
    original: String,
    edited: String,
    ours: String,
    theirs: String,
    base: String,
}
fn entry(line: &str) -> (&str, &str, &str) {
    let mut parts = line.splitn(3, '|');
    (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
    )
}
pub fn fields(template: &str) -> Vec<&str> {
    let mut result = vec![];
    for part in template.split('{').skip(1) {
        if let Some((k, _)) = part.split_once('}') {
            if k != "u" && !result.contains(&k) {
                result.push(k)
            }
        }
    }
    result
}
pub fn expand(s: &str, p: &Path, info: Option<&RepoStatus>) -> String {
    s.replace(
        "{repo}",
        &p.file_name().unwrap_or_default().to_string_lossy(),
    )
    .replace("{branch}", info.map_or("", |i| &i.branch))
    .replace(
        "{changed_files}",
        &info.map_or(0, |i| i.changed).to_string(),
    )
}
pub fn compile(
    t: &str,
    values: &BTreeMap<String, String>,
    p: &Path,
    info: Option<&RepoStatus>,
) -> Result<Vec<Args>, String> {
    if !safe_steps(t) {
        return Err("Unsupported workflow step".into());
    }
    let mut steps = vec![];
    for step in t.split(" ; ") {
        let mut args = vec![];
        for word in step.split_whitespace() {
            let mut value = word.to_string();
            for key in fields(word) {
                let input = values.get(key).map(String::as_str).unwrap_or("").trim();
                if key != "Message" && input.is_empty() {
                    return Err(format!("Enter {key}"));
                }
                if key == "URL"
                    && (input.starts_with("https://") && input.contains('@')
                        || !input.starts_with("https://")
                            && !input.starts_with("git@")
                            && !input.starts_with("ssh://"))
                {
                    return Err("Use HTTPS without credentials or SSH".into());
                }
                if !matches!(key, "Title" | "Message")
                    && (input.starts_with('-') || input.contains(['\n', '\r']))
                {
                    return Err(format!("Invalid {key}"));
                }
                value = value.replace(&format!("{{{key}}}"), &expand(input, p, info));
            }
            if word.starts_with('{')
                && value.starts_with('-')
                && !matches!(word, "{Message}" | "{Title}")
            {
                return Err("Unexpected option".into());
            }
            args.push(value)
        }
        steps.push(args)
    }
    Ok(steps)
}
pub fn clean(s: &str) -> String {
    s.split_inclusive(char::is_whitespace)
        .map(|word| {
            if word.contains("://") && word.contains('@')
                || word.contains("ghp_")
                || word.contains("github_pat_")
                || word.contains("gho_")
            {
                "[redacted] "
            } else {
                word
            }
        })
        .collect()
}
pub fn execute_step(p: &Path, args: &[String]) -> Result<String, String> {
    if args[0] == "dashboard" {
        return tools::rewrite(p, &args[2], &args[3]);
    }
    let mut cmd = if args[0] == "gh" {
        let mut c = tools::github_cli();
        c.current_dir(p).env("GH_PROMPT_DISABLED", "1");
        askpass::configure(&mut c);
        c
    } else {
        let mut c = git(p);
        askpass::configure_git(&mut c);
        c
    };
    let o = cmd
        .env("GIT_EDITOR", "true")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .args(&args[1..])
        .output()
        .map_err(|e| {
            if args[0] == "gh" && e.kind() == std::io::ErrorKind::NotFound {
                "GitHub CLI (gh) not found. Open Hosting → Accounts to install it or choose a saved account, then reload.".to_owned()
            } else {
                format!("{} · {e}", args[0])
            }
        })?;
    askpass::observe(&o.stderr);
    let msg = clean(&format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    ));
    if o.status.success() {
        Ok(msg)
    } else {
        Err(msg)
    }
}
pub fn changes(p: &Path) -> Vec<(String, String)> {
    read_changes(p).unwrap_or_default()
}
fn read_changes(p: &Path) -> Result<Vec<(String, String)>, String> {
    let o = git(p)
        .args(["status", "--porcelain=v1", "-z", "--no-renames", "-uall"])
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).into_owned());
    }
    Ok(o.stdout
        .split(|c| *c == 0)
        .filter_map(|row| {
            let line = std::str::from_utf8(row).ok()?;
            Some((line.get(..2)?.into(), line.get(3..)?.into()))
        })
        .collect())
}
pub fn load_conflict(p: &Path, file: &str) -> Result<Conflict, String> {
    let path = p.join(file);
    if !path
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(p.canonicalize().map_err(|e| e.to_string())?)
        || path.is_symlink()
    {
        return Err("Unsafe file path".into());
    }
    let original = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let stage = |n| output(p, &["show", &format!(":{n}:{file}")]).unwrap_or_default();
    Ok(Conflict {
        path,
        edited: original.clone(),
        original,
        base: stage(1),
        ours: stage(2),
        theirs: stage(3),
    })
}
fn resolve_block(s: &str, choice: usize) -> Option<String> {
    let mut lines = s.split_inclusive('\n').peekable();
    let mut out = String::new();
    while let Some(line) = lines.next() {
        if !line.starts_with("<<<<<<< ") {
            out.push_str(line);
            continue;
        }
        let mut halves = [String::new(), String::new()];
        let mut side = 0;
        for line in lines.by_ref() {
            if line.starts_with("||||||| ") {
                side = 2
            } else if line.trim_end() == "=======" {
                side = 1
            } else if line.starts_with(">>>>>>> ") && side == 1 {
                for (i, h) in halves.iter().enumerate() {
                    if choice == i || choice == 2 {
                        out.push_str(h)
                    }
                }
                out.extend(lines);
                return Some(out);
            } else if side < 2 {
                halves[side].push_str(line)
            }
        }
    }
    None
}
pub fn folder(p: &Path, terminal: bool) {
    #[cfg(target_os = "macos")]
    let mut c = Command::new("open");
    #[cfg(target_os = "macos")]
    if terminal {
        c.args(["-a", "Terminal"]);
    }
    #[cfg(windows)]
    let mut c = Command::new(if terminal { "wt" } else { "explorer" });
    #[cfg(windows)]
    if terminal {
        c.arg("-d");
    }
    #[cfg(target_os = "linux")]
    let mut c = Command::new(if terminal {
        "x-terminal-emulator"
    } else {
        "xdg-open"
    });
    #[cfg(target_os = "linux")]
    if terminal {
        c.arg("--working-directory");
    }
    let _ = c.arg(p).spawn();
}
impl Dashboard {
    pub fn open_desk(&mut self, paths: Vec<PathBuf>, page: &str) {
        self.providers.clear_review();
        if matches!(page, "GitHub browser" | "Clone / Init") {
            self.desk.browser = library::Browser {
                load: page == "GitHub browser",
                category: self.category,
                ..Default::default()
            };
            self.desk.remote.clear();
        }
        self.studio.loaded.clear();
        self.studio.github.clear();
        self.nav.file_filter.clear();
        self.pane.tab.clear();
        if paths.len() == 1 {
            self.init_pane(&paths[0])
        }
        if paths.len() == 1 {
            self.settings.prefs.tabs.retain(|p| p != &paths[0]);
            self.settings.prefs.tabs.push(paths[0].clone());
            if self.settings.prefs.tabs.len() > 8 {
                self.settings.prefs.tabs.remove(0);
            }
            self.persist()
        }
        let d = self.defaults();
        let desk = &mut self.desk;
        desk.diff = None;
        desk.search.clear();
        desk.page = page.into();
        desk.branches = Default::default();
        desk.paths = paths;
        desk.action.clear();
        desk.conflict = None;
        desk.report.clear();
        desk.files.clear();
        desk.values = BTreeMap::from([
            ("Title".into(), d.title),
            ("Message".into(), d.body),
            ("Remote".into(), "origin".into()),
            ("Stash".into(), "stash@{0}".into()),
        ]);
        if desk.paths.len() == 1 && page == "Changes" {
            desk.files = changes(&desk.paths[0])
        }
    }
    pub fn run_jobs(&mut self) {
        let snapshots = std::mem::take(&mut self.desk.snapshots);
        let workers = self.workers();
        let jobs = std::mem::take(&mut self.desk.pending);
        let creating = self.desk.discover;
        let category = self.desk.browser.category;
        let has = |op: &str| {
            jobs.iter()
                .any(|(_, steps)| steps.iter().any(|a| a[0] == "git" && a[1] == op))
        };
        self.completion = match (has("pull"), has("push")) {
            (true, true) => Some(("Sync".into(), jobs.len())),
            (true, false) => Some(("Pull".into(), jobs.len())),
            (false, true) => Some(("Push".into(), jobs.len())),
            _ => None,
        };
        askpass::reset();
        self.results.clear();
        self.desk.report.clear();
        self.status = format!("Running {} jobs", jobs.len());
        let stop = Arc::new(AtomicBool::new(false));
        self.desk.stopped = stop.clone();
        let pause = Arc::new(AtomicBool::new(false));
        self.desk.paused = pause.clone();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            tools::pool(
                jobs,
                workers,
                |(p, _)| p.clone(),
                |(p, steps)| {
                    while pause.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                        thread::sleep(std::time::Duration::from_millis(100))
                    }
                    let target = if creating {
                        p.join(steps[0].last().unwrap())
                    } else {
                        p.clone()
                    };
                    if stop.load(Ordering::Relaxed)
                        || tx.send(Event::Running(target.clone())).is_err()
                    {
                        return;
                    }
                    if let Some(expected) = snapshots.get(&p) {
                        if snapshot(&p).as_ref() != Ok(expected) {
                            let _ = tx.send(Event::Result(
                                p,
                                false,
                                "Repository changed. Review again.".into(),
                            ));
                            return;
                        }
                    }
                    let mut report = String::new();
                    let mut success = true;
                    for args in steps {
                        if matches!(args[1].as_str(), "clone" | "init")
                            && p.join(args.last().unwrap()).exists()
                        {
                            success = false;
                            report.push_str("Destination already exists");
                            break;
                        }
                        if !matches!(args[1].as_str(), "clone" | "init") && !valid(&p) {
                            success = false;
                            report.push_str("Repository unavailable");
                            break;
                        }
                        report.push_str(&format!("{} {}\n", args[0], args[1]));
                        match execute_step(&p, &args) {
                            Ok(msg) => report.push_str(&msg),
                            Err(e) => {
                                report.push_str(&e);
                                success = false;
                                break;
                            }
                        }
                    }
                    if creating && success {
                        if valid(&target) {
                            let _ = tx.send(Event::Created(target.clone(), category));
                        } else {
                            success = false;
                            report.push_str("No Git repository at destination.");
                        }
                    }
                    if !creating && valid(&p) {
                        let _ = tx.send(Event::Status(p.clone(), inspect(&p, false)));
                        let _ = tx.send(Event::Files(p.clone(), changes(&p)));
                    }
                    let _ = tx.send(Event::Result(target, success, report));
                },
            );
        });
    }
    pub fn toolbar(&mut self, ctx: &egui::Context, unlocked: bool) {
        self.navigation(ctx, unlocked)
    }
    pub fn filters(&mut self, ui: &mut egui::Ui, visible: &mut Vec<PathBuf>) {
        self.retain_scope(visible);
        let prefs = &mut self.settings.prefs;
        let mut dirty = false;
        let filter = if prefs.filter.is_empty() {
            "All"
        } else {
            prefs.filter.as_str()
        }
        .to_owned();
        egui::ComboBox::from_id_salt("repo filter")
            .selected_text(format!("Status · {filter}"))
            .show_ui(ui, |ui| {
                for label in [
                    "All",
                    "Favorites",
                    "Modified",
                    "Clean",
                    "Ahead",
                    "Behind",
                    "Diverged",
                    "Conflicts",
                    "No upstream",
                    "Failed",
                ] {
                    let count = visible
                        .iter()
                        .filter(|p| {
                            matches_filter(
                                label,
                                self.details.get(*p).and_then(|r| r.as_ref().ok()),
                                prefs.favorites.contains(*p),
                                self.results.get(*p).is_some_and(|r| !r.0),
                            )
                        })
                        .count();
                    if ui
                        .selectable_label(filter == label, format!("{label}  {count}"))
                        .clicked()
                    {
                        prefs.filter = label.into();
                        dirty = true
                    }
                }
            });
        ui.checkbox(&mut self.nav.selected_only, "Checked only");
        if (!prefs.query.is_empty() || filter != "All" || self.nav.selected_only)
            && ui.small_button("Reset filters").clicked()
        {
            prefs.query.clear();
            prefs.filter.clear();
            self.nav.selected_only = false;
            dirty = true
        }
        if dirty {
            self.persist()
        }
        self.filter_paths(visible);
        let prefs = &self.settings.prefs;
        if !self.editing {
            let l = &prefs.options.layout;
            match l.sort.as_str() {
                "Path" => visible.sort(),
                "Name" => {
                    visible.sort_by_key(|p| p.file_name().unwrap_or_default().to_ascii_lowercase())
                }
                "Branch" => visible.sort_by_key(|p| {
                    self.details
                        .get(p)
                        .and_then(|s| s.as_ref().ok())
                        .map(|i| i.branch.clone())
                }),
                "Changes" | "Ahead" | "Behind" => visible.sort_by_key(|p| {
                    self.details.get(p).and_then(|s| s.as_ref().ok()).map(|i| {
                        match l.sort.as_str() {
                            "Changes" => i.changed,
                            "Ahead" => i.counts.unwrap_or_default().0,
                            _ => i.counts.unwrap_or_default().1,
                        }
                    })
                }),
                _ => {
                    if prefs.sort {
                        visible
                            .sort_by_key(|p| p.file_name().unwrap_or_default().to_ascii_lowercase())
                    }
                }
            }
            if l.reverse {
                visible.reverse()
            }
        }
    }
    pub fn retain_scope(&self, visible: &mut Vec<PathBuf>) {
        if let Some(i) = self.category.filter(|_| !self.editing) {
            visible.retain(|p| self.settings.categories[i].includes(p));
        }
    }
    pub fn filter_paths(&self, visible: &mut Vec<PathBuf>) {
        let prefs = &self.settings.prefs;
        if self.nav.selected_only {
            visible.retain(|p| self.settings.selected.contains(p))
        }
        if !self.editing {
            let query = prefs.query.to_lowercase();
            let terms: Vec<_> = query.split_whitespace().collect();
            visible.retain(|p| {
                let info = self.details.get(p).and_then(|r| r.as_ref().ok());
                matches_filter(
                    &prefs.filter,
                    info,
                    prefs.favorites.contains(p),
                    self.results.get(p).is_some_and(|r| !r.0),
                ) && (terms.is_empty() || {
                    let path = p.to_string_lossy().to_lowercase();
                    let branch = info.map(|i| i.branch.to_lowercase()).unwrap_or_default();
                    terms
                        .iter()
                        .all(|term| path.contains(term) || branch.contains(term))
                })
            });
        }
    }
    fn activity_page(&mut self, ui: &mut egui::Ui) {
        let log = &self.settings.prefs.log;
        if log.is_empty() {
            interface::state_panel(
                ui,
                "No recent operations",
                "Completed repository operations will appear here with their results.",
            );
            return;
        }
        let compact = ui.available_width() < 550.;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.nav.activity_filter)
                    .hint_text("Filter by repository or operation")
                    .desired_width((ui.available_width() - 115.).max(140.)),
            );
            if ui
                .button("Export log")
                .on_hover_text("Save the full log, including filtered entries")
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("ilmek.log")
                    .save_file()
                {
                    if let Err(e) = fs::write(path, log.join("\n")) {
                        self.error = e.to_string();
                    }
                }
            }
        });
        let query = self.nav.activity_filter.trim().to_lowercase();
        let rows: Vec<_> = log
            .iter()
            .rev()
            .filter(|s| s.to_lowercase().contains(&query))
            .map(|s| ActivityEntry::parse(s))
            .collect();
        let passed = rows.iter().filter(|r| r.result == "OK").count();
        let failed = rows.iter().filter(|r| r.result == "Failed").count();
        ui.horizontal_wrapped(|ui| {
            for (value, label, count) in [
                (None, "All", rows.len()),
                (Some(true), "Passed", passed),
                (Some(false), "Failed", failed),
            ] {
                ui.selectable_value(
                    &mut self.nav.activity_result,
                    value,
                    format!("{label}  {count}"),
                );
            }
        });
        let filter = self.nav.activity_result;
        let rows: Vec<_> = rows.into_iter().filter(|r| r.matches(filter)).collect();
        if rows.is_empty() {
            ui.label("No matching operations");
            if ui.button("Clear filters").clicked() {
                self.nav.activity_filter.clear();
                self.nav.activity_result = None;
            }
            return;
        }
        let repository_width = ((ui.available_width() - 145.) * 0.6).max(65.);
        let cell = |ui: &mut egui::Ui, width: f32, label: egui::RichText| {
            ui.allocate_ui_with_layout(
                egui::vec2(width, 24.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(width);
                    ui.add(egui::Label::new(label).truncate())
                },
            )
            .inner
        };
        ui.spacing_mut().item_spacing.y = 4.;
        if !compact {
            ui.horizontal(|ui| {
                cell(ui, 75., egui::RichText::new("Result").weak());
                cell(
                    ui,
                    repository_width,
                    egui::RichText::new("Repository").weak(),
                );
                ui.weak("Operation");
            });
        }
        ui.separator();
        for (index, row) in rows.into_iter().enumerate() {
            ui.push_id((index, row.raw), |ui| {
                ui.horizontal(|ui| {
                    let color = match row.result {
                        "OK" => interface::accent(ui),
                        "Failed" => ui.visuals().error_fg_color,
                        _ => ui.visuals().text_color(),
                    };
                    cell(ui, 75., egui::RichText::new(row.result).color(color));
                    let width = (ui.available_width() - 48.).max(65.);
                    if compact {
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 36.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(width);
                                ui.add(egui::Label::new(row.repository).truncate())
                                    .on_hover_text(row.repository);
                                ui.add(
                                    egui::Label::new(egui::RichText::new(row.operation).weak())
                                        .truncate(),
                                )
                                .on_hover_text(row.operation);
                            },
                        );
                    } else {
                        cell(ui, repository_width, egui::RichText::new(row.repository))
                            .on_hover_text(row.repository);
                        cell(
                            ui,
                            (ui.available_width() - 48.).max(60.),
                            egui::RichText::new(row.operation),
                        )
                        .on_hover_text(row.operation);
                    }
                    ui.menu_button("•••", |ui| {
                        if ui.button("Copy entry").clicked() {
                            ui.ctx().copy_text(row.raw.to_owned());
                            ui.close_menu();
                        }
                        if !row.operation.is_empty() && ui.button("Copy repository path").clicked()
                        {
                            ui.ctx().copy_text(row.repository.to_owned());
                            ui.close_menu();
                        }
                    });
                });
                ui.separator();
            });
        }
    }
    fn settings_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.heading("Settings");
            ui.weak("Preferences save automatically");
        });
        ui.separator();
        let narrow = ui.available_width() < 620.;
        let title = self.desk.page.clone();
        ui.add_enabled_ui(self.rx.is_none(), |ui| {
            let nav = |ui: &mut egui::Ui, this: &mut Dashboard| {
                ui.add(
                    egui::TextEdit::singleline(&mut this.nav.settings_query)
                        .hint_text("Find a setting")
                        .desired_width(ui.available_width()),
                );
                let query = this.nav.settings_query.trim().to_lowercase();
                let mut any = false;
                for &(key, label, help) in SECTIONS {
                    if !matches_setting(key, label, help, &query) {
                        continue;
                    }
                    any = true;
                    let mut button = egui::Button::new(label)
                        .frame(false)
                        .selected(this.desk.page == key);
                    if !narrow {
                        button = button.min_size(egui::vec2(ui.available_width(), 32.));
                    }
                    if ui.add(button).on_hover_text(help).clicked() {
                        this.desk.page = key.into();
                        this.nav.settings_query.clear();
                    }
                }
                if !any {
                    ui.weak("No matching settings");
                }
                if !query.is_empty() && ui.small_button("Clear search").clicked() {
                    this.nav.settings_query.clear();
                }
            };
            if narrow {
                ui.horizontal_wrapped(|ui| nav(ui, self));
                ui.separator();
            }
            let height = ui.available_height().max(200.);
            ui.horizontal_top(|ui| {
                if !narrow {
                    ui.allocate_ui_with_layout(
                        egui::vec2(178., height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(178.);
                            egui::ScrollArea::vertical()
                                .id_salt("settings-nav")
                                .max_height(height)
                                .show(ui, |ui| nav(ui, self));
                        },
                    );
                    ui.separator();
                }
                let w = ui.available_width();
                ui.allocate_ui_with_layout(
                    egui::vec2(w, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(w);
                        egui::ScrollArea::vertical()
                            .id_salt(("preferences", title))
                            .auto_shrink([false, false])
                            .max_height(ui.available_height())
                            .show(ui, |ui| {
                                let Some(&(_, label, help)) =
                                    SECTIONS.iter().find(|(k, _, _)| *k == self.desk.page)
                                else {
                                    return;
                                };
                                ui.heading(label);
                                ui.weak(help);
                                ui.add_space(10.);
                                egui::Frame::group(ui.style())
                                    .fill(ui.visuals().faint_bg_color)
                                    .inner_margin(16)
                                    .corner_radius(10)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing = egui::vec2(9., 10.);
                                        match self.desk.page.as_str() {
                                            "Workspace" => self.workspace(ui),
                                            "Desktop" => self.desktop(ui),
                                            "Updates" => self.update_settings(ui),
                                            "AI" => self.ai_settings(ui),
                                            "Backup" => self.backups(ui),
                                            "Automation" => self.automation(ui),
                                            "Schedules" => self.scheduled_ui(ui),
                                            "Activity" => self.activity_page(ui),
                                            "Shortcuts" => self.shortcut_settings(ui),
                                            "Appearance" => {
                                                let mut dirty = false;
                                                self.theme_controls(ui);
                                                ui.separator();
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.strong("Default diff");
                                                    dirty |= ui
                                                        .selectable_value(
                                                            &mut self.settings.prefs.unified_diff,
                                                            false,
                                                            "Split",
                                                        )
                                                        .changed();
                                                    dirty |= ui
                                                        .selectable_value(
                                                            &mut self.settings.prefs.unified_diff,
                                                            true,
                                                            "Single pane",
                                                        )
                                                        .changed();
                                                });
                                                ui.collapsing("Asset previews",|ui|{
                                                    dirty|=ui.checkbox(&mut self.settings.prefs.preview_pixel_perfect,"Start images in pixel-perfect mode").changed();
                                                    dirty|=ui.checkbox(&mut self.settings.prefs.preview_perspective,"Open models in perspective").changed();
                                                    dirty|=ui.checkbox(&mut self.settings.prefs.preview_reduced_motion,"Reduce motion (manual blink and slideshow)").changed();
                                                    dirty|=ui.checkbox(&mut self.settings.prefs.preview_grid,"Show preview grids by default").changed();
                                                    dirty|=ui.checkbox(&mut self.settings.prefs.preview_independent,"Pan split images independently").changed();
                                                    dirty|=ui.checkbox(&mut self.settings.prefs.preview_wireframe,"Open meshes in wireframe").changed();
                                                    dirty|=self.settings.prefs.preview_options.draw(ui);
                                                    ui.weak("Defaults apply to new previews. Audio starts paused.");
                                                    for (title,feature,enabled) in [
                                                        ("PDF page rendering","pdf-preview",cfg!(feature="pdf-preview")),
                                                        ("WAV, MP3, FLAC and Ogg playback","audio-output",cfg!(feature="audio-output"))
                                                    ]{
                                                        ui.label(format!("{title} · {}",if enabled{"Included"}else{"Not included"}));
                                                        ui.weak(format!("Build with --features {feature} to include it. Omit this feature to disable it."));
                                                    }
                                                });
                                                if !self.settings.prefs.tabs.is_empty()
                                                    && ui.button("Clear recent tabs").clicked()
                                                {
                                                    self.settings.prefs.tabs.clear();
                                                    dirty = true;
                                                }
                                                if dirty {
                                                    self.persist()
                                                }
                                                ui.separator();
                                                self.layouts(ui);
                                            }
                                            _ => (),
                                        }
                                    });
                            });
                    },
                );
            });
        });
    }
    fn workspace(&mut self, ui: &mut egui::Ui) {
        ui.strong("Repository folders");
        let mut dirty = false;
        if let Some(root) = &self.settings.root {
            ui.label(format!("Primary · {}", root.display()));
        }
        if ui.button("+ Add folder").clicked() {
            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                self.settings.add_folders(vec![p], None);
                dirty = true
            }
        }
        let prefs = &mut self.settings.prefs;
        prefs.roots.retain(|p| {
            let mut keep = true;
            ui.horizontal(|ui| {
                if ui.button("Remove").clicked() {
                    keep = false;
                    dirty = true
                }
                ui.monospace(p.display().to_string());
            });
            keep
        });
        ui.separator();
        let ignored = self.settings.ignored.len();
        egui::CollapsingHeader::new(format!("Scan exclusions · {ignored} ignored folders"))
            .id_salt("scan-exclusions")
            .show(ui, |ui| {
                ui.label("Skip directory names (comma separated)");
                dirty |= ui
                    .text_edit_singleline(&mut self.settings.prefs.excluded)
                    .changed();
                self.ignored_folders(ui);
            });
        if dirty {
            self.persist()
        }
        if ui.button("Apply and scan").clicked() {
            self.desk = Default::default();
            self.refresh(false)
        }
    }
    fn backups(&mut self, ui: &mut egui::Ui) {
        ui.strong("Back up preferences");
        ui.label("Save your workspace, categories, selections and layouts to a JSON file.");
        if ui.button("Export settings").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("workspace.json")
                .save_file()
            {
                if let Err(e) = fs::write(path, serde_json::to_vec_pretty(&self.settings).unwrap())
                {
                    self.error = e.to_string()
                }
            }
        }
        ui.separator();
        ui.strong("Restore a backup");
        ui.label("Import replaces current settings. Automatic updates, scheduled pulls and workflows are disabled after import.");
        if ui.button("Import settings and replace current").clicked() {
            if let Some(path) = rfd::FileDialog::new().pick_file() {
                match fs::read(path)
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                {
                    Some(settings) => {
                        self.settings = settings;
                        self.theme_editor = Default::default();
                        self.settings.prefs.ai = Default::default();
                        self.providers = Default::default();
                        self.assistant = Default::default();
                        self.settings
                            .prefs
                            .options
                            .configure_tray(self.studio.login);
                        self.settings.prefs.options.update = false;
                        self.settings.prefs.options.repo.clear();
                        self.settings.prefs.options.key.clear();
                        self.settings.prefs.options.schedules.clear();
                        self.settings.prefs.auto_pull.clear();
                        self.settings.prefs.fetch = false;
                        self.category = None;
                        self.editing = false;
                        self.persist();
                        self.check_workspace(false, false, BTreeSet::new())
                    }
                    None => self.error = "Invalid settings".into(),
                }
            }
        }
    }
    fn create(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.desk.initialize, false, "Clone from URL");
            ui.selectable_value(&mut self.desk.initialize, true, "New local repository");
        });
        ui.add_space(8.);
        let init = self.desk.initialize;
        let width = ui.available_width();
        let wide = width >= 755.;
        let layout = if wide {
            egui::Layout::left_to_right(egui::Align::Min)
        } else {
            egui::Layout::top_down(egui::Align::Min)
        };
        ui.with_layout(layout, |ui| {
            let panel = egui::Frame::group(ui.style())
                .fill(ui.visuals().faint_bg_color)
                .inner_margin(14);
            let root = ui
                .vertical(|ui| {
                    ui.set_width(if wide { width * 0.6 } else { width });
                    panel
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 7.;
                            if !init {
                                ui.label("Repository URL");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.desk.url)
                                        .desired_width(f32::INFINITY)
                                        .hint_text("HTTPS or SSH"),
                                );
                            }
                            let root = self.clone_options(ui);
                            let d = &mut self.desk;
                            ui.columns(2, |cols| {
                                cols[0].label("Folder name");
                                cols[0].text_edit_singleline(&mut d.name);
                                cols[1].label(if init {
                                    "Initial branch · Optional"
                                } else {
                                    "Branch · Optional"
                                });
                                cols[1].text_edit_singleline(&mut d.branch);
                            });
                            if !init {
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(&mut d.shallow, "Shallow clone");
                                    ui.checkbox(&mut d.recursive, "Include submodules");
                                });
                            }
                            root
                        })
                        .inner
                })
                .inner;
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                panel.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 10.;
                    let d = &self.desk;
                    ui.heading(if init {
                        "Repository summary"
                    } else {
                        "Clone summary"
                    });
                    ui.weak(if init { "New repository" } else { "Local copy" });
                    let name = d.name.trim();
                    if let Some(path) = root.as_ref().filter(|_| library::valid_name(name)) {
                        ui.monospace(path.join(name).display().to_string());
                    } else {
                        ui.weak("Choose a destination and enter a valid folder name.");
                    }
                    ui.separator();
                    ui.label(if d.branch.is_empty() {
                        "Default branch".to_owned()
                    } else {
                        format!("Branch · {}", d.branch)
                    });
                    if let Some(category) = d
                        .browser
                        .category
                        .and_then(|i| self.settings.categories.get(i))
                    {
                        ui.label(format!("Category · {}", category.name));
                    }
                    if init {
                        ui.label("Empty Git repository");
                    } else {
                        ui.label(if d.shallow {
                            "Shallow clone · Depth 1"
                        } else {
                            "Full history"
                        });
                        ui.label(if d.recursive {
                            "Submodules included"
                        } else {
                            "No submodules"
                        });
                    }
                    ui.separator();
                    let ready = root.is_some()
                        && library::valid_name(name)
                        && (init || !d.url.trim().is_empty());
                    if ui
                        .add_enabled_ui(ready, |ui| {
                            interface::primary(
                                ui,
                                if init {
                                    "Preview repository"
                                } else {
                                    "Preview clone"
                                },
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.preview_create(root);
                    }
                });
            });
        });
    }
    fn preview_create(&mut self, root: Option<PathBuf>) {
        let d = &mut self.desk;
        let Some(root) = root else {
            self.error = "Choose a destination folder".into();
            return;
        };
        let name = d.name.trim();
        if !library::valid_name(name)
            || root.join(name).exists()
            || name.starts_with('-')
            || name == ".git"
        {
            self.error = "Choose an unused folder name".into();
            return;
        }
        let url = if d.initialize { "" } else { d.url.trim() };
        if !d.initialize && url.is_empty() {
            self.error = "Enter a repository URL".into();
            return;
        }
        if !url.is_empty()
            && !(url.starts_with("git@")
                || url.starts_with("ssh://")
                || url.starts_with("https://") && !url.contains('@'))
        {
            self.error = "Use HTTPS without credentials or SSH".into();
            return;
        }
        let mut args: Args = vec![
            "git".into(),
            if url.is_empty() { "init" } else { "clone" }.into(),
        ];
        if !d.branch.is_empty() {
            args.extend([
                if url.is_empty() {
                    "--initial-branch"
                } else {
                    "--branch"
                }
                .into(),
                d.branch.clone(),
            ])
        }
        if !url.is_empty() {
            if d.shallow {
                args.extend(["--depth".into(), "1".into()])
            }
            if d.recursive {
                args.push("--recurse-submodules".into())
            }
            args.push(url.into())
        }
        args.push(name.into());
        d.pending = vec![(root, vec![args])];
        self.error.clear()
    }
    fn editor(&mut self, ui: &mut egui::Ui) {
        let Some(c) = &mut self.desk.conflict else {
            return;
        };
        ui.heading(c.path.display().to_string());
        ui.collapsing("Common ancestor", |ui| {
            ui.monospace(&c.base);
        });
        ui.collapsing("Compare index stages", |ui| {
            ui.columns(2, |cols| {
                cols[0].label("Stage 2 · ours");
                cols[0].monospace(&c.ours);
                cols[1].label("Stage 3 · theirs");
                cols[1].monospace(&c.theirs);
            })
        });
        ui.label("During rebase, ours is the rebased base and theirs is the replayed commit.");
        ui.horizontal_wrapped(|ui| {
            for (i, label) in ["Next · ours", "Next · theirs", "Next · both"]
                .iter()
                .enumerate()
            {
                if ui.button(*label).clicked() {
                    if let Some(text) = resolve_block(&c.edited, i) {
                        c.edited = text
                    }
                }
            }
            if ui.button("Reset draft").clicked() {
                c.edited = c.original.clone()
            }
        });
        ui.add(
            egui::TextEdit::multiline(&mut c.edited)
                .code_editor()
                .desired_width(f32::INFINITY)
                .desired_rows(14),
        );
        let blocked = c
            .edited
            .lines()
            .any(|s| s.starts_with("<<<<<<< ") || s.starts_with(">>>>>>> ") || s == "=======");
        let mut close = ui.button("Cancel edit").clicked();
        if ui
            .add_enabled(!blocked, egui::Button::new("Save result and stage"))
            .clicked()
        {
            if c.path.is_symlink() || fs::read_to_string(&c.path).ok().as_ref() != Some(&c.original)
            {
                self.error = "File changed on disk. Reopen the conflict.".into()
            } else if let Err(e) = fs::write(&c.path, &c.edited) {
                self.error = e.to_string()
            } else {
                let p = self.desk.paths[0].clone();
                self.desk.pending = vec![(
                    p.clone(),
                    vec![vec![
                        "git".into(),
                        "add".into(),
                        "--".into(),
                        c.path
                            .strip_prefix(&p)
                            .unwrap()
                            .to_string_lossy()
                            .into_owned(),
                    ]],
                )];
                close = true;
                self.run_jobs()
            }
        }
        if close {
            self.desk.conflict = None
        }
    }
    fn files_ui(&mut self, ui: &mut egui::Ui) {
        let d = &mut self.desk;
        let p = &d.paths[0];
        let operation = d.overview.as_ref().and_then(|v| v.operation);
        let unresolved: Vec<_> = d
            .files
            .iter()
            .filter(|(code, _)| changes::conflicted(code))
            .collect();
        if let Some(op) = operation {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("In progress · {op}"));
                if matches!(op, "merge" | "rebase" | "cherry-pick") {
                    for verb in ["Continue", "Abort"] {
                        if verb == "Continue" && !unresolved.is_empty() {
                            continue;
                        }
                        if ui.button(format!("{verb} {op}…")).clicked() {
                            d.action = format!("git {op} --{}", verb.to_lowercase());
                            self.pane.extra = true;
                        }
                    }
                }
            });
        }
        if unresolved.is_empty() {
            if let Some(op) = operation {
                let detail = if matches!(op, "revert" | "mail patch") {
                    "Check git status before continuing in your terminal."
                } else {
                    "Review staged changes in Changes before continuing the operation above."
                };
                interface::state_panel(ui, "No unresolved files", detail);
            } else {
                interface::state_panel(ui, "No conflicts",
                    "Git reports no unresolved files. Review local edits in Changes or compare commits in Sync.");
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Unresolved files · {}", unresolved.len()));
            if unresolved.len() > 1 || !self.nav.file_filter.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut self.nav.file_filter)
                        .hint_text("Filter files")
                        .desired_width(160.),
                );
                if !self.nav.file_filter.is_empty() && ui.small_button("Clear filter").clicked() {
                    self.nav.file_filter.clear();
                }
            }
        });
        let query = self.nav.file_filter.to_lowercase();
        let mut any = false;
        egui::ScrollArea::vertical()
            .id_salt("files")
            .max_height(320.)
            .show(ui, |ui| {
                for (code, file) in unresolved {
                    if !file.to_lowercase().contains(&query) {
                        continue;
                    }
                    any = true;
                    ui.push_id(file, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let kind = match code.as_str() {
                                "UU" => "Both modified",
                                "AA" => "Both added",
                                "DD" => "Both deleted",
                                "AU" => "Added by us",
                                "UA" => "Added by them",
                                "DU" => "Deleted by us",
                                "UD" => "Deleted by them",
                                _ => code,
                            };
                            ui.colored_label(ui.visuals().warn_fg_color, kind)
                                .on_hover_text(code);
                            ui.monospace(file);
                            if ui.button("Resolve").clicked() {
                                match load_conflict(p, file) {
                                    Ok(c) => d.conflict = Some(c),
                                    Err(e) => self.error = e,
                                }
                            }
                            ui.menu_button("More", |ui| {
                                for (label, cmd) in [
                                    ("Compare", "git diff -- {File}"),
                                    ("Stage resolution", "git add -- {File}"),
                                    ("Accept deletion", "git rm -- {File}"),
                                ] {
                                    if ui.button(label).clicked() {
                                        d.values.insert("File".into(), file.clone());
                                        d.action = cmd.into();
                                        self.pane.extra = true;
                                        ui.close_menu();
                                    }
                                }
                            });
                        })
                    });
                }
            });
        if !any {
            interface::state_panel(
                ui,
                "No matching files",
                "Clear the filter to show all unresolved files.",
            );
        }
    }
    pub(crate) fn show_conflict_tab(&self) -> bool {
        self.desk.page == "Conflicts"
            || self.desk.paths.iter().any(|p| self.has_conflicts(p))
            || (self.desk.paths.len() == 1
                && self
                    .desk
                    .files
                    .iter()
                    .any(|(code, _)| changes::conflicted(code)))
    }
    fn actions(&mut self, ui: &mut egui::Ui) {
        if self.desk.paths.len() == 1 && matches!(self.desk.page.as_str(), "Releases" | "Actions") {
            if self.release_page(ui) {
                return;
            }
        }
        if self.desk.paths.len() != 1 {
            ui.heading(format!("{} repositories", self.desk.paths.len()));
            let mut page = self.desk.page.clone();
            ui.horizontal_wrapped(|ui| {
                let conflicts = self.show_conflict_tab();
                for item in ["Changes", "History", "Branches", "Sync", "Conflicts"] {
                    if item == "Conflicts" && !conflicts {
                        continue;
                    }
                    if interface::tab(ui, page == item, item).clicked() {
                        page = item.into()
                    }
                }
                for (name, items) in [
                    (
                        "Hosting",
                        &[
                            "Reviews",
                            "GitHub",
                            "Pull requests",
                            "Issues",
                            "Actions",
                            "Releases",
                        ][..],
                    ),
                    (
                        "More",
                        &[
                            "Stashes",
                            "Conflicts",
                            "Tags",
                            "Remotes",
                            "Advanced",
                            "Recovery",
                        ][..],
                    ),
                ] {
                    if name == "Hosting" && self.settings.prefs.providers.current().is_some() {
                        if self.desk.paths.len() == 1
                            && interface::tab(ui, page == "Reviews", "Hosting").clicked()
                        {
                            page = "Reviews".into();
                        }
                        continue;
                    }
                    let active = page != "Conflicts" && items.contains(&page.as_str());
                    let label = RichText::new(format!("{name}  ▼")).strong();
                    ui.menu_button(
                        if active {
                            label.color(interface::accent(ui))
                        } else {
                            label
                        },
                        |ui| {
                            for item in items {
                                if *item == "Conflicts" && conflicts {
                                    continue;
                                }
                                if *item == "Reviews" && self.desk.paths.len() != 1 {
                                    continue;
                                }
                                if *item == "Advanced"
                                    || (*item == "Pull requests" && self.desk.paths.len() == 1)
                                {
                                    ui.separator();
                                }
                                let title = match *item {
                                    "GitHub" => "GitHub tools",
                                    "Actions" => "Workflow runs",
                                    "Advanced" => "Worktrees & tools",
                                    _ => *item,
                                };
                                if ui.selectable_label(page == *item, title).clicked() {
                                    page = (*item).into();
                                    ui.close_menu()
                                }
                            }
                        },
                    );
                }
            });
            self.workbench_page(page);
            ui.separator();
        }

        if self.desk.paths.len() == 1 {
            if self.desk.page == "Reviews" {
                ui.heading("Reviews");
                self.provider_reviews(ui, true);
                return;
            }
            if self.desk.page == "Changes" {
                self.split_changes(ui);
            } else if self.desk.page == "Branches" {
                self.branch_view(ui);
            } else if matches!(self.desk.page.as_str(), "Sync" | "Conflicts") {
                self.overview_ui(ui);
            } else {
                self.browse_tab(ui)
            }
        }
        if self.desk.page == "GitHub" {
            interface::state_panel(ui,"GitHub tools","Open the repository on GitHub or expand More actions to publish, fork or browse organizations. Manage GitHub CLI sign-in under Hosting → Accounts.");
        }
        if !self.desk.paths.is_empty()
            && !(self.desk.paths.len() == 1 && self.desk.page == "Releases")
            && matches!(
                self.desk.page.as_str(),
                "Pull requests" | "Issues" | "Actions" | "Releases"
            )
        {
            self.cards(ui)
        }
        if self.desk.paths.len() == 1 && self.desk.page == "History" {
            self.graph(ui);
            if self.extra.expanded {
                return;
            }
        }
        if self.desk.paths.len() == 1
            && matches!(
                self.desk.page.as_str(),
                "Changes" | "Branches" | "History" | "Sync" | "Conflicts"
            )
        {
            if self.nav.focus_actions {
                self.pane.extra = true;
            }
            ui.toggle_value(&mut self.pane.extra, "More Git actions & workflows");
            if !self.pane.extra {
                return;
            }
            if self.desk.page == "History" {
                self.rebase_panel(ui);
            }
        }
        let d = &mut self.desk;
        ui.separator();
        let filter = d.search.trim().to_lowercase();
        if d.paths.len() == 1
            && !filter.is_empty()
            && "releases create release".contains(&filter)
            && ui.button("Releases  /  Create release").clicked()
        {
            self.begin_release(true);
            return;
        }
        let mut actions: Vec<_> = MENU
            .lines()
            .map(entry)
            .filter(|(page, label, _)| {
                if !filter.is_empty() {
                    format!("{page} {label}").to_lowercase().contains(&filter)
                } else if d.page == "Stashes" {
                    label.to_lowercase().contains("stash")
                } else {
                    *page == d.page
                }
            })
            .collect();
        let primary: &[&str] = match d.page.as_str() {
            "Changes" => &["Commit all", "Stash changes"],
            "Branches" => &["Publish branch", "Rename current"],
            "Sync" => &["Fetch", "Pull fast-forward", "Push commits"],
            "History" => &["Compare revisions", "File history"],
            "Stashes" => &["Stash changes"],
            "Remotes" => &["Add remote"],
            "Tags" => &["Create tag"],
            "Pull requests" => &["Create PR"],
            "Conflicts" if d.paths.len() > 1 => &["Continue merge", "Abort merge"],
            "Advanced" => &["Add worktree", "Submodules"],
            "GitHub" => &["Open on GitHub"],
            "Issues" => &["New issue"],
            "Actions" => &["Workflows"],
            "Releases" => &["Draft release"],
            _ => &[],
        };
        let compact = matches!(
            d.page.as_str(),
            "GitHub"
                | "Pull requests"
                | "Issues"
                | "Actions"
                | "Releases"
                | "Tags"
                | "Stashes"
                | "Remotes"
                | "Advanced"
                | "Recovery"
        );
        if compact {
            if self.nav.focus_actions {
                self.pane.extra = true;
            }
            ui.horizontal_wrapped(|ui| {
                for (page, label, cmd) in MENU.lines().map(entry) {
                    if primary.contains(&label)
                        && (page == d.page || d.page == "Stashes")
                        && ui.button(label).on_hover_text(cmd).clicked()
                    {
                        d.action = cmd.to_owned();
                        d.search.clear();
                    }
                }
                // The single-repository release list already toggles this panel.
                if d.page != "Releases" || d.paths.len() != 1 {
                    ui.toggle_value(&mut self.pane.extra, "More actions & workflows");
                }
            });
            if !self.pane.extra && d.action.is_empty() {
                return;
            }
        }
        if !compact || self.pane.extra {
            ui.horizontal_wrapped(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut d.search)
                        .hint_text(format!(
                            "Find an action · {}",
                            shortcuts::Action::Actions.label(&self.settings.prefs)
                        ))
                        .desired_width(205.),
                );
                if self.nav.focus_actions {
                    field.scroll_to_me(Some(egui::Align::Center));
                    field.request_focus();
                    self.nav.focus_actions = false;
                }
                if filter.is_empty() {
                    actions.retain(|(_, label, cmd)| {
                        if !primary.contains(label) {
                            return true;
                        }
                        if compact {
                            return false;
                        }
                        if ui
                            .selectable_label(d.action == *cmd, *label)
                            .on_hover_text(*cmd)
                            .clicked()
                        {
                            d.action = cmd.to_string();
                        }
                        false
                    });
                    if !actions.is_empty() {
                        ui.menu_button("All actions", |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(280.)
                                .show(ui, |ui| {
                                    for (_, label, cmd) in &actions {
                                        if ui
                                            .selectable_label(d.action == *cmd, *label)
                                            .on_hover_text(*cmd)
                                            .clicked()
                                        {
                                            d.action = cmd.to_string();
                                            ui.close_menu()
                                        }
                                    }
                                });
                        });
                    }
                } else if ui.small_button("Clear").clicked() {
                    d.search.clear();
                }
            });
            if !filter.is_empty() {
                if actions.is_empty() {
                    ui.weak("No matching actions");
                }
                egui::ScrollArea::vertical()
                    .id_salt("commands")
                    .max_height(145.)
                    .show(ui, |ui| {
                        for (page, label, cmd) in actions {
                            if ui
                                .selectable_label(d.action == cmd, format!("{page}  /  {label}"))
                                .on_hover_text(cmd)
                                .clicked()
                            {
                                d.action = cmd.into();
                                d.search.clear();
                            }
                        }
                    });
            }
        }
        if !d.action.is_empty() || !d.workflow.is_empty() || !self.settings.prefs.recipes.is_empty()
        {
            ui.collapsing("Saved workflows", |ui| {
                for (name, steps) in &self.settings.prefs.recipes {
                    if ui.button(name).clicked() {
                        d.action = steps.join(" ; ")
                    }
                }
                if !d.action.is_empty() && ui.button("Append selected action").clicked() {
                    d.workflow.push(d.action.clone())
                }
                for step in &d.workflow {
                    ui.monospace(step);
                }
                if d.workflow.is_empty() {
                    return;
                }
                ui.add(egui::TextEdit::singleline(&mut d.recipe).hint_text("Workflow name"));
                if !d.recipe.trim().is_empty() && ui.button("Save workflow").clicked() {
                    self.settings
                        .prefs
                        .recipes
                        .insert(d.recipe.clone(), std::mem::take(&mut d.workflow));
                    let _ = save(&self.settings);
                }
                if ui.button("Clear draft").clicked() {
                    d.workflow.clear()
                }
            });
        }
        if d.page == "Sync"
            && d.paths.len() != 1
            && ui
                .button("Review sync · clean repositories only")
                .on_hover_text(
                    "Uses local tracking data. Fetch first. Skips diverged or dirty repositories.",
                )
                .clicked()
        {
            self.smart_sync();
            return;
        }
        let d = &mut self.desk;
        if d.action.is_empty() {
            return;
        }
        ui.separator();
        let label = MENU
            .lines()
            .map(entry)
            .find(|(_, _, cmd)| *cmd == d.action)
            .map(|(_, name, _)| name)
            .unwrap_or("Custom workflow");
        ui.horizontal(|ui| {
            ui.strong(label);
            if ui.small_button("Close").clicked() {
                d.action.clear();
            }
        });
        if d.action.is_empty() {
            return;
        }
        ui.collapsing("Command details", |ui| {
            ui.monospace(&d.action);
        });
        for field in fields(&d.action) {
            ui.horizontal_wrapped(|ui| {
                ui.label(field);
                let v = d.values.entry(field.into()).or_default();
                if field == "Message" {
                    ui.add(egui::TextEdit::multiline(v).desired_rows(3));
                } else {
                    ui.text_edit_singleline(v);
                }
                if field == "Title" && ui.button("Suggest").clicked() {
                    *v = if d.files.len() == 1 {
                        format!("Update {}", d.files[0].1)
                    } else {
                        "Update {repo} ({changed_files} files)".into()
                    }
                }
            });
        }
        let read_only = matches!(
            d.action.as_str(),
            "git status --short --branch"
                | "git diff"
                | "git diff --cached"
                | "git diff -- {File}"
                | "git diff --cached -- {File}"
                | "git branch -avv"
                | "git stash list"
                | "git tag --sort=-creatordate"
                | "git remote -v"
                | "git show {Revision}"
                | "git reflog -100"
        );
        let caption = if read_only {
            "Show results"
        } else {
            "Review changes"
        };
        let count = d.paths.len();
        if crate::interface::primary(
            ui,
            format!(
                "{caption} · {count} {}",
                if count == 1 {
                    "repository"
                } else {
                    "repositories"
                }
            ),
        )
        .clicked()
        {
            let jobs = d
                .paths
                .iter()
                .map(|p| {
                    compile(
                        &d.action,
                        &d.values,
                        p,
                        self.details.get(p).and_then(|s| s.as_ref().ok()),
                    )
                    .map(|steps| (p.clone(), steps))
                })
                .collect::<Result<Jobs, String>>();
            match jobs {
                Ok(j) => {
                    d.pending = j;
                    self.error.clear();
                    if read_only {
                        self.run_jobs()
                    } else {
                        self.review_steps()
                    }
                }
                Err(e) => self.error = e,
            }
        }
    }
    pub fn desk_ui(&mut self, ui: &mut egui::Ui) {
        if !self.error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &self.error);
        }
        if !self.desk.pending.is_empty() {
            let cmd = &self.desk.pending[0].1[0];
            let op = match cmd.get(1).map(String::as_str) {
                Some("switch") => "Review branch switch",
                Some("merge") => "Review merge",
                Some("clone") => "Review clone",
                _ => "Review changes",
            };
            ui.heading(format!("{op} · {} selected", self.desk.pending.len()));
            if op == "Review merge"
                && !self.desk.branches.current.is_empty()
                && cmd.last().is_some_and(|s| s.len() >= 40)
            {
                ui.strong(format!(
                    "{} into {}",
                    self.desk
                        .branches
                        .selected
                        .trim_start_matches("refs/heads/")
                        .trim_start_matches("refs/remotes/"),
                    self.desk.branches.current
                ));
            }
            if matches!(self.desk.page.as_str(), "Clone / Init" | "GitHub browser") {
                if let Some(c) = self
                    .desk
                    .browser
                    .category
                    .and_then(|i| self.settings.categories.get(i))
                {
                    ui.strong(format!("Add successful repositories to {}", c.name));
                }
                ui.weak("Existing folders will be skipped.");
            } else {
                ui.label(match op{
                    "Review merge"=>"Merge into the current branch. If Git reports conflicts, use the Conflicts tab.",
                    "Review branch switch"=>"Git keeps compatible edits and stops if switching would overwrite local work.",
                    _=>"Check each target and command before continuing. Published or discarded changes may be irreversible."
                });
            }
            egui::ScrollArea::vertical()
                .max_height(ui.available_height() * 0.7)
                .show(ui, |ui| {
                    let snapshots = &self.desk.snapshots;
                    self.desk.pending.retain(|(p, steps)| {
                        let mut keep = true;
                        ui.horizontal(|ui| {
                            if ui.button("Exclude").clicked() {
                                keep = false
                            }
                            ui.strong(p.display().to_string());
                        });
                        if let Some(state) = snapshots.get(p) {
                            ui.collapsing("Current branch and working tree", |ui| {
                                ui.monospace(state);
                            });
                        }
                        for args in steps {
                            ui.monospace(clean(
                                &args
                                    .iter()
                                    .map(|a| {
                                        if a.contains(' ') {
                                            format!("{a:?}")
                                        } else {
                                            a.clone()
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" "),
                            ));
                        }
                        keep
                    });
                });
            if ui.button("Cancel").clicked() {
                self.desk.pending.clear()
            } else if !self.desk.pending.is_empty()
                && ui
                    .button(if self.desk.page == "GitHub browser" {
                        "Clone now"
                    } else {
                        "Confirm and run"
                    })
                    .clicked()
            {
                self.desk.discover =
                    matches!(self.desk.page.as_str(), "Clone / Init" | "GitHub browser");
                self.run_jobs()
            }
            return;
        }
        if self.desk.paths.is_empty() && SECTIONS.iter().any(|(key, _, _)| *key == self.desk.page) {
            self.settings_page(ui);
            return;
        }
        if self.desk.paths.len() == 1 && self.desk.diff.is_none() && self.desk.conflict.is_none() {
            self.workbench(ui);
        } else {
            self.page_intro(ui);
            self.scroll_page(ui);
        }
    }
    fn scroll_page(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt(("view", &self.desk.page))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
                ui.add_enabled_ui(self.rx.is_none(), |ui| {
                    if self.desk.diff.is_some() {
                        self.diff_ui(ui);
                        return;
                    }
                    if self.desk.conflict.is_some() {
                        self.editor(ui);
                        return;
                    }
                    match self.desk.page.as_str() {
                        "GitHub browser" => self.hub(ui),
                        "Accounts" => self.provider_accounts(ui),
                        "Clone / Init" => self.create(ui),
                        _ => self.actions(ui),
                    }
                });
                if !self.desk.report.is_empty() {
                    ui.separator();
                    ui.label(&self.status);
                    if self.results.values().any(|v| !v.0)
                        && ui.button("Review failed repositories").clicked()
                    {
                        let failed = self
                            .results
                            .iter()
                            .filter(|(_, v)| !v.0)
                            .map(|(p, _)| p.clone())
                            .filter(|p| valid(p))
                            .collect::<Vec<_>>();
                        if !failed.is_empty() {
                            self.open_desk(failed, "Changes")
                        }
                    }
                    if ui.button("Copy output").clicked() {
                        ui.ctx().copy_text(self.desk.report.clone())
                    }
                    for line in self.desk.report.lines() {
                        let color = if line.starts_with('+') {
                            GREEN
                        } else if line.starts_with('-') {
                            Color32::LIGHT_RED
                        } else {
                            ui.visuals().text_color()
                        };
                        ui.label(RichText::new(line).monospace().color(color));
                    }
                }
            });
    }
}
pub fn matches_filter(
    label: &str,
    info: Option<&RepoStatus>,
    favorite: bool,
    failed: bool,
) -> bool {
    match label {
        "All" | "" => true,
        "Favorites" => favorite,
        "Failed" => failed || info.is_some_and(|i| i.fetch_error.is_some()),
        _ => info.is_some_and(|i| {
            let (a, b) = i.counts.unwrap_or_default();
            match label {
                "Modified" => i.changed > 0,
                "Clean" => i.changed == 0 && a + b == 0,
                "Ahead" => a > 0,
                "Behind" => b > 0,
                "Diverged" => a * b > 0,
                "Conflicts" => i.conflicts,
                "No upstream" => i.upstream.is_none(),
                _ => false,
            }
        }),
    }
}

fn safe_steps(t: &str) -> bool {
    t.split(" ; ").all(|step| {
        MENU.lines()
            .any(|l| entry(l).2.split(" ; ").any(|allowed| allowed == step))
            || matches!(step, "git diff -- {File}" | "git diff --cached -- {File}")
    })
}
fn snapshot(p: &Path) -> Result<String, String> {
    let head = output(p, &["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
    let status = output(
        p,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=all",
        ],
    )?;
    Ok(format!("{head}\n{status}"))
}
fn sensitive(args: &Args) -> bool {
    args.get(1).is_some_and(|op| {
        matches!(
            op.as_str(),
            "commit"
                | "add"
                | "restore"
                | "reset"
                | "rm"
                | "push"
                | "merge"
                | "rebase"
                | "switch"
                | "cherry-pick"
                | "revert"
                | "stash"
        )
    })
}
fn sync_plan(info: &RepoStatus) -> Option<&'static str> {
    if info.conflicts || info.changed != 0 || info.fetch_error.is_some() {
        return None;
    }
    match info.counts? {
        (0, 1..) => Some("git pull --ff-only --no-rebase --no-autostash"),
        (1.., 0) => Some("git push"),
        _ => None,
    }
}
impl Dashboard {
    pub fn review_steps(&mut self) {
        let d = &mut self.desk;
        d.snapshots.clear();
        for (p, steps) in &d.pending {
            if steps.iter().any(sensitive) {
                match snapshot(p) {
                    Ok(s) => {
                        d.snapshots.insert(p.clone(), s);
                    }
                    Err(e) => {
                        self.error = e;
                        d.pending.clear();
                        return;
                    }
                }
            }
        }
    }
    fn smart_sync(&mut self) {
        let mut jobs = vec![];
        for p in &self.desk.paths {
            if let Some(cmd) = self
                .details
                .get(p)
                .and_then(|s| s.as_ref().ok())
                .and_then(sync_plan)
            {
                jobs.push((
                    p.clone(),
                    vec![cmd.split_whitespace().map(String::from).collect()],
                ))
            }
        }
        self.error = if jobs.is_empty() {
            "No clean, one-direction updates. Fetch to check remote state.".into()
        } else {
            String::new()
        };
        self.desk.pending = jobs;
        self.review_steps()
    }
}

#[derive(Default)]
pub struct Diff {
    file: String,
    header: String,
    hunks: Vec<String>,
    split: bool,
}
pub fn parse_diff(file: String, text: &str) -> Diff {
    let mut diff = Diff {
        file,
        ..Default::default()
    };
    for line in text.split_inclusive('\n') {
        if line.starts_with("@@ ") {
            diff.hunks.push(String::new())
        }
        if let Some(h) = diff.hunks.last_mut() {
            h.push_str(line)
        } else {
            diff.header.push_str(line)
        }
    }
    diff
}
fn apply_hunk(p: &Path, patch: String) -> Result<(), String> {
    use std::{io::Write, process::Stdio};
    let mut child = git(p)
        .args(["apply", "--cached", "--whitespace=nowarn", "-"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(patch.as_bytes())
        .map_err(|e| e.to_string())?;
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).into_owned())
    }
}
impl Dashboard {
    fn diff_ui(&mut self, ui: &mut egui::Ui) {
        let Some(diff) = &mut self.desk.diff else {
            return;
        };
        let mut close = ui.button("Back to changes").clicked();
        ui.heading(&diff.file);
        ui.checkbox(&mut diff.split, "Side by side");
        ui.monospace(&diff.header);
        if diff.hunks.is_empty() {
            ui.label("No unstaged text hunks. Use Stage for new or binary files.");
        }
        for h in &diff.hunks {
            if ui.button("Stage this hunk").clicked() {
                let p = &self.desk.paths[0];
                match apply_hunk(p, format!("{}{h}", diff.header)) {
                    Ok(()) => {
                        self.pane.text = None;
                        self.desk.files = changes(p);
                        self.details.insert(p.clone(), inspect(p, false));
                        close = true
                    }
                    Err(e) => self.error = e,
                }
            }
            if diff.split {
                ui.columns(2, |cols| {
                    for (i, col) in cols.iter_mut().enumerate() {
                        col.monospace(
                            h.lines()
                                .filter(|l| !l.starts_with(if i == 0 { '+' } else { '-' }))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                    }
                })
            } else {
                for line in h.lines() {
                    let color = if line.starts_with('+') {
                        GREEN
                    } else if line.starts_with('-') {
                        Color32::LIGHT_RED
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.label(RichText::new(line).monospace().color(color));
                }
            }
        }
        if close {
            self.desk.diff = None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_parameters() {
        for line in MENU.lines() {
            let (_, _, template) = entry(line);
            let inputs = fields(template)
                .into_iter()
                .map(|k| {
                    (
                        k.into(),
                        if k == "URL" {
                            "https://github.com/sample/project".into()
                        } else {
                            "sample".into()
                        },
                    )
                })
                .collect();
            for args in compile(template, &inputs, Path::new("/repo"), None).unwrap() {
                assert!(args.len() >= 2);
                assert!(matches!(args[0].as_str(), "git" | "gh"));
            }
        }
        assert!(compile("git arbitrary", &Default::default(), Path::new("."), None).is_err());
        let mut values = BTreeMap::from([("Branch".into(), "--force".into())]);
        assert!(compile("git switch {Branch}", &values, Path::new("."), None).is_err());
        values.insert("Title".into(), "Update {repo} ; git reset".into());
        let commands = compile(
            "git commit -m {Title} -m {Message}",
            &values,
            Path::new("project"),
            None,
        )
        .unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0][3], "Update project ; git reset");
    }
    #[test]
    fn migration() {
        let s:Settings=serde_json::from_str(r#"{"selected":["project"],"categories":[{"name":"Work","members":["project"],"defaults":{"title":"a","body":"b"}}]}"#).unwrap();
        assert_eq!(s.categories[0].defaults.title, "a");
        assert!(s.selected.contains(Path::new("project")));
        assert!(s.prefs.roots.is_empty())
    }
    #[test]
    fn repository_search_filters_visible_rows_without_losing_checks() {
        let mut app = Dashboard::default();
        let api = PathBuf::from("team/API");
        let web = PathBuf::from("team/web");
        app.settings.selected.extend([api.clone(), web.clone()]);
        app.details.insert(
            api.clone(),
            Ok(RepoStatus {
                branch: "feature/login".into(),
                ..Default::default()
            }),
        );
        let ctx = egui::Context::default();
        for (query, expected) in [
            ("  LOGIN   api ", vec![api.clone()]),
            ("WEB", vec![web.clone()]),
            ("team missing", vec![]),
            ("   ", vec![api.clone(), web.clone()]),
        ] {
            app.settings.prefs.query = query.into();
            for width in [340., 960.] {
                ctx.set_visuals(if width < 400. {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 400.),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut visible = vec![api.clone(), web.clone()];
                        ui.horizontal_wrapped(|ui| app.filters(ui, &mut visible));
                        assert_eq!(visible, expected);
                        assert!(ui.min_rect().width() <= ui.max_rect().width() + 1.);
                    });
                });
                assert_eq!(app.settings.selected.len(), 2);
            }
        }
    }
    #[test]
    fn sync_and_filter() {
        let mut s = RepoStatus {
            counts: Some((0, 2)),
            ..Default::default()
        };
        assert!(sync_plan(&s).unwrap().contains("pull"));
        s.counts = Some((3, 0));
        assert_eq!(sync_plan(&s), Some("git push"));
        s.counts = Some((1, 1));
        assert!(sync_plan(&s).is_none());
        assert!(matches_filter("Diverged", Some(&s), false, false));
        s.counts = Some((2, 0));
        s.changed = 1;
        assert!(sync_plan(&s).is_none())
    }
    #[test]
    fn blocks() {
        let s = "before\n<<<<<<< HEAD\na\n||||||| base\nb\n=======\nc\n>>>>>>> dev\nafter\n";
        assert_eq!(resolve_block(s, 2).unwrap(), "before\na\nc\nafter\n");
        assert_eq!(resolve_block(s, 1).unwrap(), "before\nc\nafter\n");
        assert!(resolve_block("<<<<<<< HEAD\n", 0).is_none());
    }
    #[test]
    fn real_worktree() {
        let p = std::env::temp_dir().join(format!("desk-actions-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        let run = |args: &str| {
            execute_step(
                &p,
                &args
                    .split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
            )
            .unwrap()
        };
        run("git init -b main");
        // Keep the merge fixture independent of the host's checkout settings.
        run("git config core.autocrlf false");
        run("git config core.eol lf");
        run("git config user.name Demo");
        run("git config user.email demo@example.org");
        run("git config commit.gpgsign false");
        let file = p.join("sample");
        fs::write(&file, "first\n").unwrap();
        run("git add -A");
        run("git commit -m initial");
        run("git switch -c feature");
        fs::write(&file, "feature\n").unwrap();
        let diff = parse_diff("sample".into(), &run("git diff"));
        apply_hunk(&p, format!("{}{}", diff.header, diff.hunks[0])).unwrap();
        assert_eq!(changes(&p)[0].0, "M ");
        run("git commit -m feature");
        run("git switch main");
        fs::write(&file, "main\n").unwrap();
        run("git commit -am main");
        assert!(output(&p, &["merge", "feature"]).is_err());
        assert!(inspect(&p, false).unwrap().conflicts);
        let c = load_conflict(&p, "sample").unwrap();
        fs::write(&file, resolve_block(&c.edited, 2).unwrap()).unwrap();
        run("git add sample");
        run("git merge --continue");
        assert_eq!(fs::read_to_string(file).unwrap(), "main\nfeature\n");
        run("git init nested");
        assert_eq!(
            scan_root(p.clone(), "nested", &BTreeSet::new()).0,
            vec![p.clone()]
        );
        fs::remove_dir_all(p).unwrap()
    }
}

#[test]
fn conflict_tab_follows_repository_and_current_page() {
    let mut app = Dashboard::default();
    let path = PathBuf::from("sample");
    app.desk.paths.push(path.clone());
    app.desk.page = "Changes".into();
    assert!(!app.show_conflict_tab());
    app.desk.files.push(("UU".into(), "file".into()));
    assert!(app.show_conflict_tab());
    app.desk.files.clear();
    app.details.insert(
        path,
        Ok(RepoStatus {
            conflicts: true,
            ..Default::default()
        }),
    );
    assert!(app.show_conflict_tab());
    app.details.clear();
    app.desk.page = "Conflicts".into();
    assert!(app.show_conflict_tab());
}

#[test]
fn layouts_clone_and_init_keep_separate_options() {
    let mut app = Dashboard::default();
    let root = std::env::temp_dir().join(format!("ilmek-preview-{}", std::process::id()));
    app.desk.name = "demo".into();
    app.desk.branch = "main".into();
    app.desk.shallow = true;
    app.desk.recursive = true;
    app.preview_create(Some(root.clone()));
    assert!(app.desk.pending.is_empty());
    app.desk.url = "https://example.org/demo.git".into();
    app.preview_create(Some(root.clone()));
    assert_eq!(
        app.desk.pending[0].1[0],
        [
            "git",
            "clone",
            "--branch",
            "main",
            "--depth",
            "1",
            "--recurse-submodules",
            "https://example.org/demo.git",
            "demo"
        ]
    );
    app.desk.initialize = true;
    app.preview_create(Some(root));
    assert_eq!(
        app.desk.pending[0].1[0],
        ["git", "init", "--initial-branch", "main", "demo"]
    );
}
#[test]
fn render_views() {
    let ctx = egui::Context::default();
    let mut app = Dashboard::default();
    let root = std::env::temp_dir();
    app.settings.root = Some(root.clone());
    app.repos.push(root.clone());
    app.desk.paths.push(root.clone());
    for page in [
        "",
        "Workspace",
        "Activity",
        "Clone / Init",
        "GitHub browser",
        "Accounts",
        "Automation",
        "Desktop",
        "Changes",
        "Branches",
        "Sync",
        "Conflicts",
        "History",
        "GitHub",
    ] {
        app.desk.page = page.into();
        let frame = ctx.run(Default::default(), |ctx| {
            app.toolbar(ctx, true);
            egui::CentralPanel::default().show(ctx, |ui| {
                if page.is_empty() {
                    let mut visible = app.repos.clone();
                    app.panel(ui, true, &mut visible)
                } else {
                    app.desk_ui(ui)
                }
            });
        });
        assert!(!frame.shapes.is_empty());
    }
}

impl Desk {
    pub fn use_revision(&mut self, hash: String) {
        self.values.insert("Revision".into(), hash);
        self.action = "git show {Revision}".into()
    }
    pub fn controls(&mut self) -> (Arc<AtomicBool>, Arc<AtomicBool>) {
        self.stopped = Default::default();
        self.paused = Default::default();
        (self.stopped.clone(), self.paused.clone())
    }
}

struct ActivityEntry<'a> {
    raw: &'a str,
    result: &'a str,
    repository: &'a str,
    operation: &'a str,
}
impl<'a> ActivityEntry<'a> {
    fn parse(raw: &'a str) -> Self {
        let (result, rest) = raw
            .split_once("  ")
            .filter(|(state, _)| matches!(*state, "OK" | "Failed"))
            .unwrap_or(("—", raw));
        let (repository, operation) = if result == "—" {
            (rest, "")
        } else {
            rest.rsplit_once("  ").unwrap_or((rest, ""))
        };
        Self {
            raw,
            result,
            repository,
            operation,
        }
    }
    fn matches(&self, filter: Option<bool>) -> bool {
        match filter {
            None => true,
            Some(true) => self.result == "OK",
            Some(false) => self.result == "Failed",
        }
    }
}
#[test]
fn compact_activity_preserves_paths_and_handles_older_entries() {
    let entry = ActivityEntry::parse("Failed  Work  copy/my repo  Push");
    assert_eq!(entry.repository, "Work  copy/my repo");
    assert_eq!(entry.operation, "Push");
    assert!(entry.matches(Some(false)));
    assert!(!entry.matches(Some(true)));
    let old = ActivityEntry::parse("unstructured  log");
    assert!(old.matches(None));
    assert!(!old.matches(Some(false)));
    assert_eq!(old.repository, old.raw);
}
fn matches_setting(key: &str, label: &str, help: &str, query: &str) -> bool {
    let keywords=match key {
        "Appearance"=>"dark light theme colors custom import export palette compact recent tabs categories order sort font size zoom split single pane unified sidebar",
        "Desktop"=>"hide login launch start minimize icon",
        "Automation"=>"remote minutes interval concurrent focus performance refresh polling scheduled pull status checks workers",
        "AI"=>"advanced ollama llm assistant inference prompt",
        "Updates"=>"advanced key minisign github version",
        "Workspace"=>"root discovery repository path folder scan exclusions ignore unignore ignored",
        "Backup"=>"advanced json replace restore backup",
        "Shortcuts"=>"rebind hotkeys keybindings keys",
        "Activity"=>"history recent operations log",
        _=>"automation timer schedules"
    };
    let text = format!("{label} {help} {keywords}").to_lowercase();
    query.split_whitespace().all(|word| text.contains(word))
}

const SECTIONS: &[(&str, &str, &str)] = &[
    (
        "Workspace",
        "Folders & scanning",
        "Choose where to look for repositories and which directories to skip.",
    ),
    (
        "Appearance",
        "Appearance",
        "Change the theme, default diff, scale, colors, display order and layout presets.",
    ),
    (
        "Desktop",
        "Tray & startup",
        "Choose what happens when you close the window or log in to your computer.",
    ),
    (
        "Automation",
        "Sync & notifications",
        "Set the status check interval, background fetch, scheduled pulls and alerts.",
    ),
    (
        "Schedules",
        "Workflows",
        "Schedule saved workflows and review upcoming runs.",
    ),
    (
        "Activity",
        "Activity",
        "Search recent operations and export the log for troubleshooting.",
    ),
    (
        "Shortcuts",
        "Keyboard shortcuts",
        "Select a shortcut to change its keys.",
    ),
    (
        "AI",
        "AI & tools",
        "Optional local and remote language models, commit drafts, diff reviews and MCP access.",
    ),
    (
        "Updates",
        "Updates",
        "Configure automatic updates and verify signed releases.",
    ),
    (
        "Backup",
        "Import & export",
        "Back up your settings or restore a saved workspace.",
    ),
];

#[test]
fn settings_sections_render_at_multiple_widths() {
    let ctx = egui::Context::default();
    let mut app = Dashboard::default();
    for width in [550., 1160.] {
        ctx.set_visuals(if width == 550. {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        });
        for (key, _, _) in SECTIONS {
            app.open_desk(vec![], key);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 760.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
            });
            assert!(!frame.shapes.is_empty());
        }
    }
}

#[test]
fn settings_pages_are_separate_and_searchable() {
    let mut app = Dashboard::default();
    app.desk.page = "Workspace".into();
    for (width, theme) in [
        (470., egui::Visuals::light()),
        (1024., egui::Visuals::dark()),
    ] {
        let ctx = egui::Context::default();
        ctx.set_visuals(theme);
        for (query, expected) in [
            ("", "AI & tools"),
            ("backup", "Import & export"),
            ("minisign", "Updates"),
            ("ollama", "AI & tools"),
            ("status interval", "Sync & notifications"),
            ("rebind", "Keyboard shortcuts"),
            ("operations", "Activity"),
            ("unknownxyz", "No matching settings"),
        ] {
            app.nav.settings_query = query.into();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 720.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
            });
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
            assert!(labels.contains(&expected), "{query} {width} {labels:?}");
            if query.is_empty() {
                assert!(labels.contains(&"Updates") && labels.contains(&"Import & export"));
            }
        }
    }
}
