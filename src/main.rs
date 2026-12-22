#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod askpass;
mod assistant;
mod branches;
mod changes;
mod desk;
mod instance;
mod interface;
mod library;
mod mcp;
mod providers;
mod repositories;
mod review;
mod startup;
mod studio;
mod tools;
mod tray;
use eframe::egui::{self, Color32, RichText};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{channel, Receiver},
    thread,
};

#[derive(Default, serde::Serialize, serde::Deserialize, Clone)]
struct Defaults {
    title: String,
    body: String,
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Category {
    #[serde(default)]
    folders: BTreeSet<PathBuf>,
    #[serde(default)]
    excluded_members: BTreeSet<PathBuf>,
    name: String,
    members: BTreeSet<PathBuf>,
    defaults: Defaults,
}
impl Category {
    fn count(&self, repos: &[PathBuf]) -> usize {
        repos.iter().filter(|p| self.members.contains(*p)).count()
    }
    fn covers(&self, path: &Path) -> bool {
        self.folders.iter().any(|folder| path.starts_with(folder))
    }
    fn set_member(&mut self, path: &Path, include: bool) {
        if include {
            self.excluded_members.remove(path);
            self.members.insert(path.to_owned());
        } else {
            self.members.remove(path);
            if self.covers(path) {
                self.excluded_members.insert(path.to_owned());
            }
        }
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    prefs: desk::Prefs,
    categories: Vec<Category>,
    main: Defaults,
    root: Option<PathBuf>,
    selected: BTreeSet<PathBuf>,
    ignored: BTreeSet<PathBuf>,
    repositories: Option<BTreeSet<PathBuf>>,
}
impl Settings {
    fn add_folders(&mut self, paths: Vec<PathBuf>, category: Option<usize>) {
        for path in paths {
            let root = self.root.get_or_insert_with(|| path.clone());
            if *root != path {
                self.prefs.roots.insert(path.clone());
            }
            if let Some(i) = category {
                self.categories[i].folders.insert(path);
            }
        }
    }

    fn include_discovered(&mut self, path: &Path) {
        for category in &mut self.categories {
            if category.covers(path) && !category.excluded_members.contains(path) {
                category.members.insert(path.to_owned());
            }
        }
    }
}
fn config() -> PathBuf {
    settings_path(&dirs::config_dir().expect("No config directory"))
}
fn settings_path(root: &Path) -> PathBuf {
    root.join("Ilmek/settings.json")
}
fn save(s: &Settings) -> std::io::Result<()> {
    let path = config();
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, serde_json::to_vec(s)?)
}

fn git(p: &Path) -> Command {
    let mut c = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.current_dir(p).env("GIT_TERMINAL_PROMPT", "0");
    c
}
fn valid(p: &Path) -> bool {
    p.join(".git").exists()
        && git(p)
            .args(["rev-parse", "--show-prefix"])
            .output()
            .is_ok_and(|o| o.status.success() && o.stdout == b"\n")
}
#[cfg(test)]
fn scan(root: PathBuf) -> (Vec<PathBuf>, usize) {
    scan_root(root, "", &BTreeSet::new())
}
fn scan_root(root: PathBuf, exclude: &str, ignored: &BTreeSet<PathBuf>) -> (Vec<PathBuf>, usize) {
    discover(root, exclude, ignored, |_| {})
}

fn discover(
    root: PathBuf,
    exclude: &str,
    ignored: &BTreeSet<PathBuf>,
    mut progress: impl FnMut(Option<&Path>),
) -> (Vec<PathBuf>, usize) {
    // Visit shallow projects before walking large build and dependency trees.
    let mut folders = std::collections::VecDeque::from([root]);
    let excluded: BTreeSet<_> = exclude
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(std::ffi::OsString::from)
        .collect();
    let mut list = vec![];
    let mut skipped = 0;
    while let Some(p) = folders.pop_front() {
        if repositories::ignored(&p, ignored) {
            continue;
        }
        progress(None);
        let Ok(entries) = fs::read_dir(&p) else {
            skipped += 1;
            continue;
        };
        for entry in entries {
            let Ok(e) = entry else {
                skipped += 1;
                continue;
            };
            let name = e.file_name();
            if name == ".git" {
                if valid(&p) {
                    progress(Some(&p));
                    list.push(p.clone());
                } else {
                    skipped += 1;
                }
                continue;
            }
            match e.file_type() {
                Ok(t) if t.is_dir() && !excluded.contains(&name) => folders.push_back(e.path()),
                Err(_) => skipped += 1,
                _ => (),
            }
        }
    }
    list.sort();
    (list, skipped)
}
#[derive(Clone, Copy, PartialEq)]
enum SyncAction {
    Fetch,
    Pull,
    Push,
}
impl SyncAction {
    fn label(self) -> &'static str {
        match self {
            Self::Fetch => "Fetch",
            Self::Pull => "Pull",
            Self::Push => "Push",
        }
    }
}
const PULL_ARGS: [&str; 4] = ["pull", "--ff-only", "--no-rebase", "--no-autostash"];
fn run(p: &Path, push: bool) -> (bool, String) {
    if !valid(p) {
        return (false, "Repository unavailable. Refresh the list.".into());
    }
    let mut cmd = git(p);
    if push {
        cmd.arg("push");
    } else {
        cmd.args(PULL_ARGS);
    }
    askpass::configure(&mut cmd);
    let result = cmd.output();
    if let Ok(o) = &result {
        askpass::observe(&o.stderr)
    }
    match result {
        Ok(o) => (
            o.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
            .trim()
            .into(),
        ),
        Err(e) => (false, e.to_string()),
    }
}
fn output(p: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = git(p);
    if args.first() == Some(&"fetch") {
        askpass::configure(&mut cmd);
    }
    let o = cmd.args(args).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        askpass::observe(&o.stderr)
    }
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim_end().to_string())
}
#[derive(PartialEq, Debug)]
enum Plan {
    Push,
    Commit(String),
    Skip(String),
}
fn plan(p: &Path, d: &Defaults) -> Result<Plan, String> {
    if !valid(p) {
        return Err("Repository unavailable".into());
    }
    if !output(p, &["rev-list", "-1", "@{upstream}..HEAD"])?.is_empty() {
        return Ok(Plan::Push);
    }
    let files = output(p, &["status", "--porcelain=v1", "--untracked-files=all"])?;
    if files.is_empty() {
        return Ok(Plan::Skip("No changes".into()));
    }
    if d.title.trim().is_empty() {
        return Err("Set a default commit title first".into());
    }
    if !output(p, &["rev-list", "-1", "HEAD..@{upstream}"])?.is_empty() {
        return Err("Pull upstream changes first".into());
    }
    for marker in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
    ] {
        if p.join(output(p, &["rev-parse", "--git-path", marker])?)
            .exists()
        {
            return Err("Finish the pending Git operation first".into());
        }
    }
    if files
        .lines()
        .any(|l| l.starts_with("?? ") && l.ends_with('/'))
    {
        return Err("Review nested untracked repositories first".into());
    }
    Ok(Plan::Commit(files))
}
type Review = BTreeMap<PathBuf, Result<Plan, String>>;
fn execute(p: &Path, d: &Defaults, approved: &Result<Plan, String>) -> Result<String, String> {
    if &plan(p, d) != approved {
        return Err("Repository state changed. Review again.".into());
    }
    let mut log = String::new();
    match approved.as_ref().map_err(Clone::clone)? {
        Plan::Skip(msg) => return Ok(msg.clone()),
        Plan::Commit(_) => {
            output(p, &["add", "-A"])?;
            let info = inspect(p, false).ok();
            let title = desk::expand(d.title.trim(), p, info.as_ref());
            let body = desk::expand(d.body.trim(), p, info.as_ref());
            let mut args = vec!["commit", "-m", title.as_str()];
            if !d.body.trim().is_empty() {
                args.extend(["-m", body.as_str()])
            }
            log = output(p, &args)?;
            log.push('\n');
        }
        Plan::Push => (),
    }
    let (ok, msg) = run(p, true);
    log.push_str(&msg);
    if ok {
        Ok(log)
    } else {
        Err(log)
    }
}
#[derive(Default)]
struct RepoStatus {
    conflicts: bool,
    branch: String,
    changed: usize,
    upstream: Option<String>,
    counts: Option<(usize, usize)>,
    fetch_error: Option<String>,
}

fn inspect(p: &Path, fetch: bool) -> Result<RepoStatus, String> {
    if !valid(p) {
        return Err("Repository unavailable".into());
    }
    inspect_checkout(p, fetch)
}

fn inspect_checkout(p: &Path, fetch: bool) -> Result<RepoStatus, String> {
    let mut info = RepoStatus::default();
    if fetch && !output(p, &["remote"])?.is_empty() {
        info.fetch_error = output(p, &["fetch", "--no-tags", "--no-recurse-submodules"]).err();
    }
    let status = output(
        p,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--ahead-behind",
            "--untracked-files=all",
        ],
    )?;
    for line in status.lines() {
        if let Some(name) = line.strip_prefix("# branch.head ") {
            info.branch = if name == "(detached)" {
                "Detached HEAD".into()
            } else {
                name.into()
            };
        } else if let Some(name) = line.strip_prefix("# branch.upstream ") {
            info.upstream = Some(name.into());
        } else if let Some(ab) = line.strip_prefix("# branch.ab +") {
            info.counts = ab
                .split_once(" -")
                .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
        } else if !line.starts_with('#') {
            info.conflicts |= line.starts_with("u ");
            info.changed += 1;
        }
    }
    Ok(info)
}
fn show_status(ui: &mut egui::Ui, status: Option<&Result<RepoStatus, String>>) {
    ui.horizontal_wrapped(|ui| {
        ui.add_space(24.);
        match status {
            None => {
                ui.weak("Checking status…");
            }
            Some(Err(e)) => {
                ui.colored_label(Color32::LIGHT_RED, "Status unavailable")
                    .on_hover_text(e);
            }
            Some(Ok(info)) => {
                ui.label(format!("{} changed", info.changed))
                    .on_hover_text("Staged, unstaged and untracked files");
                if let Some(upstream) = &info.upstream {
                    let text = match info.counts {
                        Some((a, b)) => format!("{a} ahead   {b} behind"),
                        None => "Counts unavailable".into(),
                    };
                    ui.label(text).on_hover_text(upstream);
                } else {
                    ui.weak("No upstream");
                }
                if let Some(error) = &info.fetch_error {
                    ui.colored_label(Color32::GOLD, "Fetch failed · cached")
                        .on_hover_text(error);
                }
            }
        }
    });
}

enum Event {
    DeletePreview(Result<repositories::Preview, String>),
    Deleted(Result<PathBuf, String>),
    Catalog(Result<providers::Catalog, String>),
    ProviderReviews(Result<Vec<providers::Card>, String>),
    Cards(Result<Vec<serde_json::Value>, String>),
    Account(String),
    Graph(Result<Vec<tools::Node>, String>),
    Hub(Result<String, String>),
    Organizations(Result<String, String>),
    LocalCopies(library::Copies),
    Created(PathBuf, Option<usize>),
    Overview(PathBuf, Result<RepoStatus, String>, desk::Overview),
    Files(PathBuf, Vec<(String, String)>),
    Status(PathBuf, Result<RepoStatus, String>),
    Review(Review),
    Scanning(usize, Option<PathBuf>),
    Found(Vec<PathBuf>, usize),
    Unavailable(PathBuf, String),
    Running(PathBuf),
    Result(PathBuf, bool, String),
}
#[derive(Default)]
struct Dashboard {
    deletion: Option<repositories::Preview>,
    providers: providers::Session,
    assistant: assistant::Assistant,
    tray_background: bool,
    completion: Option<(String, usize)>,
    pane: changes::Pane,
    nav: interface::Navigation,
    studio: studio::State,
    desk: desk::Desk,
    settings: Settings,
    repos: Vec<PathBuf>,
    unavailable: BTreeMap<PathBuf, String>,
    checking_workspace: bool,
    details: BTreeMap<PathBuf, Result<RepoStatus, String>>,
    results: BTreeMap<PathBuf, (bool, String)>,
    rx: Option<Receiver<Event>>,
    extra: tools::Extra,
    rewrite: tools::Rewrite,
    confirm: Option<Review>,
    category: Option<usize>,
    new_name: String,
    editing: bool,
    status: String,
    error: String,
}
impl Dashboard {
    fn persist(&mut self) {
        self.error = save(&self.settings)
            .err()
            .map(|e| format!("Could not save selections · {e}"))
            .unwrap_or_default()
    }
    fn refresh(&mut self, fetch: bool) {
        self.check_workspace(true, fetch, BTreeSet::new())
    }
    fn check_workspace(&mut self, rescan: bool, fetch: bool, pulls: BTreeSet<PathBuf>) {
        askpass::reset();
        let Some(root) = self.settings.root.clone() else {
            return;
        };
        self.checking_workspace = true;
        let saved = self.settings.saved_paths();
        self.repos = saved.iter().cloned().collect();
        self.unavailable.clear();
        self.details.clear();
        self.results.clear();
        self.status = if rescan {
            "Scanning folders…"
        } else if fetch {
            "Fetching saved repositories…"
        } else {
            "Checking saved repositories…"
        }
        .into();
        self.extra.source.clear();
        self.extra.timer = Some(std::time::Instant::now());
        let workers = self.workers();
        let mut roots = BTreeSet::new();
        if rescan {
            roots.extend(self.settings.prefs.roots.iter().cloned());
            roots.insert(root);
        }
        let background = self.tray_background;
        let exclude = self.settings.prefs.excluded.clone();
        let ignored = self.settings.ignored.clone();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let mut list: Vec<_> = saved.into_iter().collect();
            let mut n = 0;
            let mut visited = 0;
            let mut last_update = std::time::Instant::now();
            for root in roots {
                let (mut found, skipped) = discover(root, &exclude, &ignored, |repo| {
                    if repo.is_none() {
                        visited += 1;
                    }
                    if repo.is_some()
                        || last_update.elapsed() >= std::time::Duration::from_millis(250)
                    {
                        let _ = tx.send(Event::Scanning(visited, repo.map(Path::to_owned)));
                        last_update = std::time::Instant::now();
                    }
                });
                list.append(&mut found);
                n += skipped
            }
            list.sort();
            list.dedup();
            if rescan && tx.send(Event::Found(list.clone(), n)).is_err() {
                return;
            }
            tools::pool(list, workers, PathBuf::clone, |p| {
                if background {
                    askpass::background();
                }
                if let Some(reason) = repositories::unavailable_reason(&p) {
                    let _ = tx.send(Event::Unavailable(p, reason));
                    return;
                }
                if !valid(&p) {
                    let _ = tx.send(Event::Unavailable(
                        p,
                        "Git could not open this checkout. Check the path and permissions.".into(),
                    ));
                    return;
                }
                let auto = pulls.contains(&p);
                let mut status = inspect_checkout(&p, fetch || auto);
                if auto
                    && status.as_ref().is_ok_and(|s| {
                        s.changed == 0
                            && !s.conflicts
                            && s.fetch_error.is_none()
                            && matches!(s.counts, Some((0, 1..)))
                    })
                {
                    let (ok, msg) = run(&p, false);
                    let _ = tx.send(Event::Result(p.clone(), ok, msg));
                    status = inspect(&p, false)
                }
                let _ = tx.send(Event::Status(p, status));
            });
        });
    }
    fn defaults(&self) -> Defaults {
        self.category
            .map(|i| &self.settings.categories[i].defaults)
            .unwrap_or(&self.settings.main)
            .clone()
    }
    fn review(&mut self, paths: Vec<PathBuf>) {
        self.results.clear();
        self.status = "Checking outgoing commits…".into();
        let d = self.defaults();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let review = paths
                .into_iter()
                .map(|p| {
                    let action = plan(&p, &d);
                    (p, action)
                })
                .collect();
            let _ = tx.send(Event::Review(review));
        });
    }
    fn start(&mut self, paths: Vec<PathBuf>, push: bool) {
        self.begin_sync(
            paths,
            if push {
                SyncAction::Push
            } else {
                SyncAction::Pull
            },
            None,
        )
    }
    fn begin_sync(
        &mut self,
        paths: Vec<PathBuf>,
        action: SyncAction,
        tray_defaults: Option<Defaults>,
    ) {
        askpass::reset();
        let background = tray_defaults.is_some();
        self.tray_background = background;
        let d = tray_defaults.unwrap_or_else(|| self.defaults());
        self.completion = Some((action.label().into(), paths.len()));
        let review = self.confirm.take();
        let workers = self.workers();
        let (stop, pause) = self.desk.controls();
        self.results.clear();
        self.status = format!(
            "{} {} repositories…",
            match action {
                SyncAction::Fetch => "Fetching",
                SyncAction::Push => "Pushing",
                SyncAction::Pull => "Pulling",
            },
            paths.len()
        );
        let (tx, rx) = channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            tools::pool(paths, workers, PathBuf::clone, |p| {
                while pause.load(std::sync::atomic::Ordering::Relaxed)
                    && !stop.load(std::sync::atomic::Ordering::Relaxed)
                {
                    thread::sleep(std::time::Duration::from_millis(100))
                }
                if stop.load(std::sync::atomic::Ordering::Relaxed)
                    || tx.send(Event::Running(p.clone())).is_err()
                {
                    return;
                }
                if background {
                    askpass::background();
                }
                let mut state = None;
                let (ok, msg) = if action == SyncAction::Fetch {
                    let info = inspect(&p, true);
                    let result = match &info {
                        Ok(i) => match &i.fetch_error {
                            Some(e) => (false, e.clone()),
                            None => (true, "Tracking status refreshed".into()),
                        },
                        Err(e) => (false, e.clone()),
                    };
                    state = Some(info);
                    result
                } else if action == SyncAction::Push {
                    let approved = review.as_ref().and_then(|r| r.get(&p));
                    let automatic;
                    let selected = match approved {
                        Some(a) => a,
                        None if background => {
                            automatic = plan(&p, &d);
                            &automatic
                        }
                        None => return,
                    };
                    match execute(&p, &d, selected) {
                        Ok(m) => (true, m),
                        Err(m) => (false, m),
                    }
                } else {
                    run(&p, false)
                };
                let _ = tx.send(Event::Status(
                    p.clone(),
                    state.unwrap_or_else(|| inspect(&p, false)),
                ));
                let _ = tx.send(Event::Files(p.clone(), desk::changes(&p)));
                let _ = tx.send(Event::Result(p, ok, msg));
            });
        });
    }
    fn poll(&mut self, ctx: &egui::Context) {
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(Event::DeletePreview(result)) => {
                    self.status.clear();
                    match result {
                        Ok(preview) => self.deletion = Some(preview),
                        Err(e) => self.error = e,
                    }
                }
                Ok(Event::Deleted(result)) => match result {
                    Ok(path) => {
                        self.forget_tree(&path);
                        self.persist();
                        self.status = format!("Sent {} to Trash", path.display());
                    }
                    Err(e) => self.error = e,
                },
                Ok(Event::Cards(result)) => {
                    self.studio.outstanding = self.studio.outstanding.saturating_sub(1);
                    match result {
                        Ok(rows) => self.studio.github.extend(rows),
                        Err(e) => self.studio.card_errors.push(e),
                    }
                }
                Ok(Event::Account(line)) => {
                    self.extra.login.push_str(&line);
                    self.extra.login.push('\n');
                }
                Ok(Event::Graph(g)) => match g {
                    Ok(nodes) => self.extra.graph = nodes,
                    Err(e) => self.extra.graph_error = Some(e),
                },
                Ok(Event::Status(p, s)) => {
                    if !self.tray_background
                        && self.settings.prefs.notify
                        && s.as_ref().map_or(true, |i| {
                            i.fetch_error.is_some() || i.counts.is_some_and(|(_, b)| b > 0)
                        })
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                            egui::UserAttentionType::Informational,
                        ));
                    }
                    self.details.insert(p, s);
                }
                Ok(Event::ProviderReviews(result)) => self.providers.reviewed(result),
                Ok(Event::Catalog(result)) => match result {
                    Ok(catalog) => {
                        let b = &mut self.desk.browser;
                        b.organizations = catalog
                            .keys()
                            .filter_map(|r| r.rsplit_once('/').map(|(a, _)| a.to_string()))
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect();
                        b.catalog = catalog;
                        b.loaded = true;
                        b.filter_catalog(&mut self.desk.remote);
                        self.status = format!("{} repositories", self.desk.remote.len());
                    }
                    Err(e) => self.desk.browser.failure = e,
                },
                Ok(Event::Organizations(result)) => {
                    library::organizations(result, &mut self.desk.browser)
                }
                Ok(Event::LocalCopies(local)) => {
                    self.desk.browser.indexed(local, &mut self.desk.remote)
                }
                Ok(Event::Created(path, category)) => {
                    if repositories::ignored(&path, &self.settings.ignored) {
                        self.desk.browser.bulk = false;
                        continue;
                    }
                    if let Some(key) = self.desk.browser.single.clone().or_else(|| {
                        self.desk
                            .remote
                            .keys()
                            .find(|repo| {
                                library::folder_name(repo)
                                    .is_some_and(|name| path.file_name() == Some(name.as_ref()))
                            })
                            .cloned()
                    }) {
                        self.desk
                            .browser
                            .local
                            .entry(key.to_ascii_lowercase())
                            .or_default()
                            .insert(path.clone());
                        if let Some(checked) = self.desk.remote.get_mut(&key) {
                            *checked = false;
                        }
                    }
                    library::register(&mut self.settings, path, category);
                    // A single clone becomes the selected local copy immediately.
                    self.desk.browser.bulk = false;
                }
                Ok(Event::Hub(result)) => match result {
                    Ok(names) => {
                        self.desk.browser.loaded = true;
                        self.desk.remote = names
                            .lines()
                            .filter(|repo| library::repo_name(repo).is_some())
                            .map(|repo| (repo.into(), false))
                            .collect();
                        self.status = format!("{} repositories", self.desk.remote.len());
                    }
                    Err(e) => self.desk.browser.failure = e,
                },
                Ok(Event::Overview(p, status, view)) => {
                    if self.desk.paths == [p.clone()] {
                        self.desk.overview = Some(view);
                    }
                    self.details.insert(p, status);
                }
                Ok(Event::Files(p, files)) => {
                    if self.desk.paths == [p] {
                        self.pane.text = None;
                        self.desk.files = files
                    }
                }
                Ok(Event::Review(r)) => {
                    self.confirm = Some(r);
                    self.status = "Review push".into()
                }
                Ok(Event::Scanning(count, path)) => {
                    if let Some(path) = path {
                        self.settings.include_discovered(&path);
                        if let Err(index) = self.repos.binary_search(&path) {
                            self.repos.insert(index, path);
                        }
                    }
                    self.status = format!(
                        "Scanning · {count} folders · {} repositories",
                        self.repos.len()
                    );
                }
                Ok(Event::Unavailable(path, reason)) => {
                    self.repos.retain(|p| p != &path);
                    self.details.remove(&path);
                    self.unavailable.insert(path, reason);
                }
                Ok(Event::Found(list, n)) => {
                    self.settings
                        .repositories
                        .get_or_insert_with(BTreeSet::new)
                        .extend(list.iter().cloned());
                    self.persist();
                    self.repos = list;
                    self.status = if n == 0 {
                        "Repositories found".into()
                    } else {
                        format!("Skipped {n} inaccessible entries or invalid repositories")
                    }
                }
                Ok(Event::Running(p)) => {
                    self.extra.running.insert(p);
                }
                Ok(Event::Result(p, ok, msg)) => {
                    self.extra.running.remove(&p);
                    self.pane.tab.clear();
                    self.desk.branches.loaded = false;
                    if self.desk.paths == [p.clone()] {
                        self.pane.text = None;
                        if self.pane.committing {
                            if ok || msg.lines().any(|l| l == "git push") {
                                self.pane.drafts.remove(&p);
                                let defaults = self.defaults();
                                self.pane.title = defaults.title;
                                self.pane.body = defaults.body;
                            }
                            self.pane.committing = false;
                        }
                        if !ok {
                            self.error = desk::clean(&msg)
                                .lines()
                                .last()
                                .unwrap_or("Git operation failed")
                                .to_string()
                        }
                    }
                    self.extra.source.clear();
                    self.studio.loaded.clear();
                    let msg = desk::clean(&msg);
                    let line = format!(
                        "{}  {}  {}",
                        if ok { "OK" } else { "Failed" },
                        p.display(),
                        self.status
                    );
                    let log = &mut self.settings.prefs.log;
                    log.push(line.chars().take(256).collect());
                    if log.len() > 500 {
                        log.remove(0);
                    }
                    if !self.desk.page.is_empty() {
                        self.desk.report.push_str(&format!(
                            "\n{} · {}\n{}\n",
                            p.display(),
                            if ok { "Success" } else { "Failed" },
                            msg
                        ));
                    }
                    self.results.insert(p, (ok, msg));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                    break;
                }
                Err(_) => {
                    self.rx = None;
                    if self.checking_workspace {
                        self.checking_workspace = false;
                        self.status = format!(
                            "{} available · {} unavailable",
                            self.repos.len(),
                            self.unavailable.len()
                        );
                    }
                    self.extra.running.clear();
                    self.tray_background = false;
                    if !self.results.is_empty() {
                        self.persist();
                        let failed = self.results.values().filter(|v| !v.0).count();
                        self.status = format!(
                            "{} succeeded   /   {failed} failed",
                            self.results.len() - failed
                        )
                    }
                    if let Some((verb, total)) = self.completion.take() {
                        self.status = tray::summary(&verb, total, &self.results);
                        tray::notify(self.status.clone());
                    }
                }
            }
        }
    }
}
const GREEN: Color32 = Color32::from_rgb(107, 225, 181);
impl eframe::App for Dashboard {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        if self.deletion.is_some() {
            self.delete_dialog(ctx);
        }
        if self.rx.is_none() && self.desk.discover {
            self.desk.discover = false;
            if self.results.values().any(|r| r.0) {
                self.check_workspace(false, false, BTreeSet::new())
            }
        }
        let unlocked = self.rx.is_none()
            && self.deletion.is_none()
            && self.confirm.is_none()
            && self.desk.pending.is_empty()
            && self.desk.conflict.is_none();
        if self.settings.prefs.light == ctx.style().visuals.dark_mode {
            ctx.set_visuals(if self.settings.prefs.light {
                egui::Visuals::light()
            } else {
                egui::Visuals::dark()
            });
        }
        self.tick(ctx, unlocked);
        if !self.studio.quit {
            self.schedule(ctx, unlocked && self.rx.is_none());
        }
        let unlocked = unlocked && !self.studio.quit;
        let layout = self.settings.prefs.options.layout.clone();
        let zoom = if layout.scale == 0 {
            1.
        } else {
            layout.scale.clamp(80, 160) as f32 / 100.
        };
        if (ctx.zoom_factor() - zoom).abs() > 0.01 {
            ctx.set_zoom_factor(zoom)
        }
        let [r, g, b] = layout.accent;
        let color = if layout.accent == [0; 3] {
            if self.settings.prefs.light {
                egui::Visuals::light()
            } else {
                egui::Visuals::dark()
            }
            .selection
            .bg_fill
        } else {
            Color32::from_rgb(r, g, b)
        };
        if ctx.style().visuals.selection.bg_fill != color {
            ctx.style_mut(|s| s.visuals.selection.bg_fill = color)
        }

        let unlocked = unlocked && self.rx.is_none();
        self.toolbar(ctx, unlocked);
        let unlocked = unlocked && self.rx.is_none();
        if !self.desk.page.is_empty() {
            egui::CentralPanel::default().show(ctx, |ui| self.desk_ui(ui));
            self.ai_dialog(ctx);
            return;
        }
        if !layout.hide {
            (if layout.right {
                egui::SidePanel::right("categories")
            } else {
                egui::SidePanel::left("categories")
            })
            .default_width(185.)
            .width_range(155.0..=280.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("sidebar")
                    .show(ui, |ui| {
                        ui.add_enabled_ui(unlocked, |ui| {
                            ui.add_space(10.);
                            ui.label(RichText::new("WORKSPACE").small().strong().weak());
                            ui.add_space(4.);
                            for (key, name) in [
                                ("All", "All repositories"),
                                ("Favorites", "Favorites"),
                                ("Modified", "Local changes"),
                                ("Ahead", "Ready to push"),
                                ("Behind", "Needs pull"),
                                ("Conflicts", "Conflicts"),
                                ("Failed", "Errors"),
                            ] {
                                let count = self
                                    .repos
                                    .iter()
                                    .filter(|p| {
                                        desk::matches_filter(
                                            key,
                                            self.details.get(*p).and_then(|i| i.as_ref().ok()),
                                            self.settings.prefs.favorites.contains(*p),
                                            self.results.get(*p).is_some_and(|r| !r.0),
                                        )
                                    })
                                    .count();
                                let current = &self.settings.prefs.filter;
                                let active = self.category.is_none()
                                    && (key == current || key == "All" && current.is_empty());
                                ui.horizontal(|ui| {
                                    if ui.selectable_label(active, name).clicked() {
                                        self.category = None;
                                        self.nav.selected_only = false;
                                        self.settings.prefs.filter = key.into();
                                        self.settings.prefs.query.clear();
                                        self.editing = false;
                                        self.persist()
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(count.to_string()).monospace().color(
                                                    if count > 0 && key == "Conflicts" {
                                                        Color32::LIGHT_RED
                                                    } else {
                                                        ui.visuals().text_color()
                                                    },
                                                ),
                                            );
                                        },
                                    );
                                });
                            }
                            ui.add_space(8.);
                            ui.separator();
                            ui.add_space(8.);
                            ui.label(RichText::new("CATEGORIES").weak().small().strong());
                            egui::ScrollArea::vertical()
                                .max_height((ui.available_height() - 90.).max(42.))
                                .show(ui, |ui| {
                                    for (i, c) in self.settings.categories.iter().enumerate() {
                                        let row = ui.selectable_label(
                                            self.category == Some(i),
                                            format!("{}   {}", c.name, c.count(&self.repos)),
                                        );
                                        if row.clicked()
                                            || (unlocked
                                                && row.contains_pointer()
                                                && ui.input(|input| {
                                                    input.raw.dropped_files.iter().any(|f| {
                                                        f.path.as_ref().is_some_and(|p| p.is_dir())
                                                    })
                                                }))
                                        {
                                            self.category = Some(i);
                                            self.settings.prefs.query.clear();
                                            self.settings.prefs.filter.clear();
                                            self.nav.selected_only = false;
                                            self.editing = false
                                        }
                                    }
                                });
                            ui.separator();
                            let entry = ui.add(
                                egui::TextEdit::singleline(&mut self.new_name)
                                    .desired_width(ui.available_width())
                                    .hint_text("New category"),
                            );
                            let available = !self.new_name.trim().is_empty()
                                && !self
                                    .settings
                                    .categories
                                    .iter()
                                    .any(|c| c.name.eq_ignore_ascii_case(self.new_name.trim()));
                            if ui
                                .add_enabled(available, egui::Button::new("+ Add category"))
                                .clicked()
                                || (available
                                    && entry.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            {
                                self.category = Some(self.settings.categories.len());
                                self.nav.member_query.clear();
                                self.nav.members_only = false;
                                self.nav.anchor = None;
                                self.editing = true;
                                self.settings.categories.push(Category {
                                    name: std::mem::take(&mut self.new_name).trim().into(),
                                    ..Default::default()
                                });
                                self.persist()
                            }
                        })
                    });
            });
        }
        let mut visible = self.repos.clone();
        egui::CentralPanel::default().show(ctx, |ui| self.panel(ui, unlocked, &mut visible));
    }
}
impl Dashboard {
    fn panel(&mut self, ui: &mut egui::Ui, unlocked: bool, visible: &mut Vec<PathBuf>) {
        ui.spacing_mut().item_spacing = egui::vec2(
            9.,
            if self.settings.prefs.options.layout.compact {
                2.
            } else {
                10.
            },
        );
        ui.spacing_mut().button_padding = egui::vec2(10., 5.);
        ui.add_space(8.);
        ui.add_enabled_ui(unlocked, |ui| {
            if self.confirm.is_some() {
                return;
            }
            let mut folders = Vec::new();
            if unlocked {
                folders = ui.input(|i| {
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| f.path.clone())
                        .filter(|p| p.is_dir())
                        .collect()
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Repositories").size(22.).strong());
                if self.settings.root.is_none() {
                    if ui.button("Choose folder").clicked() {
                        folders = rfd::FileDialog::new().pick_folders().unwrap_or_default();
                    }
                } else {
                    ui.menu_button("Folders", |ui| {
                        let label = if self.category.is_some() {
                            "Add folders to category…"
                        } else {
                            "Add folders…"
                        };
                        if ui.button(label).clicked() {
                            folders = rfd::FileDialog::new().pick_folders().unwrap_or_default();
                            ui.close_menu();
                        }
                        if ui.button("Rescan folders").clicked() {
                            self.refresh(true);
                            ui.close_menu();
                        }
                        if ui.button("Change workspace folder…").clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                if let Some(old) = self.settings.root.replace(p.clone()) {
                                    if self
                                        .settings
                                        .categories
                                        .iter()
                                        .any(|c| c.folders.contains(&old))
                                    {
                                        self.settings.prefs.roots.insert(old);
                                    }
                                }
                                self.settings.prefs.roots.remove(&p);
                                visible.clear();
                                self.persist();
                                self.refresh(false);
                            }
                            ui.close_menu();
                        }
                    })
                    .response
                    .on_hover_text("Drop folders here to discover repositories");
                }
                if ui
                    .add_enabled(
                        !self.repos.is_empty() || !self.unavailable.is_empty(),
                        egui::Button::new("Fetch all"),
                    )
                    .on_hover_text("Fetch saved repositories without scanning folders")
                    .clicked()
                {
                    self.check_workspace(false, true, BTreeSet::new());
                }
            });
            if !folders.is_empty() {
                self.settings.add_folders(folders, self.category);
                self.settings.prefs.filter.clear();
                self.settings.prefs.query.clear();
                self.nav.selected_only = false;
                self.persist();
                self.refresh(false);
                return;
            }
            let Some(root) = self.settings.root.clone() else {
                return;
            };
            ui.add(
                egui::Label::new(RichText::new(root.display().to_string()).weak().small())
                    .truncate(),
            )
            .on_hover_text(root.display().to_string());
            let mut dirty = false;

            if let Some(i) = self.category {
                let mut clone_here = false;
                let c = &mut self.settings.categories[i];
                ui.horizontal_wrapped(|ui| {
                    if self.editing {
                        dirty |= ui.text_edit_singleline(&mut c.name).changed()
                    } else {
                        ui.heading(&c.name);
                    }
                    if ui
                        .button(if self.editing {
                            "Done"
                        } else {
                            "Edit category"
                        })
                        .clicked()
                    {
                        self.nav.member_query.clear();
                        self.nav.members_only = false;
                        self.nav.anchor = None;
                        self.editing = !self.editing
                    }
                    if !self.editing && ui.button("Clone into category…").clicked() {
                        clone_here = true;
                    }
                });
                if self.editing {
                    ui.weak("Drop folders here to add their repositories on each scan.");
                    egui::ScrollArea::vertical()
                        .id_salt("linked folders")
                        .max_height(100.)
                        .show(ui, |ui| {
                            c.folders.retain(|folder| {
                                let unlink = ui
                                    .horizontal(|ui| {
                                        let clicked = ui
                                            .small_button("Unlink")
                                            .on_hover_text(
                                                "Keep current members and workspace folder",
                                            )
                                            .clicked();
                                        ui.add(
                                            egui::Label::new(folder.display().to_string())
                                                .truncate(),
                                        )
                                        .on_hover_text(folder.display().to_string());
                                        clicked
                                    })
                                    .inner;
                                dirty |= unlink;
                                !unlink
                            });
                        });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.nav.member_query)
                                .hint_text("Search all repositories"),
                        );
                        ui.checkbox(&mut self.nav.members_only, "Members only");
                        let query = self.nav.member_query.trim().to_lowercase();
                        visible.retain(|p| {
                            (!self.nav.members_only || c.members.contains(p))
                                && p.to_string_lossy().to_lowercase().contains(&query)
                        });
                        ui.label(format!(
                            "{} shown · {} members",
                            visible.len(),
                            c.count(&self.repos)
                        ));
                        if ui.button("Add shown").clicked() {
                            for p in visible.iter() {
                                c.set_member(p, true);
                            }
                            dirty = true;
                        }
                        if ui.button("Remove shown").clicked() {
                            for p in visible.iter() {
                                c.set_member(p, false);
                            }
                            dirty = true;
                        }
                    });
                    ui.weak("Check a repository to include it. Membership saves immediately.");
                    if dirty {
                        self.persist()
                    }
                    let mut remove = false;
                    ui.menu_button("Delete category…", |ui| {
                        ui.label("Repositories on disk will be kept.");
                        if ui.button("Confirm deletion").clicked() {
                            remove = true;
                            ui.close_menu();
                        }
                    });
                    if remove {
                        self.settings.categories.remove(i);
                        self.category = None;
                        self.nav.selected_only = false;
                        self.settings.prefs.filter.clear();
                        self.settings.prefs.query.clear();
                        self.editing = false;
                        self.persist();
                        return;
                    }
                    return;
                }
                visible.retain(|p| c.members.contains(p));
                if clone_here {
                    self.open_desk(vec![], "GitHub browser");
                    return;
                }
            }
            let d = if let Some(i) = self.category {
                &mut self.settings.categories[i].defaults
            } else {
                &mut self.settings.main
            };
            ui.collapsing("Commit defaults", |ui| {
                dirty |= ui
                    .add(egui::TextEdit::singleline(&mut d.title).hint_text("Commit title"))
                    .changed();
                dirty |= ui
                    .add(
                        egui::TextEdit::multiline(&mut d.body)
                            .desired_rows(2)
                            .hint_text("Message (optional)"),
                    )
                    .changed();
            });
            if dirty {
                self.persist()
            }
            self.filters(ui, visible);
            let chosen: Vec<_> = visible
                .iter()
                .filter(|p| self.settings.selected.contains(*p))
                .cloned()
                .collect();
            self.batch_bar(ui, visible, &chosen);
        });
        if !self.error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &self.error);
        }
        ui.separator();
        if let Some(paths) = &self.confirm {
            ui.label(format!(
                    "Review {} repositories. New commits include all changes and untracked, non-ignored files.",
                    paths.len()
                ));
            egui::ScrollArea::vertical()
                .max_height(180.)
                .show(ui, |ui| {
                    let d = self.defaults();
                    for (p, action) in paths {
                        ui.monospace(p.display().to_string());
                        match action {
                            Ok(Plan::Push) => {
                                ui.label("Push existing commits");
                            }
                            Ok(Plan::Commit(files)) => {
                                ui.colored_label(
                                    GREEN,
                                    format!("Commit and push · {}\n{}", d.title, d.body),
                                );
                                ui.monospace(files);
                            }
                            Ok(Plan::Skip(m)) => {
                                ui.weak(m);
                            }
                            Err(m) => {
                                ui.colored_label(Color32::LIGHT_RED, m);
                            }
                        }
                    }
                });
            let keys = paths.keys().cloned().collect();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = None
                } else if ui.button("Confirm push").clicked() {
                    let paths = keys;
                    self.start(paths, true)
                }
            });
            return;
        }
        let ready = unlocked && self.rx.is_none();
        if self.unavailable_rows(ui, ready) && visible.is_empty() {
            return;
        }
        self.rows(ui, visible, ready);
    }
}
fn main() -> eframe::Result<()> {
    if std::env::args_os().nth(1).is_some_and(|v| v == "--mcp") {
        mcp::serve();
        return Ok(());
    }
    askpass::dispatch();
    let hidden = std::env::args_os().skip(1).any(|a| a == startup::FLAG);
    let Some(instance) = instance::Instance::acquire(config().parent().unwrap(), hidden)
        .map_err(|e| eframe::Error::AppCreation(Box::new(e)))?
    else {
        return Ok(());
    };
    let listener = instance.request_listener();
    let mut app = Dashboard::default();
    match git(Path::new(".")).arg("--version").output() {
        Err(e) => app.error = format!("Git unavailable · {e}"),
        Ok(_) => match fs::read(config()) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(s) => app.settings = s,
                Err(e) => app.error = e.to_string(),
            },
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => app.error = e.to_string(),
            _ => (),
        },
    }
    if app.settings.prefs.options.repo.is_empty() {
        app.settings.prefs.options.repo = option_env!("ILMEK_RELEASE_REPO")
            .unwrap_or("guraysenova/Ilmek")
            .into();
        app.settings.prefs.options.key = option_env!("ILMEK_PUBLIC_KEY").unwrap_or_default().into();
    }
    app.studio.login = startup::enabled();
    app.settings
        .prefs
        .options
        .configure_tray(hidden || app.studio.login);
    app.start_workspace();
    eframe::run_native(
        "Ilmek",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_visible(!hidden)
                .with_active(!hidden)
                .with_icon(crate::tray::icon())
                .with_inner_size([1160., 760.])
                .with_min_inner_size([700., 510.]),
            // Native Wayland cannot hide a mapped window. Prefer XWayland when available.
            #[cfg(target_os = "linux")]
            event_loop_builder: Some(Box::new(|builder| {
                use winit::platform::x11::EventLoopBuilderExtX11;
                if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
                    builder.with_x11();
                }
            })),
            #[cfg(target_os = "macos")]
            event_loop_builder: Some(Box::new(move |builder| {
                use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
                if hidden {
                    builder
                        .with_activation_policy(ActivationPolicy::Accessory)
                        .with_activate_ignoring_other_apps(false);
                }
            })),
            ..Default::default()
        },
        Box::new(move |cc| {
            interface::configure_fonts(&cc.egui_ctx);
            listener(cc.egui_ctx.clone());
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removed_member_stays_out_after_rescan_and_reload() {
        let mut settings = Settings::default();
        settings.categories.push(Category::default());
        let root = std::env::temp_dir().join("category");
        settings.add_folders(vec![root.clone()], Some(0));
        let repos: Vec<_> = (0..18).map(|i| root.join(i.to_string())).collect();
        for p in &repos {
            settings.include_discovered(p);
        }
        settings.categories[0].set_member(&repos[0], false);
        let mut restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        for p in &repos {
            restored.include_discovered(p);
        }
        let c = &mut restored.categories[0];
        c.members.insert(root.join("offline"));
        assert_eq!(c.count(&repos), 17);
        c.set_member(&repos[0], true);
        assert_eq!(c.count(&repos), 18);
        assert!(c.excluded_members.is_empty());
    }

    #[test]
    fn category_folders_survive_reload_and_match_nested_repositories() {
        let mut settings: Settings = serde_json::from_str(r#"{"categories":[{"name":"Work","members":["manual"],"defaults":{"title":"","body":""}}]}"#).unwrap();
        let base = std::env::temp_dir().join(format!("ilmek-category-{}", std::process::id()));
        let folder = base.join("work");
        let repo = folder.join("nested/project");
        fs::create_dir_all(&repo).unwrap();
        output(&repo, &["init"]).unwrap();
        settings.add_folders(vec![base.join("other")], None);
        settings.add_folders(vec![folder.clone(), folder.clone()], Some(0));
        let mut restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(restored.prefs.roots, BTreeSet::from([folder.clone()]));
        for path in scan(folder).0 {
            restored.include_discovered(&path);
        }
        restored.include_discovered(&base.join("work-other/project"));
        assert_eq!(
            restored.categories[0].members,
            BTreeSet::from([repo, PathBuf::from("manual")])
        );
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn discovery_reports_shallow_matches_before_finishing() {
        let root = std::env::temp_dir().join(format!("ilmek-progress-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let repo = root.join("project");
        fs::create_dir(&repo).unwrap();
        output(&repo, &["init"]).unwrap();
        fs::create_dir_all(repo.join("build/deep")).unwrap();
        let mut events = vec![];
        let found = discover(root.clone(), "", &BTreeSet::new(), |p| {
            events.push(p.map(Path::to_owned))
        });
        assert_eq!(events, vec![None, None, Some(repo.clone()), None, None]);
        assert_eq!(found, (vec![repo], 0));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn refresh_and_sync() {
        let base = std::env::temp_dir().join(format!("dashboard-test-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let exec = |p: &Path, args: &[&str]| {
            let o = git(p)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.org",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(o.status.success(), "{:?}", o);
        };
        exec(&base, &["init", "--bare", "remote.git"]);
        exec(&base, &["clone", "remote.git", "group/a"]);
        let a = base.join("group/a");
        let b = base.join("group/b");
        assert_eq!(scan(base.clone()).0, vec![a.clone()]);
        exec(&a, &["commit", "--allow-empty", "-m", "first"]);
        exec(&a, &["push", "-u", "origin", "HEAD"]);
        exec(&base, &["clone", "remote.git", "group/b"]);
        exec(&a, &["commit", "--allow-empty", "-m", "second"]);
        let d = Defaults {
            title: "Third".into(),
            body: "Details".into(),
        };
        fs::write(a.join("example"), "content").unwrap();
        let info = inspect(&a, false).unwrap();
        assert_eq!(info.changed, 1);
        assert_eq!(info.counts, Some((1, 0)));
        assert_eq!(
            info.branch,
            output(&a, &["branch", "--show-current"]).unwrap()
        );
        assert_eq!(plan(&a, &d), Ok(Plan::Push));
        assert!(run(&a, true).0);
        exec(&a, &["config", "user.name", "Test"]);
        exec(&a, &["config", "user.email", "test@example.org"]);
        let action = plan(&a, &d);
        assert!(matches!(action, Ok(Plan::Commit(_))));
        execute(&a, &d, &action).unwrap();
        assert_eq!(
            output(&a, &["log", "-1", "--format=%B"]).unwrap(),
            "Third\n\nDetails"
        );
        assert_eq!(inspect(&b, true).unwrap().counts, Some((0, 2)));
        let result = run(&b, false);
        assert_eq!(inspect(&b, false).unwrap().counts, Some((0, 0)));
        assert!(result.0, "{:?}", result);
        exec(&b, &["init", "nested"]);
        assert_eq!(
            scan(base.clone()).0,
            vec![a.clone(), b.clone(), b.join("nested")]
        );
        let settings = Settings {
            root: Some(base.clone()),
            selected: BTreeSet::from([a.clone()]),
            ..Default::default()
        };
        let restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert!(restored.selected.contains(&a));
        fs::remove_dir_all(&b).unwrap();
        assert_eq!(scan(base.clone()).0, vec![a]);
        fs::remove_dir_all(base).unwrap();
    }
}

#[test]
fn ilmek_settings_are_scoped_to_the_app() {
    let root = Path::new("config");
    assert_eq!(
        settings_path(root),
        root.join("Ilmek").join("settings.json")
    );
}
