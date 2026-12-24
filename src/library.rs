use super::*;
use egui::Ui;
#[derive(Default)]
pub struct Browser {
    pub catalog: providers::Catalog,
    pub owner: String,
    pub local: Copies,
    pub scope: Scope,
    pub checked_local: BTreeSet<PathBuf>,
    pub organizations: Vec<String>,
    pub org_error: String,
    pub load: bool,
    pub manual: bool,
    pub destination: Option<PathBuf>,
    pub category: Option<usize>,
    pub new_category: String,
    pub single: Option<String>,
    pub folder: String,
    pub bulk: bool,
    pub loaded: bool,
    pub failure: String,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    #[default]
    All,
    Cloned,
    Missing,
}
impl Scope {
    fn matches(self, local: bool) -> bool {
        self == Self::All || (self == Self::Cloned) == local
    }
}

impl desk::Prefs {
    fn remember_destination(&mut self, owner: &str, destination: Option<PathBuf>) {
        let key = owner.trim().to_ascii_lowercase();
        if let Some(path) = destination {
            self.clone_destinations.insert(key, path);
        } else {
            self.clone_destinations.remove(&key);
        }
    }
    fn saved_destination(&self, owner: &str) -> Option<PathBuf> {
        self.clone_destinations
            .get(&owner.trim().to_ascii_lowercase())
            .cloned()
    }
}

impl Browser {
    pub fn filter_catalog(&self, remote: &mut BTreeMap<String, bool>) {
        *remote = self
            .catalog
            .keys()
            .filter(|r| {
                self.owner.is_empty() || r.rsplit_once('/').is_some_and(|(o, _)| o == self.owner)
            })
            .map(|r| (r.clone(), false))
            .collect()
    }
    fn visible(&self, repo: &str, query: &str) -> bool {
        let key = repo.to_ascii_lowercase();
        self.scope.matches(self.local.contains_key(&key)) && key.contains(query)
    }
    fn visible_copies(&self, remote: &BTreeMap<String, bool>, query: &str) -> BTreeSet<PathBuf> {
        remote
            .keys()
            .filter(|r| self.visible(r, query))
            .filter_map(|repo| self.local.get(&repo.to_ascii_lowercase()))
            .flatten()
            .cloned()
            .collect()
    }
    fn check_paths(&mut self, paths: &BTreeSet<PathBuf>, checked: bool) {
        if checked {
            self.checked_local.extend(paths.iter().cloned());
        } else {
            self.checked_local.retain(|p| !paths.contains(p));
        }
    }
}

pub type Copies = BTreeMap<String, BTreeSet<PathBuf>>;

// Keep only owner/name, never remote URLs that could contain credentials.
pub fn github_key(remote: &str) -> Option<String> {
    let url = remote.trim().to_ascii_lowercase();
    let url = url.split(['?', '#']).next()?;
    let (host, path) = if let Some((scheme, rest)) = url.split_once("://") {
        if !matches!(scheme, "https" | "http" | "git" | "ssh" | "git+ssh") {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?.split(':').next()?;
        (host, path)
    } else {
        let (authority, path) = url.split_once(':')?;
        if authority.contains('/') {
            return None;
        }
        (authority.rsplit('@').next()?, path)
    };
    if !matches!(host, "github.com" | "ssh.github.com" | "www.github.com") {
        return None;
    }
    let path = path.trim_matches('/');
    let key = path.strip_suffix(".git").unwrap_or(path);
    repo_name(key)?;
    Some(key.into())
}

fn identities(path: &Path, profile: Option<&providers::Profile>) -> BTreeSet<String> {
    if !path.join(".git").exists() {
        return Default::default();
    }
    let Ok(out) = git(path).env("LC_ALL", "C").args(["remote", "-v"]).output() else {
        return Default::default();
    };
    if !out.status.success() {
        return Default::default();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let fetch: Vec<_> = text
        .lines()
        .filter_map(|l| l.strip_suffix(" (fetch)")?.split_once('\t'))
        .collect();
    // A fork's upstream is not another clone of the parent repository.
    let origin = fetch.iter().any(|(name, _)| *name == "origin");
    fetch
        .into_iter()
        .filter(|(name, _)| !origin || *name == "origin")
        .filter_map(|(_, url)| profile.map_or_else(|| github_key(url), |p| p.local_key(url)))
        .collect()
}

fn index_copies(
    roots: BTreeSet<PathBuf>,
    mut paths: BTreeSet<PathBuf>,
    exclude: String,
    ignored: BTreeSet<PathBuf>,
    workers: usize,
    profile: Option<providers::Profile>,
) -> Copies {
    paths.retain(|p| !repositories::ignored(p, &ignored));
    for root in roots {
        paths.extend(scan_root(root, &exclude, &ignored).0);
    }
    let copies = std::sync::Mutex::new(Copies::new());
    tools::pool(
        paths.into_iter().collect(),
        workers,
        PathBuf::clone,
        |path| {
            for key in identities(&path, profile.as_ref()) {
                copies
                    .lock()
                    .unwrap()
                    .entry(key)
                    .or_default()
                    .insert(path.clone());
            }
        },
    );
    copies.into_inner().unwrap()
}

impl Browser {
    pub fn indexed(&mut self, local: Copies, remote: &mut BTreeMap<String, bool>) {
        for (name, selected) in remote {
            if local.contains_key(&name.to_ascii_lowercase()) {
                *selected = false;
            }
        }
        let available: BTreeSet<_> = local.values().flatten().collect();
        self.checked_local.retain(|p| available.contains(p));
        self.local = local;
    }
}

impl Dashboard {
    fn scan_copies(&self, tx: std::sync::mpsc::Sender<Event>) {
        let mut roots = self.settings.prefs.roots.clone();
        roots.extend(self.settings.root.clone());
        roots.extend(self.desk.browser.destination.clone());
        let mut paths: BTreeSet<_> = self.repos.iter().cloned().collect();
        paths.extend(self.settings.prefs.tabs.iter().cloned());
        paths.extend(self.settings.selected.iter().cloned());
        paths.extend(
            self.settings
                .categories
                .iter()
                .flat_map(|c| c.members.iter().cloned()),
        );
        paths.extend(self.desk.browser.local.values().flatten().cloned());
        let excluded = self.settings.prefs.excluded.clone();
        let ignored = self.settings.ignored.clone();
        let workers = self.workers();
        let profile = self.settings.prefs.providers.current().cloned();
        thread::spawn(move || {
            let _ = tx.send(Event::LocalCopies(index_copies(
                roots, paths, excluded, ignored, workers, profile,
            )));
        });
    }
    fn include_copy(&mut self, path: &Path) {
        if repositories::ignored(path, &self.settings.ignored) {
            return;
        }
        if !self.repos.iter().any(|p| p == path) {
            register(&mut self.settings, path.to_owned(), None);
            self.repos.push(path.to_owned());
            self.repos.sort();
            self.details.insert(path.to_owned(), inspect(path, false));
            self.persist();
        }
    }
    fn local_actions(&mut self, ui: &mut Ui, repo: &str, paths: &BTreeSet<PathBuf>) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(repo);
            ui.weak(format!("{} local", paths.len()));
            if ui.small_button("Close").clicked() {
                self.desk.browser.single = None;
            }
        });
        for path in paths {
            ui.push_id(path, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut checked = self.desk.browser.checked_local.contains(path);
                    if ui
                        .checkbox(&mut checked, "")
                        .on_hover_text("Select this copy for bulk categories")
                        .changed()
                    {
                        if checked {
                            self.desk.browser.checked_local.insert(path.clone());
                        } else {
                            self.desk.browser.checked_local.remove(path);
                        }
                    }
                    if ui.button("Open repository").clicked() {
                        self.include_copy(path);
                        self.open_desk(vec![path.clone()], "Changes");
                    }
                    ui.menu_button("Categories…", |ui| {
                        self.category_menu(ui, std::slice::from_ref(path))
                    });
                    if ui.button("Show folder").clicked() {
                        desk::folder(path, false)
                    }
                    for c in &self.settings.categories {
                        if c.members.contains(path) {
                            ui.colored_label(interface::accent(ui), &c.name);
                        }
                    }
                });
                ui.monospace(path.display().to_string());
            });
        }
    }
}

fn valid_owner(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('.')
        && !name.eq_ignore_ascii_case(".git")
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
        && Path::new(name).file_name() == Some(name.as_ref())
}
pub fn folder_name(repo: &str) -> Option<&str> {
    repo.rsplit('/').next().filter(|n| valid_name(n))
}
pub fn repo_name(repo: &str) -> Option<&str> {
    repo.split_once('/')
        .filter(|(owner, name)| {
            valid_owner(owner)
                && valid_name(name)
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
        .map(|(_, name)| name)
}
fn api(endpoint: &str, field: &str) -> Result<String, String> {
    let cwd = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    desk::execute_step(
        &cwd,
        &[
            "gh".into(),
            "api".into(),
            "--paginate".into(),
            endpoint.into(),
            "--jq".into(),
            format!(".[].{field}"),
        ],
    )
}
fn query(owner: &str, manual: bool) -> Result<String, String> {
    if owner.is_empty() {
        api("user/repos?affiliation=owner&per_page=100", "full_name")
    } else if !valid_owner(owner) {
        Err("Enter a GitHub username or organization.".into())
    } else if manual {
        let dir = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        desk::execute_step(
            &dir,
            &[
                "gh",
                "repo",
                "list",
                owner,
                "--limit",
                "1000",
                "--json",
                "nameWithOwner",
                "--jq",
                ".[].nameWithOwner",
            ]
            .map(String::from),
        )
    } else {
        api(
            &format!("orgs/{owner}/repos?type=all&per_page=100"),
            "full_name",
        )
    }
}
pub fn organizations(result: Result<String, String>, b: &mut Browser) {
    match result {
        Ok(names) => {
            b.organizations = names
                .lines()
                .filter(|s| valid_owner(s))
                .map(str::to_owned)
                .collect();
            b.organizations.sort_by_key(|s| s.to_lowercase());
            b.organizations.dedup();
            b.org_error.clear();
        }
        Err(e) => {
            b.organizations.clear();
            b.org_error = e;
        }
    }
}
fn assign(categories: &mut Vec<Category>, name: &str, paths: &[PathBuf]) -> usize {
    let name = name.trim();
    let idx = categories
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| {
            categories.push(Category {
                name: name.into(),
                ..Default::default()
            });
            categories.len() - 1
        });
    for path in paths {
        categories[idx].set_member(path, true);
    }
    idx
}
pub fn register(settings: &mut Settings, path: PathBuf, category: Option<usize>) {
    if let Some(root) = settings.root.as_ref() {
        if !std::iter::once(root).chain(&settings.prefs.roots).any(|r| {
            path.strip_prefix(r).is_ok_and(|rel| {
                !rel.iter()
                    .any(|part| settings.prefs.excluded.split(',').any(|x| part == x.trim()))
            })
        }) {
            settings.prefs.roots.insert(path.clone());
        }
    } else {
        settings.root = Some(path.clone());
    }
    settings
        .repositories
        .get_or_insert_with(BTreeSet::new)
        .insert(path.clone());
    if let Some(c) = category.and_then(|i| settings.categories.get_mut(i)) {
        c.set_member(&path, true);
    }
}

impl Dashboard {
    pub fn category_menu(&mut self, ui: &mut Ui, paths: &[PathBuf]) {
        ui.strong(format!("Categories · {} selected", paths.len()));
        let mut dirty = false;
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                for c in &mut self.settings.categories {
                    let count = c.count(paths);
                    let mut all = count == paths.len();
                    let part = count > 0 && !all;
                    if ui
                        .add(egui::Checkbox::new(&mut all, &c.name).indeterminate(part))
                        .changed()
                    {
                        for p in paths {
                            c.set_member(p, all);
                        }
                        dirty = true;
                    }
                }
            });
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut self.nav.category_name)
                .desired_width(175.)
                .hint_text("New category"),
        );
        if ui
            .add_enabled(
                !self.nav.category_name.trim().is_empty(),
                egui::Button::new("Create or add selected"),
            )
            .clicked()
        {
            assign(
                &mut self.settings.categories,
                &self.nav.category_name,
                paths,
            );
            self.nav.category_name.clear();
            dirty = true;
            ui.close_menu();
        }
        if dirty {
            if self.desk.page == "GitHub browser" {
                for path in paths {
                    self.include_copy(path);
                }
            }
            self.persist();
        }
    }
    fn destination(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let b = &mut self.desk.browser;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Clone destination");
            if ui.button("Choose folder…").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    b.destination = Some(p);
                }
            }
            if b.destination.is_some()
                && self.settings.root.is_some()
                && ui.small_button("Use workspace").clicked()
            {
                b.destination = None;
            }
        });
        let root = b.destination.clone().or_else(|| self.settings.root.clone());
        if let Some(path) = &root {
            ui.monospace(path.display().to_string());
            if !path.is_dir() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Folder unavailable. Choose another clone destination.",
                );
            }
        } else {
            ui.weak("Choose the parent folder for your clone.");
        }
        root
    }
    pub fn clone_options(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let root = self.destination(ui);
        self.choose_category(ui, root)
    }
    fn choose_category(&mut self, ui: &mut Ui, root: Option<PathBuf>) -> Option<PathBuf> {
        let b = &mut self.desk.browser;
        let mut created = false;
        ui.horizontal_wrapped(|ui| {
            ui.strong("Category");
            if b.category
                .is_some_and(|i| i >= self.settings.categories.len())
            {
                b.category = None
            }
            egui::ComboBox::from_id_salt("clone-category")
                .selected_text(
                    b.category
                        .map_or("No category", |i| &self.settings.categories[i].name),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut b.category, None, "No category");
                    for (i, c) in self.settings.categories.iter().enumerate() {
                        ui.selectable_value(&mut b.category, Some(i), &c.name);
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut b.new_category)
                    .desired_width(140.)
                    .hint_text("New category"),
            );
            if ui
                .add_enabled(
                    !b.new_category.trim().is_empty(),
                    egui::Button::new("Create"),
                )
                .clicked()
            {
                b.category = Some(assign(&mut self.settings.categories, &b.new_category, &[]));
                b.new_category.clear();
                created = true;
            }
        });
        if created {
            self.persist();
        }
        if !self.desk.browser.new_category.trim().is_empty() {
            ui.weak("Click Create to use the new category, or clear its name.");
            return None;
        }
        root
    }
    fn browse(&mut self, refresh: bool) {
        let b = &mut self.desk.browser;
        let owner = b.owner.trim().to_owned();
        let manual = b.manual;
        let profiles = &self.settings.prefs.providers;
        let saved = self
            .settings
            .prefs
            .saved_destination(&profiles.destination_key(&owner));
        let changed = b.destination != saved;
        b.destination = saved;
        b.checked_local.clear();
        b.scope = Scope::All;
        b.loaded = false;
        b.failure.clear();
        b.single = None;
        b.bulk = false;
        self.desk.remote.clear();
        self.desk.search.clear();
        self.status = "Loading repositories…".into();
        self.error.clear();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        if refresh {
            self.desk.browser.catalog.clear();
        }
        if refresh || changed {
            self.scan_copies(tx.clone());
        }
        if profiles.current().is_some() {
            if refresh {
                self.fetch_catalog(tx);
            } else {
                self.desk.browser.loaded = true;
                self.desk.browser.filter_catalog(&mut self.desk.remote);
            }
            return;
        }
        if refresh {
            let org = tx.clone();
            thread::spawn(move || {
                let _ = org.send(Event::Organizations(api("user/orgs?per_page=100", "login")));
            });
        }
        thread::spawn(move || {
            let _ = tx.send(Event::Hub(query(&owner, manual)));
        });
    }
    pub fn hub(&mut self, ui: &mut Ui) {
        if self.providers.review.is_some() || self.providers.request.is_some() {
            self.provider_reviews(ui, false);
            return;
        }
        let cli = self.settings.prefs.providers.current().is_none();
        let reviews = self
            .settings
            .prefs
            .providers
            .current()
            .is_none_or(|p| p.supports_reviews());
        let mut review = None;
        let mut reload = self.rx.is_none() && std::mem::take(&mut self.desk.browser.load);
        let mut refresh = reload;
        let mut switched = false;
        let previous = self.desk.browser.destination.clone();
        let compact = ui.available_width() < 600.;
        ui.horizontal_wrapped(|ui| {
            switched = self.account_picker(ui);
            if switched {
                return;
            }
            let b = &mut self.desk.browser;
            let label = if b.manual {
                "Other owner"
            } else if b.owner.is_empty() {
                "My repositories"
            } else {
                &b.owner
            };
            egui::ComboBox::from_id_salt("github-owner")
                .selected_text(label)
                .width(165.)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(!b.manual && b.owner.is_empty(), "My repositories")
                        .clicked()
                    {
                        b.owner.clear();
                        b.manual = false;
                        reload = true;
                    }
                    ui.separator();
                    ui.weak(if cli {
                        "Organizations"
                    } else {
                        "Owners and projects"
                    });
                    for org in &b.organizations {
                        if ui
                            .selectable_label(!b.manual && b.owner == *org, org)
                            .clicked()
                        {
                            b.owner = org.clone();
                            b.manual = false;
                            reload = true;
                        }
                    }
                    ui.separator();
                    if cli
                        && ui
                            .selectable_label(b.manual, "Other user or organization…")
                            .clicked()
                    {
                        b.manual = true;
                        b.owner.clear();
                        b.loaded = false;
                        self.desk.remote.clear();
                        b.single = None;
                        b.bulk = false;
                    }
                });
            if b.manual {
                let input = ui.add(
                    egui::TextEdit::singleline(&mut b.owner)
                        .desired_width(145.)
                        .hint_text("GitHub owner"),
                );
                if input.changed() {
                    self.desk.remote.clear();
                    b.single = None;
                    b.loaded = false;
                    b.bulk = false;
                }
                reload |= ui.button("Browse").clicked()
                    || input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
            if ui.button("Refresh").clicked() {
                refresh = true;
                reload = true;
            }
            if !reload && (!b.manual || b.loaded) && self.rx.is_none() && b.failure.is_empty() {
                ui.weak("Clone into");
                let path = b.destination.as_ref().or(self.settings.root.as_ref());
                let text = path
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "Choose folder…".into());
                if ui
                    .add_sized(
                        [if compact { 170. } else { 225. }, 24.],
                        egui::Button::new(if path.is_some() {
                            format!("{text}   ·   Change")
                        } else {
                            text.clone()
                        })
                        .truncate(),
                    )
                    .on_hover_text(format!("{text}\nChoose folder…"))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        b.destination = Some(path);
                    }
                }
                if b.destination.is_some()
                    && self.settings.root.is_some()
                    && ui.small_button("Use workspace").clicked()
                {
                    b.destination = None;
                }
            }
        });
        if switched {
            return;
        }
        let b = &mut self.desk.browser;
        if reload && self.rx.is_none() {
            self.browse(refresh);
            ui.ctx().request_repaint();
            return;
        }
        if !b.org_error.is_empty() {
            ui.weak(
                "Could not list organizations. Check your GitHub login or enter an owner manually.",
            )
            .on_hover_text(&b.org_error);
        }
        if self.rx.is_some() {
            ui.spinner();
            ui.label(&self.status);
            return;
        }
        if !b.failure.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &b.failure);
            if !cli && reviews && ui.button("Account settings…").clicked() {
                self.unlock_active();
                return;
            }
            ui.weak("Check Sign-in & accounts or pick another owner.");
            return;
        }
        if b.manual && !b.loaded {
            return;
        }
        let root = b.destination.clone().or_else(|| self.settings.root.clone());
        if root.as_ref().is_some_and(|path| !path.is_dir()) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Folder unavailable. Choose another clone destination.",
            );
        }
        if previous != self.desk.browser.destination {
            self.settings.prefs.remember_destination(
                &self
                    .settings
                    .prefs
                    .providers
                    .destination_key(&self.desk.browser.owner),
                self.desk.browser.destination.clone(),
            );
            self.persist();
            let (tx, rx) = channel();
            self.rx = Some(rx);
            self.status = "Checking local repositories…".into();
            self.scan_copies(tx);
            ui.ctx().request_repaint();
            return;
        }
        let b = &mut self.desk.browser;
        let local = b.single.as_ref().and_then(|name| {
            b.local
                .get(&name.to_ascii_lowercase())
                .map(|paths| (name.clone(), paths.clone()))
        });
        if let Some((repo, paths)) = local {
            egui::Frame::group(ui.style())
                .fill(ui.visuals().faint_bg_color)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.local_actions(ui, &repo, &paths);
                });
            if self.desk.page != "GitHub browser" {
                return;
            }
        } else if b.single.is_some() || b.bulk {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(
                    b.single
                        .as_ref()
                        .map_or("Clone checked repositories".into(), |name| {
                            format!("Clone {name}")
                        }),
                );
                if ui.small_button("Cancel").clicked() {
                    b.single = None;
                    b.bulk = false;
                }
            });
            if b.single.is_none() && !b.bulk {
                return;
            }
            let destination = self.choose_category(ui, root.clone());
            let d = &mut self.desk;
            if d.browser.single.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Local folder name");
                    ui.text_edit_singleline(&mut d.browser.folder);
                });
            }
            let Some(root) = destination else { return };
            let query = d.search.to_ascii_lowercase();
            let targets: Vec<_> = if let Some(repo) = &d.browser.single {
                vec![(repo.clone(), d.browser.folder.trim().to_owned())]
            } else {
                d.remote
                    .iter()
                    .filter(|(r, v)| {
                        **v && d.browser.visible(r, &query)
                            && !d.browser.local.contains_key(&r.to_ascii_lowercase())
                    })
                    .filter_map(|(r, _)| Some((r.clone(), folder_name(r)?.to_string())))
                    .collect()
            };
            let mut jobs = vec![];
            let mut names = BTreeSet::new();
            for (repo, name) in targets {
                if !names.insert(name.to_lowercase()) {
                    ui.weak("Several repositories would use the same folder. Clone them separately with unique names.");
                    return;
                }
                if !valid_name(&name) {
                    ui.weak("Choose a valid local folder name.");
                    return;
                }
                let path = root.join(&name);
                if path.exists() {
                    ui.weak(format!("Already exists · {}", path.display()));
                    continue;
                }
                if let Some(url) = d.browser.catalog.get(&repo) {
                    ui.monospace(url);
                }
                ui.weak(format!("Clone into {}", path.display()));
                jobs.push((
                    root.clone(),
                    vec![vec![
                        "git".into(),
                        "clone".into(),
                        if cli {
                            format!("https://github.com/{repo}.git")
                        } else {
                            let Some(url) = d.browser.catalog.get(&repo) else {
                                continue;
                            };
                            url.clone()
                        },
                        name,
                    ]],
                ));
            }
            let single = d.browser.single.is_some();
            let label = if single {
                "Clone now".into()
            } else {
                format!("Review clones ({})", jobs.len())
            };
            if ui
                .add_enabled(!jobs.is_empty() && root.is_dir(), egui::Button::new(label))
                .clicked()
            {
                d.pending = jobs;
                if single {
                    d.discover = true;
                    self.run_jobs();
                }
                return;
            }
            ui.separator();
        }
        let b = &mut self.desk.browser;
        let root = root.as_ref();
        let total = self.desk.remote.len();
        let local_count = self
            .desk
            .remote
            .keys()
            .filter(|r| b.local.contains_key(&r.to_ascii_lowercase()))
            .count();
        let old_scope = b.scope;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.desk.search)
                    .hint_text("Search repositories")
                    .desired_width(if compact {
                        155.
                    } else {
                        (ui.available_width() - 315.).max(180.)
                    }),
            );
            ui.selectable_value(&mut b.scope, Scope::All, format!("All  {total}"));
            ui.selectable_value(
                &mut b.scope,
                Scope::Cloned,
                format!("Cloned  {local_count}"),
            );
            ui.selectable_value(
                &mut b.scope,
                Scope::Missing,
                format!("Not cloned  {}", total - local_count),
            );
        });
        if b.scope != old_scope {
            b.single = None;
            b.bulk = false;
        }
        let query = self.desk.search.to_ascii_lowercase();
        let paths = b.visible_copies(&self.desk.remote, &query);
        let selected: Vec<_> = paths.intersection(&b.checked_local).cloned().collect();
        let count = self
            .desk
            .remote
            .iter()
            .filter(|(r, v)| {
                **v && b.visible(r, &query) && !b.local.contains_key(&r.to_ascii_lowercase())
            })
            .count();
        let hidden = b.checked_local.len() - selected.len()
            + self.desk.remote.values().filter(|v| **v).count()
            - count;
        let b = &mut self.desk.browser;
        if b.loaded && self.desk.remote.is_empty() {
            ui.weak("No repositories available for this owner.");
        }
        ui.separator();
        let has_repos = !self.desk.remote.is_empty();
        let list: Vec<_> = self
            .desk
            .remote
            .iter_mut()
            .filter(|(repo, _)| b.visible(repo, &query))
            .collect();
        if b.loaded && list.is_empty() && has_repos {
            ui.weak("No matching repositories.");
        }
        egui::ScrollArea::vertical()
            .id_salt(("gh-list", &b.owner, b.scope))
            .max_height(
                (ui.clip_rect().bottom() - ui.cursor().top() - if compact { 125. } else { 85. })
                    .max(110.),
            )
            .show_rows(ui, 28., list.len(), |ui, range| {
                for (index, (repo, checked)) in list
                    .into_iter()
                    .enumerate()
                    .skip(range.start)
                    .take(range.len())
                {
                    let Some(name) = folder_name(repo) else {
                        continue;
                    };
                    ui.push_id((index, repo.as_str()), |ui| {
                        ui.horizontal(|ui| {
                            let copies = b.local.get(&repo.to_ascii_lowercase());
                            if let Some(paths) = copies {
                                let n = paths.intersection(&b.checked_local).count();
                                let mut all = n == paths.len();
                                if ui
                                    .add(
                                        egui::Checkbox::new(&mut all, "")
                                            .indeterminate(n > 0 && n < paths.len()),
                                    )
                                    .on_hover_text(format!(
                                        "Select all {} local copies for category changes",
                                        paths.len()
                                    ))
                                    .changed()
                                {
                                    if all {
                                        b.checked_local.extend(paths.iter().cloned());
                                    } else {
                                        b.checked_local.retain(|p| !paths.contains(p));
                                    }
                                }
                            } else {
                                ui.checkbox(checked, "");
                            }
                            let width = (ui.available_width()
                                - if compact {
                                    132.
                                } else if reviews {
                                    315.
                                } else {
                                    237.
                                })
                            .max(65.);
                            let open = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(width, 28.),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.set_width(width);
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(repo.as_str())
                                                    .strong()
                                                    .color(interface::accent(ui)),
                                            )
                                            .sense(egui::Sense::click())
                                            .truncate(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(if copies.is_some() {
                                            format!("View local copies of {repo}")
                                        } else {
                                            format!("Clone {repo}")
                                        })
                                        .clicked()
                                    },
                                )
                                .inner;
                            let collision =
                                copies.is_none() && root.is_some_and(|r| r.join(name).exists());
                            if !compact {
                                ui.allocate_ui(egui::vec2(100., 26.), |ui| {
                                    ui.set_width(100.);
                                    if let Some(paths) = copies {
                                        let status = if paths.len() == 1 {
                                            "Cloned".into()
                                        } else {
                                            format!("{} copies", paths.len())
                                        };
                                        ui.colored_label(interface::accent(ui), status)
                                            .on_hover_text(
                                                paths
                                                    .iter()
                                                    .map(|p| p.display().to_string())
                                                    .collect::<Vec<_>>()
                                                    .join("\n"),
                                            );
                                    } else if collision {
                                        ui.colored_label(ui.visuals().warn_fg_color, "Name in use");
                                    } else {
                                        ui.weak("Not cloned");
                                    }
                                });
                                if reviews && ui.button("Reviews").clicked() {
                                    review = Some(repo.clone());
                                }
                            }
                            let label = if copies.is_some() {
                                "Open"
                            } else if compact && collision {
                                "Rename…"
                            } else {
                                "Clone…"
                            };
                            let action = ui
                                .add_sized([73., 25.], egui::Button::new(label))
                                .on_hover_text(if copies.is_some() {
                                    "Open a local copy or manage categories"
                                } else if collision {
                                    "Name in use. Choose a different folder name."
                                } else {
                                    "Review clone destination"
                                })
                                .clicked();
                            ui.menu_button("•••", |ui| {
                                if compact && reviews && ui.button("Reviews").clicked() {
                                    review = Some(repo.clone());
                                    ui.close_menu();
                                }
                                if ui.button("Copy repository name").clicked() {
                                    ui.ctx().copy_text(repo.clone());
                                    ui.close_menu();
                                }
                                if let Some(paths) = copies {
                                    if ui.button("Local copies & categories…").clicked() {
                                        b.single = Some(repo.clone());
                                        b.bulk = false;
                                        ui.close_menu();
                                    }
                                    if paths.len() == 1 && ui.button("Copy local path").clicked() {
                                        ui.ctx().copy_text(
                                            paths.first().unwrap().display().to_string(),
                                        );
                                        ui.close_menu();
                                    }
                                }
                            });
                            if action || open {
                                b.bulk = false;
                                b.single = Some(repo.clone());
                                b.folder = name.into();
                            }
                        })
                    });
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let total_selected = count + selected.len();
            ui.colored_label(interface::accent(ui), format!("{total_selected} selected"));
            if !paths.is_empty() {
                if ui
                    .small_button("Select cloned")
                    .on_hover_text("Check all local copies shown by this filter")
                    .clicked()
                {
                    self.desk.browser.check_paths(&paths, true);
                }
                if !selected.is_empty() {
                    ui.menu_button(format!("Categories… ({})", selected.len()), |ui| {
                        self.category_menu(ui, &selected)
                    })
                    .response
                    .on_hover_text("Manage categories for the checked local folders shown here");
                }
            }
            let b = &mut self.desk.browser;
            if b.scope != Scope::Cloned {
                if ui.small_button("Select missing").clicked() {
                    for (repo, checked) in &mut self.desk.remote {
                        if !b.local.contains_key(&repo.to_ascii_lowercase())
                            && b.visible(repo, &query)
                            && folder_name(repo)
                                .is_some_and(|name| root.is_none_or(|r| !r.join(name).exists()))
                        {
                            *checked = true;
                        }
                    }
                }
            }
            if hidden > 0 {
                ui.weak(format!("{hidden} hidden"))
                    .on_hover_text("Hidden checks are excluded from both actions.");
            }
            if (total_selected + hidden) > 0
                && ui
                    .small_button("Clear")
                    .on_hover_text("Clear all checks, including hidden selections")
                    .clicked()
            {
                b.checked_local.clear();
                self.desk
                    .remote
                    .values_mut()
                    .for_each(|checked| *checked = false);
                b.bulk = false;
            }
            if count == 0 {
                return;
            }
            let clone_selected = |ui: &mut Ui| {
                interface::primary(ui, format!("Clone selected ({count})"))
                    .on_hover_text("Review the selected missing repositories before cloning")
                    .clicked()
            };
            let start = if !compact && ui.available_width() > 180. {
                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    clone_selected,
                )
                .inner
            } else {
                clone_selected(ui)
            };
            if start {
                b.single = None;
                b.bulk = true;
            }
        });
        if let Some(repo) = review {
            self.providers.request = Some(repo);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_browser_excludes_hidden_checks_from_footer() {
        let mut app = Dashboard::default();
        app.desk.page = "GitHub browser".into();
        app.desk.browser.loaded = true;
        app.desk.remote.insert("studio/visible".into(), true);
        app.desk.remote.insert("studio/hidden".into(), true);
        app.desk.search = "visible".into();
        let ctx = egui::Context::default();
        for width in [470., 960.] {
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 650.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.hub(ui));
                },
            );
            for expected in ["Clone selected (1)", "1 hidden"] {
                assert!(frame.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==expected && t.pos.x+t.galley.size().x<=width)),"{width} {expected}");
            }
        }
    }

    #[test]
    fn organization_and_repo_lists() {
        let mut app = Dashboard::default();
        let (tx, rx) = channel();
        app.rx = Some(rx);
        tx.send(Event::Organizations(Ok(
            "Zebra\nAcme\nAcme\n--flag\n".into()
        )))
        .unwrap();
        tx.send(Event::Hub(Ok(
            "Acme/first\nAcme/second.git\nAcme/.github\nAcme/../invalid\nAcme/.git\nAcme/-flag\n"
                .into(),
        )))
        .unwrap();
        drop(tx);
        app.poll(&egui::Context::default());
        assert_eq!(app.desk.browser.organizations, ["Acme", "Zebra"]);
        assert_eq!(app.desk.remote.len(), 3);
        assert!(app.desk.remote.contains_key("Acme/first"));
        assert!(!valid_name("../repo"));
        assert!(!valid_name("C:\\code"));
        assert!(valid_name("my local project"));
    }

    #[test]
    fn membership_and_discovery_persist() {
        let mut settings = Settings::default();
        let root = PathBuf::from("workspace");
        let inside = root.join("local");
        let outside = PathBuf::from("elsewhere").join("clone");
        settings.root = Some(root);
        let i = assign(
            &mut settings.categories,
            " Work ",
            std::slice::from_ref(&inside),
        );
        assert_eq!(assign(&mut settings.categories, "work", &[]), i);
        register(&mut settings, inside.clone(), Some(i));
        register(&mut settings, outside.clone(), Some(i));
        let saved: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(saved.categories.len(), 1);
        assert_eq!(
            saved.categories[i].members,
            BTreeSet::from([inside, outside.clone()])
        );
        assert_eq!(saved.prefs.roots, BTreeSet::from([outside]));
        assert!(saved.selected.is_empty());
    }

    #[test]
    fn clone_batch_only_registers_successful_targets() {
        let dir = std::env::temp_dir().join(format!("dashboard-browse-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        output(&dir, &["init", "--bare", "source.git"]).unwrap();
        fs::create_dir(dir.join("taken")).unwrap();
        let mut app = Dashboard::default();
        let category = assign(&mut app.settings.categories, "New", &[]);
        app.desk.discover = true;
        app.desk.browser.category = Some(category);
        for name in ["one", "taken", "two"] {
            app.desk.pending.push((
                dir.clone(),
                vec![vec![
                    "git".into(),
                    "clone".into(),
                    "source.git".into(),
                    name.into(),
                ]],
            ));
        }
        app.run_jobs();
        let mut results = BTreeMap::new();
        for event in app.rx.take().unwrap() {
            match event {
                Event::Created(path, group) => register(&mut app.settings, path, group),
                Event::Result(path, ok, _) => {
                    results.insert(path, ok);
                }
                _ => (),
            }
        }
        assert_eq!(results.len(), 3);
        assert!(!results[&dir.join("taken")]);
        assert_eq!(
            app.settings.categories[category].members,
            BTreeSet::from([dir.join("one"), dir.join("two")])
        );
        assert_eq!(app.settings.root, Some(dir.join("one")));
        assert!(app.settings.prefs.roots.contains(&dir.join("two")));
        assert!(!dir.join("taken/.git").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod copy_tests {
    use super::*;
    #[test]
    fn remote_names_are_host_scoped_and_case_insensitive() {
        for url in [
            "https://GitHub.com/Team/Project.git/",
            "git@github.com:team/PROJECT.git",
            "ssh://git@ssh.github.com:443/team/project",
            "https://user@example.invalid@github.com/team/project.git?x=1",
            "git://github.com/Team/Project",
        ] {
            assert_eq!(github_key(url).as_deref(), Some("team/project"));
        }
        for url in [
            "https://github.com.example.org/team/project",
            "https://github.com@elsewhere.test/team/project",
            "git@elsewhere:team/project",
            "/tmp/team/project",
            "https://github.com/team/project/issues",
        ] {
            assert_eq!(github_key(url), None);
        }
    }
    #[test]
    fn finds_renamed_and_multiple_copies_across_roots() {
        let root = std::env::temp_dir().join(format!("gd-local-copies-{}", std::process::id()));
        let a = root.join("projects/team/renamed");
        let b = root.join("other/nested/checkout");
        let unrelated = root.join("other/project");
        for (path, remote, url) in [
            (&a, "origin", "git@github.com:Team/project.git"),
            (&b, "custom", "https://github.com/team/PROJECT"),
            (&unrelated, "origin", "https://github.com/other/project.git"),
        ] {
            fs::create_dir_all(path).unwrap();
            output(path, &["init"]).unwrap();
            output(path, &["remote", "add", remote, url]).unwrap();
        }
        output(
            &a,
            &[
                "remote",
                "add",
                "upstream",
                "https://github.com/upstream/project",
            ],
        )
        .unwrap();
        let ignored = index_copies(
            BTreeSet::from([root.join("projects"), a.clone()]),
            BTreeSet::from([a.clone()]),
            String::new(),
            BTreeSet::from([root.join("projects/team")]),
            2,
            None,
        );
        assert!(ignored.is_empty());
        let copies = index_copies(
            BTreeSet::from([root.join("projects"), root.join("other")]),
            BTreeSet::new(),
            String::new(),
            BTreeSet::new(),
            2,
            None,
        );
        assert_eq!(copies["team/project"], BTreeSet::from([a.clone(), b]));
        assert_eq!(copies["other/project"], BTreeSet::from([unrelated]));
        assert!(!copies.contains_key("upstream/project"));
        let mut remote =
            BTreeMap::from([("Team/Project".into(), true), ("new/project".into(), true)]);
        let mut browser = Browser::default();
        browser.indexed(copies, &mut remote);
        assert!(!remote["Team/Project"] && remote["new/project"]);
        output(&a, &["remote", "remove", "origin"]).unwrap();
        assert!(!identities(&a, None).contains("team/project"));
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn successful_custom_folder_clone_switches_to_local_actions() {
    let mut app = Dashboard::default();
    let key = "Team/Project".to_string();
    let path = PathBuf::from("work/custom-name");
    app.desk.browser.single = Some(key.clone());
    app.desk.remote.insert(key.clone(), true);
    let (tx, rx) = channel();
    app.rx = Some(rx);
    tx.send(Event::Created(path.clone(), None)).unwrap();
    drop(tx);
    app.poll(&egui::Context::default());
    assert_eq!(
        app.desk.browser.local["team/project"],
        BTreeSet::from([path])
    );
    assert!(!app.desk.remote[&key]);
    assert_eq!(app.desk.browser.single, Some(key));
}

#[test]
fn filtered_bulk_membership_is_separate_from_clone_selection() {
    let mut b = Browser::default();
    let a = PathBuf::from("checkout");
    let extra = PathBuf::from("copy");
    let other = PathBuf::from("sibling");
    b.local
        .insert("org/one".into(), BTreeSet::from([a.clone(), extra.clone()]));
    b.local
        .insert("org/two".into(), BTreeSet::from([other.clone()]));
    let list = BTreeMap::from([
        ("Org/One".into(), false),
        ("Org/Two".into(), false),
        ("Org/Three".into(), true),
    ]);
    b.scope = Scope::Cloned;
    assert!(!b.visible("Org/Three", ""));
    let visible = b.visible_copies(&list, "");
    b.check_paths(&visible, true);
    assert_eq!(b.checked_local.len(), 3);
    b.checked_local.remove(&extra);
    let mut categories = Vec::new();
    assign(
        &mut categories,
        "Work",
        &b.checked_local.iter().cloned().collect::<Vec<_>>(),
    );
    assert_eq!(categories[0].members, BTreeSet::from([a.clone(), other]));
    assert_eq!(b.visible_copies(&list, "one"), BTreeSet::from([a, extra]));
    b.scope = Scope::Missing;
    assert!(b.visible("Org/Three", ""));
    assert!(b.visible_copies(&list, "").is_empty());
}
#[test]
fn clone_folders_survive_restart_and_reset_per_owner() {
    let mut prefs: desk::Prefs = serde_json::from_str("{}").unwrap();
    prefs.remember_destination("One", Some("first".into()));
    prefs.remember_destination("Two", Some("second".into()));
    prefs.remember_destination("", Some("personal".into()));
    let mut prefs: desk::Prefs =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert_eq!(prefs.saved_destination("ONE"), Some("first".into()));
    prefs.remember_destination("one", None);
    assert_eq!(prefs.saved_destination("One"), None);
    assert_eq!(prefs.saved_destination("two"), Some("second".into()));
    assert_eq!(prefs.saved_destination(""), Some("personal".into()));
}
