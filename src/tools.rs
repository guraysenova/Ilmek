use super::*;
use std::{
    io::{BufRead, BufReader},
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

pub fn pool<T: Send>(
    items: Vec<T>,
    limit: usize,
    key: impl Fn(&T) -> PathBuf,
    run: impl Fn(T) + Sync,
) {
    let mut groups: BTreeMap<PathBuf, Vec<T>> = BTreeMap::new();
    for item in items {
        let p = key(&item);
        let common = if p.join(".git").is_file() {
            output(&p, &["rev-parse", "--git-common-dir"])
                .ok()
                .map(|d| p.join(d))
        } else {
            None
        };
        let dir = common.unwrap_or_else(|| p.join(".git"));
        let dir = dir.canonicalize().unwrap_or(dir);
        groups.entry(dir).or_default().push(item);
    }
    let queue = Mutex::new(groups.into_values());
    thread::scope(|s| {
        for _ in 0..limit.clamp(1, 8) {
            s.spawn(|| loop {
                let group = queue.lock().unwrap().next();
                let Some(group) = group else { break };
                for item in group {
                    run(item)
                }
            });
        }
    });
}
#[derive(Default)]
pub struct Extra {
    pub graph: Vec<Node>,
    pub graph_error: Option<String>,
    pub graph_filtered: bool,
    pub source: PathBuf,
    pub find: String,
    pub selected: String,
    pub(crate) jump: Option<(PathBuf, String)>,
    detail: review::HistoryLoad<review::Commit>,
    pub(crate) expanded: bool,
    pub login: String,
    pub account: String,
    pub timer: Option<Instant>,
    pub focused: bool,
    pub running: BTreeSet<PathBuf>,
    pub since: String,
    pub author: String,
    pub branch: String,
    pub depth: usize,
}
#[derive(Default)]
pub struct Node {
    hash: String,
    subject: String,
    refs: String,
    author: String,
    date: String,
    lane: usize,
    edges: Vec<(usize, usize, bool)>,
}
pub fn layout(log: &str) -> Vec<Node> {
    let mut lanes = Vec::<&str>::new();
    let mut nodes = vec![];
    for line in log.lines() {
        let parts = line.splitn(6, '\x1f');
        let Ok([hash, parents, date, author, refs, subject]) =
            <[&str; 6]>::try_from(parts.collect::<Vec<_>>())
        else {
            continue;
        };
        let lane = lanes.iter().position(|h| *h == hash).unwrap_or(lanes.len());
        let mut node = Node {
            hash: hash.into(),
            date: date.into(),
            author: author.into(),
            refs: refs.into(),
            subject: subject.into(),
            lane,
            ..Default::default()
        };
        let old = lanes.clone();
        if lane < lanes.len() {
            lanes.remove(lane);
        }
        for (i, parent) in parents.split_whitespace().enumerate() {
            if !lanes.contains(&parent) {
                lanes.insert((lane + i).min(lanes.len()), parent)
            }
        }
        for (i, h) in old.iter().enumerate() {
            if i != lane {
                node.edges
                    .push((i, lanes.iter().position(|v| v == h).unwrap(), false))
            }
        }
        for parent in parents.split_whitespace() {
            node.edges
                .push((lane, lanes.iter().position(|v| *v == parent).unwrap(), true))
        }
        nodes.push(node);
    }
    nodes
}
fn gh_program(candidates: impl IntoIterator<Item = PathBuf>) -> PathBuf {
    candidates
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
        .unwrap_or_else(|| "gh".into())
}

pub fn github_cli() -> Command {
    let local = dirs::home_dir().map(|home| {
        home.join(".local/bin")
            .join(format!("gh{}", std::env::consts::EXE_SUFFIX))
    });
    let candidates = std::env::var_os("ILMEK_GH_PATH")
        .map(PathBuf::from)
        .into_iter()
        .chain(local);
    // A desktop process can inherit an old PATH after the Windows installer runs.
    #[cfg(windows)]
    let path = std::env::var_os("PATH").unwrap_or_default();
    #[cfg(windows)]
    let candidates = candidates
        .chain(std::env::split_paths(&path).map(|dir| dir.join("gh.exe")))
        .chain(
            ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(std::env::var_os)
                .map(|dir| PathBuf::from(dir).join("GitHub CLI/gh.exe")),
        );
    let c = Command::new(gh_program(candidates));
    #[cfg(windows)]
    let c = {
        use std::os::windows::process::CommandExt;
        let mut c = c;
        c.creation_flags(0x08000000);
        c
    };
    c
}

pub fn gh() -> Command {
    let mut c = github_cli();
    c.env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .stdin(Stdio::null());
    c
}
// gh auth status --json can exit successfully with no login or an invalid account.
fn saved_account_status(rows: &str) -> &'static str {
    let mut any = false;
    for row in rows.lines().filter(|r| !r.trim().is_empty()) {
        any = true;
        let mut fields = row.split('\t');
        if fields.next().is_some_and(|login| !login.is_empty()) && fields.next() == Some("true") {
            return match fields.next() {
                Some("success") => "Signed in to github.com.",
                Some("timeout") => "GitHub timed out. Check your connection and try again.",
                Some("refresh_expired") => "GitHub sign-in expired. Choose Browser sign-in.",
                _ => {
                    "GitHub could not verify the active account. Check your connection and sign-in."
                }
            };
        }
    }
    if any {
        "No active github.com account. Switch accounts or choose Browser sign-in."
    } else {
        "No saved github.com login found. Choose Browser sign-in and finish authorization in your browser."
    }
}

fn check_accounts() -> String {
    let mut cmd = gh();
    let exe = cmd.get_program().to_string_lossy().into_owned();
    let var_path = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let config = var_path("GH_CONFIG_DIR")
        .or_else(|| var_path("XDG_CONFIG_HOME").map(|p| p.join("gh")))
        .or_else(|| {
            if cfg!(windows) {
                var_path("APPDATA").map(|p| p.join("GitHub CLI"))
            } else {
                None
            }
        })
        .or_else(|| dirs::home_dir().map(|p| p.join(".config/gh")));
    let mut lines = vec![format!("CLI · {exe}")];
    if let Some(dir) = config {
        lines.push(format!("Config · {}", dir.display()));
    }
    let result = cmd
        .args([
            "auth",
            "status",
            "--hostname",
            "github.com",
            "--json",
            "hosts",
            "--jq",
            ".hosts[][] | [.login,.active,.state] | @tsv",
        ])
        .output();
    match result {
        Ok(out) if out.status.success() => {
            let rows = String::from_utf8_lossy(&out.stdout);
            lines.extend(rows.lines().map(|r| r.replace('\t', "  ")));
            lines.push(saved_account_status(&rows).into());
        }
        Ok(_) => lines.push(
            concat!(
                "Account check failed. Run gh auth status --hostname github.com ",
                "in your terminal for details."
            )
            .into(),
        ),
        Err(e) => lines.push(format!("Could not start GitHub CLI: {e}")),
    }
    desk::clean(&lines.join("\n"))
}

impl Dashboard {
    pub fn workers(&self) -> usize {
        match self.settings.prefs.workers {
            0 => 4,
            n => n.clamp(1, 8),
        }
    }
    pub fn accounts(&mut self, ui: &mut egui::Ui) {
        ui.weak("github.com");
        ui.add_space(6.);
        ui.separator();
        let mut op = "";
        ui.horizontal_wrapped(|ui| {
            if ui.button("Browser sign-in").clicked() {
                op = "login"
            }
            if ui.button("Check accounts").clicked() {
                op = "status"
            }
            if ui.button("Configure Git").clicked() {
                op = "setup-git"
            }
        });
        ui.collapsing("Switch or sign out", |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.extra.account).hint_text("GitHub username"),
            );
            if !self.extra.account.trim().is_empty() {
                if ui.button("Switch account").clicked() {
                    op = "switch"
                }
                if ui.button("Sign out this account").clicked() {
                    op = "logout"
                }
            }
        });
        if !op.is_empty() {
            let user = self.extra.account.trim().to_string();
            let (tx, rx) = channel();
            self.rx = Some(rx);
            self.extra.login.clear();
            self.status = "GitHub authentication".into();
            thread::spawn(move || {
                if op == "status" {
                    let _ = tx.send(Event::Account(check_accounts()));
                    return;
                }
                let mut cmd = gh();
                cmd.args(["auth", op, "--hostname", "github.com"]);
                match op {
                    "login" => {
                        cmd.args(["--git-protocol", "https", "--web", "--skip-ssh-key"]);
                    }
                    "switch" | "logout" => {
                        cmd.args(["--user", &user]);
                    }
                    _ => (),
                }
                let result = (|| -> std::io::Result<()> {
                    let mut child = cmd.stderr(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
                    let err = child.stderr.take().unwrap();
                    let copy = tx.clone();
                    let reader = thread::spawn(move || {
                        for line in BufReader::new(err).lines().map_while(Result::ok) {
                            let _ = copy.send(Event::Account(desk::clean(&line)));
                        }
                    });
                    let out = child.wait_with_output()?;
                    let _ = reader.join();
                    let _ = tx.send(Event::Account(desk::clean(&String::from_utf8_lossy(
                        &out.stdout,
                    ))));
                    if !out.status.success() {
                        return Err(std::io::Error::other("GitHub CLI command failed"));
                    }
                    if matches!(op, "login" | "switch")
                        && !gh()
                            .args(["auth", "setup-git", "--hostname", "github.com"])
                            .status()?
                            .success()
                    {
                        return Err(std::io::Error::other("Git credential setup failed"));
                    }
                    Ok(())
                })();
                let _ = tx.send(Event::Account(
                    result
                        .map(|_| "Complete".into())
                        .unwrap_or_else(|e| e.to_string()),
                ));
            });
        }
        if !self.extra.login.is_empty() {
            if self.extra.login.starts_with("CLI · ") {
                ui.label(self.extra.login.lines().last().unwrap_or_default());
            } else {
                ui.monospace(&self.extra.login);
            }
        }
        ui.add_space(6.);
        ui.collapsing("Connection details", |ui| {
            if self.extra.login.starts_with("CLI · ") { ui.monospace(&self.extra.login); }
            ui.weak("GitHub CLI manages credentials and may use its configuration file if no secure store is available.");
            ui.hyperlink_to("Install GitHub CLI", "https://cli.github.com/");
        });
        ui.hyperlink_to(
            "Enter device code on GitHub",
            "https://github.com/login/device",
        );
    }
    pub fn graph(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            review::chrome::configure(ui);
            self.history_workspace(ui);
        });
    }
    fn history_workspace(&mut self, ui: &mut egui::Ui) {
        let p = self.desk.paths[0].clone();
        if self.extra.source != p
            || self.extra.jump.is_some()
            || !matches!(self.extra.detail, review::HistoryLoad::Ready(Ok(_)))
        {
            self.extra.expanded = false;
        }
        let width = ui.available_width();
        let height = (ui.available_height() - if self.extra.expanded { 0. } else { 40. }).max(380.);
        let wide = width >= 720.;
        let layout = if wide {
            egui::Layout::left_to_right(egui::Align::Min)
        } else {
            egui::Layout::top_down(egui::Align::Min)
        };
        ui.with_layout(layout, |ui| {
            if !self.extra.expanded {
                let size = if wide {
                    egui::vec2((width * 0.26).clamp(250., 350.), height)
                } else {
                    egui::vec2(width, 258.)
                };
                ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(size.x);
                    egui::Frame::group(ui.style())
                        .fill(ui.visuals().faint_bg_color)
                        .inner_margin(9)
                        .corner_radius(8)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            review::chrome::configure(ui);
                            if wide || width < 500. {
                                egui::ScrollArea::vertical()
                                    .id_salt("history-sidebar")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        self.history_commits(ui);
                                        if !self.extra.selected.is_empty() {
                                            ui.separator();
                                            self.history_files(ui);
                                        }
                                    });
                            } else {
                                ui.columns(2, |cols| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("history-graph")
                                        .auto_shrink([false, false])
                                        .show(&mut cols[0], |ui| self.history_commits(ui));
                                    if !self.extra.selected.is_empty() {
                                        egui::ScrollArea::vertical()
                                            .id_salt("history-files")
                                            .auto_shrink([false, false])
                                            .show(&mut cols[1], |ui| self.history_files(ui));
                                    }
                                });
                            }
                        });
                });
            }
            let e = &mut self.extra;
            if e.selected.is_empty() {
                return;
            }
            ui.allocate_ui_with_layout(
                egui::vec2(
                    ui.available_width(),
                    if wide || e.expanded {
                        height
                    } else {
                        (height - 268.).max(350.)
                    },
                ),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(ui.available_width());
                    if !e.expanded {
                        ui.horizontal_wrapped(|ui| {
                            ui.monospace(&e.selected[..8]);
                            if self.settings.prefs.ai.enabled && ui.button("AI review").clicked() {
                                match output(
                                    &p,
                                    &[
                                        "show",
                                        "--no-color",
                                        "--no-ext-diff",
                                        "--no-textconv",
                                        &e.selected,
                                    ],
                                ) {
                                    Ok(text) => self.assistant.prepare(&p, false, text),
                                    Err(e) => self.error = e,
                                }
                            }
                            ui.menu_button("Commit actions", |ui| {
                                if ui.button("Copy SHA").clicked() {
                                    ui.close_menu();
                                    ui.ctx().copy_text(e.selected.clone());
                                }
                                if ui.button("Use revision in action").clicked() {
                                    e.expanded = false;
                                    self.pane.extra = true;
                                    ui.close_menu();
                                    self.desk.use_revision(e.selected.clone())
                                }
                            });
                            if let Some(node) = e.graph.iter().find(|n| n.hash == e.selected) {
                                let info =
                                    format!("{} · {}  {}", node.author, node.date, node.refs);
                                ui.add(egui::Label::new(RichText::new(&info).weak()).truncate())
                                    .on_hover_text(info);
                            }
                        });
                    }
                    if let review::HistoryLoad::Ready(Ok(commit)) = &mut e.detail {
                        commit.show(ui, &p, &mut self.pane.mode, &mut e.expanded);
                    }
                },
            );
        });
    }
    fn history_commits(&mut self, ui: &mut egui::Ui) {
        let p = self.desk.paths[0].clone();
        let e = &mut self.extra;
        let mut reload = e.source != p;
        let mut more = false;
        ui.vertical(|ui| {
            let search = ui.add(
                review::chrome::field(&mut e.find)
                    .desired_width(f32::INFINITY)
                    .hint_text("Search commit messages"),
            );
            reload |= search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal_wrapped(|ui| {
                let filters = [&e.author, &e.since, &e.branch]
                    .iter()
                    .filter(|value| !value.is_empty())
                    .count();
                ui.menu_button(
                    if filters == 0 {
                        "Filters".into()
                    } else {
                        format!("Filters ({filters})")
                    },
                    |ui| {
                        for (value, hint) in [
                            (&mut e.author, "Author"),
                            (&mut e.since, "Since YYYY-MM-DD"),
                            (&mut e.branch, "Branch or all refs"),
                        ] {
                            ui.add(
                                egui::TextEdit::singleline(value)
                                    .desired_width(200.)
                                    .hint_text(hint),
                            );
                        }
                        if ui.button("Apply filters").clicked() {
                            reload = true;
                            ui.close_menu();
                        }
                    },
                );
                reload |= ui.button("Search").clicked();
                if (filters > 0 || !e.find.is_empty() || e.graph_filtered)
                    && ui.button("Clear filters").clicked()
                {
                    e.find.clear();
                    e.branch.clear();
                    e.author.clear();
                    e.since.clear();
                    reload = true;
                }
                if e.graph.len() >= 300 + e.depth && ui.button("Load older").clicked() {
                    more = true;
                    reload = true;
                }
            });
        });
        if reload && self.rx.is_none() {
            e.depth = if more { e.depth + 300 } else { 0 };
            e.graph_error = None;
            e.graph_filtered = [&e.find, &e.author, &e.since, &e.branch]
                .iter()
                .any(|v| !v.is_empty());
            e.source = p.clone();
            e.graph.clear();
            e.detail = Default::default();
            e.expanded = false;
            e.selected.clear();
            let mut args = vec![
                "log".to_string(),
                "--topo-order".into(),
                "--date=short".into(),
                "--format=%H%x1f%P%x1f%ad%x1f%an%x1f%D%x1f%s".into(),
                format!("-{}", 300 + e.depth),
            ];
            for (flag, value) in [
                ("--grep", &e.find),
                ("--author", &e.author),
                ("--since", &e.since),
            ] {
                if !value.is_empty() {
                    args.push(format!("{flag}={value}"))
                }
            }
            if e.branch.is_empty() {
                args.push("--all".into())
            } else if !e.branch.starts_with('-') {
                args.push(e.branch.clone())
            }
            args.push("--".into());
            let (tx, rx) = channel();
            self.rx = Some(rx);
            self.status = "Loading graph".into();
            let p = p.clone();
            thread::spawn(move || {
                let _ = tx.send(Event::Graph(
                    output(&p, &args.iter().map(String::as_str).collect::<Vec<_>>())
                        .map(|s| layout(&s)),
                ));
            });
        }
        if let Some((root, hash)) = e.jump.take() {
            if root == p {
                e.selected = hash;
                e.detail = Default::default();
                e.expanded = false;
            }
        }
        if e.graph.is_empty() && e.selected.is_empty() {
            if self.rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading commits…");
                });
            } else if let Some(error) = &e.graph_error {
                interface::state_panel(ui, "Could not load history", error);
            } else if e.graph_filtered {
                interface::state_panel(ui,"No matching commits","Clear filters to see all branches, or try a different message, author or date.");
            } else {
                interface::state_panel(ui,"No commits yet","Stage files in Changes and make your first commit. If this repository has a remote, fetch its branches in Branches.");
            }
            return;
        }
        if e.selected.is_empty() {
            e.selected = e.graph[0].hash.clone();
        }
        review::chrome::heading(ui, &format!("Commits · {}", e.graph.len()));
        let height = (ui.available_height() * 0.40).clamp(108., 420.);
        ui.scope(|ui| commit_list(ui, e, height));
    }

    fn history_files(&mut self, ui: &mut egui::Ui) {
        let e = &mut self.extra;
        let path = self.desk.paths[0].clone();
        let hash = e.selected.clone();
        if let Some(commit) = e.detail.get(ui, move || review::Commit::load(&path, &hash)) {
            commit.file_list(ui, &self.desk.paths[0]);
        }
    }
}
fn commit_list(ui: &mut egui::Ui, e: &mut Extra, height: f32) {
    ui.spacing_mut().item_spacing.y = 6.;
    let colors = [
        GREEN,
        Color32::LIGHT_BLUE,
        Color32::GOLD,
        Color32::LIGHT_RED,
        Color32::from_rgb(172, 139, 255),
    ];
    let lanes = e.graph.iter().map(|n| n.lane + 1).max().unwrap_or(1);
    let width = (lanes as f32 * 14. + 11.).min(ui.available_width() * 0.35);
    egui::ScrollArea::vertical()
        .id_salt("commits")
        .max_height(height)
        .show_rows(ui, 52., e.graph.len(), |ui, range| {
            for idx in range {
                let n = &e.graph[idx];
                let (row, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 52.),
                    egui::Sense::click(),
                );
                let selected = e.selected == n.hash;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        selected,
                        &n.subject,
                    )
                });
                if selected || response.hovered() || response.has_focus() {
                    ui.painter().rect_filled(
                        row,
                        5,
                        if selected {
                            ui.visuals().selection.bg_fill
                        } else {
                            ui.visuals().widgets.hovered.bg_fill
                        },
                    );
                }
                let outline = if selected || response.has_focus() {
                    egui::Stroke::new(1.5_f32, crate::interface::accent(ui))
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke
                };
                ui.painter()
                    .rect_stroke(row, 6, outline, egui::StrokeKind::Inside);
                let r = egui::Rect::from_min_size(row.min, egui::vec2(width, 52.));
                let painter = ui
                    .painter()
                    .with_clip_rect(r.expand2(egui::vec2(0., ui.spacing().item_spacing.y)));
                let stride = ((width - 12.) / lanes as f32).min(14.);
                let point = |i: usize, y| egui::pos2(r.left() + 10. + i as f32 * stride, y);
                let mid = r.center().y;
                let top = r.top() - ui.spacing().item_spacing.y * 0.5;
                let bottom = r.bottom() + ui.spacing().item_spacing.y * 0.5;
                for &(a, b, parent) in &n.edges {
                    let color = colors[b % colors.len()];
                    if !parent {
                        painter.line_segment([point(a, top), point(a, mid)], (2., color));
                    }
                    painter.line_segment([point(a, mid), point(b, bottom)], (2., color));
                }
                let col = colors[n.lane % colors.len()];
                if idx > 0 && e.graph[idx - 1].edges.iter().any(|edge| edge.1 == n.lane) {
                    painter.line_segment([point(n.lane, top), point(n.lane, mid)], (2., col));
                }
                painter.circle_filled(point(n.lane, mid), 5., col);
                let text = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                    egui::pos2(r.right(), row.top()),
                    row.max,
                ));
                let fg = if selected {
                    ui.visuals().selection.stroke.color
                } else {
                    ui.visuals().strong_text_color()
                };
                text.text(
                    egui::pos2(r.right(), row.top() + 5.),
                    egui::Align2::LEFT_TOP,
                    &n.subject,
                    egui::TextStyle::Body.resolve(ui.style()),
                    fg,
                );
                text.text(
                    egui::pos2(r.right(), row.top() + 25.),
                    egui::Align2::LEFT_TOP,
                    format!("{} · {} · {}", &n.hash[..8], n.author, n.date),
                    egui::FontId::proportional(12.),
                    if selected {
                        fg
                    } else {
                        ui.visuals().text_color()
                    },
                );
                if response
                    .on_hover_text(format!(
                        "{}\n{} · {}\n{}",
                        n.subject, n.author, n.date, n.refs
                    ))
                    .clicked()
                    && !selected
                {
                    e.selected = n.hash.clone();
                    e.detail = Default::default();
                }
            }
        });
}
impl Dashboard {
    pub fn automation(&mut self, ui: &mut egui::Ui) {
        let workers = self.workers();
        let prefs = &mut self.settings.prefs;
        let mut dirty = false;
        ui.strong("Background checks");
        ui.weak("Startup fetches saved repositories without scanning folders.");
        dirty |= ui
            .checkbox(
                &mut prefs.focus_scan,
                "Refresh local state when the dashboard regains focus",
            )
            .changed();
        dirty |= ui
            .checkbox(
                &mut prefs.notify,
                "Request attention for incoming changes and errors",
            )
            .changed();
        dirty |= ui
            .add(
                egui::Slider::new(&mut prefs.minutes, 0..=120)
                    .text("Minutes between status checks · 0 disables"),
            )
            .changed();
        dirty |= ui
            .checkbox(
                &mut prefs.fetch,
                "Fetch remote changes during scheduled checks",
            )
            .changed();
        ui.separator();
        let total = prefs.auto_pull.len();
        let summary = if total == 0 {
            "Off".into()
        } else if prefs.minutes == 0 {
            format!("{total} configured · paused")
        } else {
            format!("{total} enabled")
        };
        egui::CollapsingHeader::new(format!("Scheduled pulls · {summary}"))
            .id_salt("scheduled-pull-settings")
            .show(ui, |ui| {
                let selected = self
                    .repos
                    .iter()
                    .filter(|p| self.settings.selected.contains(*p))
                    .count();
                ui.label("Pulls only fast-forward clean, tracked branches while Ilmek is running.");
                ui.weak("Reviews and conflict editing pause automatic pulls.");
                ui.label("Replacing the list includes checked repositories hidden by filters.");
                if selected == 0 {
                    ui.weak("Check repositories in the list to schedule pulls.");
                } else if ui
                    .button(format!("Use {selected} checked repositories"))
                    .clicked()
                {
                    prefs.auto_pull = self
                        .repos
                        .iter()
                        .filter(|p| self.settings.selected.contains(*p))
                        .cloned()
                        .collect();
                    dirty = true;
                }
                if !prefs.auto_pull.is_empty() && ui.button("Disable all scheduled pulls").clicked()
                {
                    prefs.auto_pull.clear();
                    dirty = true;
                }
                for p in &prefs.auto_pull {
                    ui.monospace(p.display().to_string());
                }
            });
        ui.collapsing("Performance", |ui| {
            let mut value = workers;
            if ui
                .add(egui::Slider::new(&mut value, 1..=8).text("Concurrent repositories"))
                .changed()
            {
                prefs.workers = value;
                dirty = true;
            }
        });
        if dirty {
            self.persist()
        }
    }
    pub fn schedule(&mut self, ctx: &egui::Context, unlocked: bool) {
        let focus = ctx.input(|i| i.focused);
        let regained = focus && !self.extra.focused;
        self.extra.focused = focus;
        if !unlocked || !self.settings.has_workspace() || self.editing {
            return;
        }
        let prefs = &self.settings.prefs;
        if prefs.minutes > 0 {
            ctx.request_repaint_after(Duration::from_secs(3));
            if self
                .extra
                .timer
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60 * prefs.minutes as u64))
            {
                let pulls = prefs.auto_pull.clone();
                self.check_workspace(false, prefs.fetch, pulls);
                return;
            }
        }
        if regained && prefs.focus_scan {
            self.check_workspace(false, false, BTreeSet::new())
        }
    }
}

#[derive(Default)]
pub struct Rewrite {
    count: usize,
    root: PathBuf,
    head: String,
    rows: Vec<(String, String, String)>,
}
pub fn rewrite(p: &Path, head: &str, todo: &str) -> Result<String, String> {
    if output(p, &["rev-parse", "HEAD"])? != head
        || !output(p, &["status", "--porcelain"])?.is_empty()
    {
        return Err("HEAD or working tree changed".into());
    }
    let n = todo.lines().count();
    if n == 0 || n > 100 {
        return Err("Invalid commit range".into());
    }
    let base = format!("HEAD~{n}");
    let range = format!("{base}..HEAD");
    let expected = output(p, &["rev-list", &range])?;
    let mut hashes = BTreeSet::new();
    let mut kept = false;
    for line in todo.lines() {
        let Some((op, hash)) = line.split_once(' ') else {
            return Err("Invalid row".into());
        };
        if !matches!(op, "pick" | "edit" | "drop" | "fixup" | "squash")
            || (!kept && matches!(op, "fixup" | "squash"))
            || !hashes.insert(hash)
        {
            return Err("Invalid rebase order".into());
        }
        kept |= op != "drop"
    }
    if !kept || hashes != expected.lines().collect() {
        return Err("Select a linear range and retain at least one commit".into());
    }
    let backup = format!(
        "dashboard/backup-{}-{}",
        &head[..8],
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    );
    output(p, &["branch", &backup, head])?;
    let o = git(p)
        .env("DASHBOARD_SEQUENCE", todo)
        .env(
            "GIT_SEQUENCE_EDITOR",
            r#"sh -c 'printf "%s\n" "$DASHBOARD_SEQUENCE" > "$1"' dashboard"#,
        )
        .env("GIT_EDITOR", "true")
        .args(["rebase", "-i", &base])
        .output()
        .map_err(|e| e.to_string())?;
    let report = format!(
        "Backup branch {backup}\n{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    if o.status.success() {
        Ok(report)
    } else {
        Err(report)
    }
}
impl Dashboard {
    pub fn rebase_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.desk.paths[0].clone();
        ui.collapsing("Interactive rebase",|ui|{
let r=&mut self.rewrite;
if r.root!=p{*r=Rewrite{count:3,root:p.clone(),..Default::default()}}
ui.label("Rewrite local history, oldest first. A recovery branch is created before starting. Edit pauses for an amend. Continue or abort in Conflicts.");
ui.add(egui::Slider::new(&mut r.count,1..=100).text("Recent commits"));
if ui.button("Load commits").clicked(){
r.rows.clear();
let range=format!("HEAD~{}..HEAD",r.count);
match output(&p,&["log","--reverse","--format=%H %s",&range]){
Ok(log)if log.lines().count()==r.count=>{
r.head=output(&p,&["rev-parse","HEAD"]).unwrap_or_default();
r.rows=log.lines().filter_map(|s|s.split_once(' ').map(|(h,title)|("pick".into(),h.into(),title.into()))).collect()
}
_=>self.error="Choose a shorter linear range excluding the root commit".into()
}
}
for i in 0..r.rows.len(){
ui.horizontal(|ui|{
if ui.small_button("↑").clicked()&&i>0{r.rows.swap(i,i-1)}
if ui.small_button("↓").clicked()&&i+1<r.rows.len(){r.rows.swap(i,i+1)}
let(op,h,title)=&mut r.rows[i];
egui::ComboBox::from_id_salt(("operation",i)).selected_text(op.as_str()).show_ui(ui,|ui|for name in ["pick","edit","drop","squash","fixup"]{ui.selectable_value(op,name.to_string(),name);});
ui.label(format!("{} {title}",&h[..8]));
});
}
if !r.rows.is_empty()&&ui.button("Review history rewrite").clicked(){
let todo=r.rows.iter().map(|(op,h,_)|format!("{op} {h}")).collect::<Vec<_>>().join("\n");
self.desk.pending=vec![(p,vec![vec!["dashboard".into(),"rebase".into(),r.head.clone(),todo]])]
}
});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn github_cli_status_requires_a_verified_active_account() {
        assert!(saved_account_status("").contains("No saved"));
        assert!(saved_account_status("alice\tfalse\tsuccess").contains("No active"));
        assert!(saved_account_status("alice\ttrue\terror").contains("could not verify"));
        assert!(saved_account_status("alice\ttrue\ttimeout").contains("timed out"));
        assert!(saved_account_status("alice\ttrue\trefresh_expired").contains("expired"));
        assert!(
            saved_account_status("alice\tfalse\terror\nbob\ttrue\tsuccess\n")
                .starts_with("Signed in")
        );
    }

    #[test]
    fn github_cli_uses_installed_executable_before_path_fallback() {
        let exe = std::env::current_exe().unwrap();
        let missing = exe.join("missing");
        assert_eq!(
            gh_program([PathBuf::from("gh.exe"), missing.clone(), exe.clone()]),
            exe
        );
        assert_eq!(gh_program([missing]), PathBuf::from("gh"));
    }
    #[cfg(windows)]
    #[test]
    fn github_cli_prefers_custom_install_to_standard_location() {
        let root = std::env::temp_dir().join(format!("ilmek-cli-{}", std::process::id()));
        let custom = root.join("Custom location/gh.exe");
        let standard = root.join("GitHub CLI/gh.exe");
        for file in [&custom, &standard] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, []).unwrap();
        }
        assert_eq!(gh_program([custom.clone(), standard.clone()]), custom);
        fs::remove_file(&custom).unwrap();
        assert_eq!(gh_program([custom, standard.clone()]), standard);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn stacked_history_keeps_the_preview_above_the_file_list_and_restores_it() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let run = |args: &[&str]| output(p, args).unwrap();
        run(&["init"]);
        fs::write(p.join("sample.txt"), "Sample").unwrap();
        run(&["add", "sample.txt"]);
        run(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-m",
            "First draft",
        ]);
        let hash = run(&["rev-parse", "HEAD"]);
        let mut app = Dashboard::default();
        app.desk.page = "History".into();
        app.desk.paths.push(p.to_owned());
        app.extra.source = p.to_owned();
        app.extra.selected = hash.clone();
        app.extra.graph.push(Node {
            hash: hash.clone(),
            subject: "First draft".into(),
            ..Default::default()
        });
        app.extra.detail = review::HistoryLoad::Ready(Ok(review::Commit::load(p, &hash).unwrap()));
        let ctx = egui::Context::default();
        for expanded in [false, true, false] {
            app.extra.expanded = expanded;
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1440., 900.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
                },
            );
            let label = |name: &str| {
                frame.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => Some(t.pos),
                    _ => None,
                })
            };
            let file = label("sample.txt").unwrap();
            if expanded {
                assert!(label("Show commits").is_some());
                assert!(label("Changed files · 1").is_none());
                assert!(label("Search commit messages").is_none());
                assert!(file.x < 200.);
            } else {
                let commits = label("Commits · 1").unwrap();
                let files = label("Changed files · 1").unwrap();
                assert!(commits.y < files.y && (commits.x - files.x).abs() < 2.);
                assert!(file.x > files.x + 200. && file.y < files.y);
                assert!(label("Expand preview").is_some());
            }
        }
    }
    #[test]
    fn graph_merge() {
        let log = [
            "aaaaaaaa|bbbbbbbb cccccccc|today|a|main|merge",
            "bbbbbbbb|dddddddd|today|b||left",
            "cccccccc|dddddddd|today|c||right",
            "dddddddd||today|d||base",
        ]
        .join("\n")
        .replace('|', "\x1f");
        let g = layout(&log);
        assert_eq!(g.len(), 4);
        assert_eq!(g[0].edges.len(), 2);
        assert_eq!(g[2].edges[0].0, 0);
        assert_eq!(g[2].lane, 1);
        assert!(g[3].edges.is_empty());
    }
    #[test]
    fn workers() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let count = AtomicUsize::new(0);
        let locks = [
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            AtomicUsize::new(0),
        ];
        pool(
            vec![0usize, 1, 2, 0, 1, 2],
            2,
            |i| PathBuf::from(i.to_string()),
            |i| {
                assert_eq!(locks[i].fetch_add(1, SeqCst), 0);
                peak.fetch_max(active.fetch_add(1, SeqCst) + 1, SeqCst);
                thread::sleep(Duration::from_millis(40));
                active.fetch_sub(1, SeqCst);
                locks[i].fetch_sub(1, SeqCst);
                count.fetch_add(1, SeqCst);
            },
        );
        assert_eq!(peak.load(SeqCst), 2);
        assert_eq!(count.load(SeqCst), 6)
    }
    #[test]
    fn history_rewrite() {
        let p = std::env::temp_dir().join(format!("rewrite-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        let run = |args: &[&str]| output(&p, args).unwrap();
        run(&["init", "-b", "main"]);
        run(&["config", "user.name", "Test"]);
        run(&["config", "user.email", "test@example.org"]);
        run(&["config", "commit.gpgsign", "false"]);
        for i in 0..3 {
            fs::write(p.join("file"), i.to_string()).unwrap();
            run(&["add", "file"]);
            run(&["commit", "-m", &i.to_string()]);
        }
        let head = run(&["rev-parse", "HEAD"]);
        let prev = run(&["rev-parse", "HEAD~1"]);
        let todo = format!("pick {prev}\nfixup {head}");
        assert!(rewrite(&p, &prev, &todo).is_err());
        rewrite(&p, &head, &todo).unwrap();
        assert_eq!(run(&["rev-list", "--count", "HEAD"]), "2");
        assert!(run(&["branch", "--list", "dashboard/backup-*"]).contains("backup-"));
        let sibling = p.join("linked");
        run(&["worktree", "add", "-b", "linked", "linked"]);
        let group = Mutex::new(vec![]);
        pool(vec![p.clone(), sibling], 2, PathBuf::clone, |_| {
            group.lock().unwrap().push(thread::current().id())
        });
        let ids = group.lock().unwrap();
        assert_eq!(ids[0], ids[1]);
        fs::remove_dir_all(p).unwrap()
    }
    #[test]
    fn scheduled_status_check() {
        let mut app = Dashboard::default();
        app.settings.prefs.minutes = 1;
        app.settings.root = Some(std::env::temp_dir().join("dashboard-missing-test-root"));
        let ctx = egui::Context::default();
        app.schedule(&ctx, false);
        assert!(app.rx.is_none());
        app.schedule(&ctx, true);
        assert!(app.rx.is_some());
        assert!(app.extra.timer.is_some());
    }
}

#[test]
fn scheduled_pull_preserves_edits() {
    let root = std::env::temp_dir().join(format!("auto-pull-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let upstream = root.join("upstream");
    let clean = root.join("clean");
    let dirty = root.join("dirty");
    let run = |p: &Path, args: &[&str]| output(p, args).unwrap();
    run(&root, &["init", "-b", "main", "upstream"]);
    run(&upstream, &["config", "user.name", "Test"]);
    run(&upstream, &["config", "user.email", "test@example.org"]);
    run(&upstream, &["config", "commit.gpgsign", "false"]);
    fs::write(upstream.join("file"), "one").unwrap();
    run(&upstream, &["add", "file"]);
    run(&upstream, &["commit", "-m", "one"]);
    for name in ["clean", "dirty"] {
        run(&root, &["clone", "upstream", name]);
    }
    fs::write(dirty.join("file"), "local").unwrap();
    fs::write(upstream.join("file"), "two").unwrap();
    run(&upstream, &["commit", "-am", "two"]);
    let mut app = Dashboard::default();
    app.settings.root = Some(root.clone());
    app.settings.prefs.minutes = 1;
    app.settings.prefs.auto_pull = BTreeSet::from([dirty.clone(), clean.clone()]);
    app.settings.repositories = Some(app.settings.prefs.auto_pull.clone());
    app.schedule(&egui::Context::default(), true);
    let events = app.rx.take().unwrap().into_iter().collect::<Vec<_>>();
    assert!(events
        .iter()
        .any(|ev| matches!(ev,Event::Result(p,true,_) if p==&clean)));
    assert!(!events
        .iter()
        .any(|ev| matches!(ev,Event::Result(p,_,_) if p==&dirty)));
    assert_eq!(fs::read_to_string(clean.join("file")).unwrap(), "two");
    assert_eq!(fs::read_to_string(dirty.join("file")).unwrap(), "local");
    fs::remove_dir_all(root).unwrap()
}
