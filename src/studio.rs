use super::*;
use chrono::{Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub right: bool,
    pub hide: bool,
    pub compact: bool,
    pub no_path: bool,
    pub no_status: bool,
    pub no_tabs: bool,
    pub scale: u32,
    pub sort: String,
    pub reverse: bool,
    pub accent: [u8; 3],
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    name: String,
    template: String,
    paths: Vec<PathBuf>,
    values: BTreeMap<String, String>,
    days: [bool; 7],
    hour: u32,
    minute: u32,
    every: u32,
    last: i64,
    enabled: bool,
    auto: bool,
    pub waiting: bool,
}
impl Schedule {
    fn timing(&self) -> String {
        if self.every > 0 {
            return format!("Every {} min", self.every);
        }
        let days = match self.days {
            [true, true, true, true, true, false, false] => "Mon – Fri".to_owned(),
            [true, true, true, true, true, true, true] => "Daily".to_owned(),
            _ => ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                .into_iter()
                .zip(self.days)
                .filter_map(|(day, on)| on.then_some(day))
                .collect::<Vec<_>>()
                .join(" "),
        };
        format!("{days} · {:02}:{:02}", self.hour, self.minute)
    }

    fn due(&self, now: chrono::DateTime<Local>) -> bool {
        if !self.enabled || self.waiting || self.last >= now.timestamp() {
            return false;
        }
        if self.every > 0 {
            return now.timestamp().saturating_sub(self.last) >= i64::from(self.every) * 60;
        }
        let elapsed = i64::from(now.hour() * 60 + now.minute())
            - i64::from(self.hour) * 60
            - i64::from(self.minute);
        self.days[now.weekday().num_days_from_monday() as usize]
            && elapsed >= 0
            && self.last < now.timestamp() - elapsed * 60 - i64::from(now.second())
    }
    fn unattended(&self) -> bool {
        self.template.split(" ; ").all(|step| {
            matches!(
                step,
                "git fetch"
                    | "git status --short --branch"
                    | "git branch -avv"
                    | "git stash list"
                    | "git count-objects -vH"
                    | "git fsck"
                    | "git worktree list"
                    | "gh pr list"
                    | "gh issue list"
                    | "gh run list"
            )
        })
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub layout: Layout,
    layouts: BTreeMap<String, Layout>,
    pub schedules: Vec<Schedule>,
    pub tray: bool,
    pub tray_configured: bool,
    pub hide_close: bool,
    pub close_configured: bool,
    pub update: bool,
    pub repo: String,
    pub key: String,
}
#[derive(Default)]
pub struct State {
    layout_name: String,
    draft: Schedule,
    saved_tab: bool,
    schedule_details: Option<usize>,
    pub tray: Option<crate::tray::Native>,
    pub tray_labels: Vec<String>,
    pub quit: bool,
    pub login: bool,
    pub message: String,
    pub update_time: Option<Instant>,
    pub update_rx: Option<Receiver<String>>,
    pub github: Vec<serde_json::Value>,
    pub outstanding: usize,
    pub card_errors: Vec<String>,
    pub topic: String,
    pub query: String,
    pub loaded: PathBuf,
    pub card: String,
}
impl Dashboard {
    pub fn layouts(&mut self, ui: &mut egui::Ui) {
        ui.strong("Repository list");
        let default_sort = if self.settings.prefs.sort {
            "Name"
        } else {
            "Path"
        };
        let opts = &mut self.settings.prefs.options;
        let mut dirty = false;
        let l = &mut opts.layout;
        dirty |= ui.checkbox(&mut l.compact, "Compact rows").changed();
        let mut side = if l.hide {
            "Hidden"
        } else if l.right {
            "Right"
        } else {
            "Left"
        };
        egui::ComboBox::from_label("Sidebar")
            .selected_text(side)
            .show_ui(ui, |ui| {
                for label in ["Left", "Right", "Hidden"] {
                    if ui.selectable_value(&mut side, label, label).changed() {
                        l.hide = side == "Hidden";
                        l.right = side == "Right";
                        dirty = true;
                    }
                }
            });
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("Order by")
                .selected_text(if l.sort.is_empty() {
                    default_sort
                } else {
                    &l.sort
                })
                .show_ui(ui, |ui| {
                    for label in ["Path", "Name", "Branch", "Changes", "Ahead", "Behind"] {
                        dirty |= ui
                            .selectable_value(&mut l.sort, label.into(), label)
                            .changed();
                    }
                });
            dirty |= ui.checkbox(&mut l.reverse, "Reverse").changed();
        });
        ui.collapsing("Visible details", |ui| {
            for (hidden, label) in [
                (&mut l.no_path, "Directory"),
                (&mut l.no_status, "Status line"),
                (&mut l.no_tabs, "Recent tabs"),
            ] {
                let mut visible = !*hidden;
                if ui.checkbox(&mut visible, label).changed() {
                    *hidden = !visible;
                    dirty = true;
                }
            }
        });
        if l.scale == 0 {
            l.scale = 100
        }
        dirty |= ui
            .add(egui::Slider::new(&mut l.scale, 80..=160).text("Interface size %"))
            .changed();
        ui.horizontal_wrapped(|ui| {
            ui.label("Layout selection override");
            let mut selection = if l.accent == [0; 3] {
                let [r, g, b, _] = ui.visuals().selection.bg_fill.to_array();
                [r, g, b]
            } else {
                l.accent
            };
            if ui.color_edit_button_srgb(&mut selection).changed() {
                l.accent = selection;
                dirty = true;
            }
            if l.accent != [0; 3] && ui.button("Use theme color").clicked() {
                l.accent = [0; 3];
                dirty = true;
            }
        });
        ui.collapsing("Layout presets", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, layout) in &opts.layouts {
                    if ui.button(name).clicked() {
                        opts.layout = layout.clone();
                        dirty = true
                    }
                }
                if ui.button("Restore default").clicked() {
                    opts.layout = Layout::default();
                    dirty = true
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.studio.layout_name)
                        .hint_text("Preset name"),
                );
                let name = self.studio.layout_name.trim();
                if !name.is_empty() && ui.button("Save preset").clicked() {
                    opts.layouts.insert(name.into(), opts.layout.clone());
                    dirty = true
                }
                if opts.layouts.contains_key(name) && ui.button("Delete preset").clicked() {
                    opts.layouts.remove(name);
                    dirty = true
                }
            });
        });
        if dirty {
            self.persist()
        }
    }
    pub fn scheduled_ui(&mut self, ui: &mut egui::Ui) {
        if self.settings.prefs.recipes.is_empty()
            && self.settings.prefs.options.schedules.is_empty()
            && self.studio.draft.template.is_empty()
        {
            interface::state_panel(ui, "No workflows yet",
                "Open a repository, choose a Git action and save it under Saved workflows. Then check the repositories to schedule and return here.");
            return;
        }
        let prefs = &mut self.settings.prefs;
        let schedules = &mut prefs.options.schedules;
        let d = &mut self.studio.draft;
        let saved = &mut self.studio.saved_tab;
        let details = &mut self.studio.schedule_details;
        let mut dirty = false;
        let mut review = None;
        let mut delete = None;
        if d.template.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(saved, false, format!("Schedules  {}", schedules.len()));
                ui.selectable_value(saved, true, "Saved workflows");
                if !*saved && !prefs.recipes.is_empty() {
                    let add =
                        |ui: &mut egui::Ui| interface::primary(ui, "+ Schedule workflow").clicked();
                    let clicked = if ui.available_width() > 190. {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add)
                            .inner
                    } else {
                        add(ui)
                    };
                    if clicked {
                        *saved = true;
                    }
                }
            });
            ui.separator();
            if *saved {
                if prefs.recipes.is_empty() {
                    ui.weak("Save a Git action in a repository to add a workflow.");
                }
                for (name, steps) in &prefs.recipes {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(name);
                        if ui.button("Schedule…").clicked() {
                            *d = Schedule {
                                name: name.clone(),
                                template: steps.join(" ; "),
                                days: [true; 7],
                                ..Default::default()
                            };
                        }
                    });
                    ui.monospace(steps.join(" ; "));
                    ui.separator();
                }
                return;
            }
        }
        if !d.template.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.heading(format!("Schedule · {}", d.name));
                if ui.button("Cancel").clicked() {
                    *d = Schedule::default();
                }
            });
            if d.template.is_empty() {
                return;
            }
            ui.weak("This schedule keeps a copy of the commands and checked repository paths.");
            ui.monospace(&d.template);
            for key in desk::fields(&d.template) {
                ui.horizontal(|ui| {
                    ui.label(key);
                    ui.text_edit_singleline(d.values.entry(key.into()).or_default());
                });
            }
            ui.add(
                egui::Slider::new(&mut d.every, 0..=1440)
                    .text("Interval in minutes · 0 for calendar"),
            );
            if d.every == 0 {
                ui.horizontal_wrapped(|ui| {
                    for (i, day) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                        .iter()
                        .enumerate()
                    {
                        ui.checkbox(&mut d.days[i], *day);
                    }
                    ui.label("Local hour");
                    ui.add(egui::DragValue::new(&mut d.hour).range(0..=23));
                    ui.label("Minute");
                    ui.add(egui::DragValue::new(&mut d.minute).range(0..=59));
                });
            }
            if d.unattended() {
                ui.checkbox(&mut d.auto, "Run automatically while open");
            }
            let selected = self
                .repos
                .iter()
                .filter(|p| self.settings.selected.contains(*p))
                .cloned()
                .collect::<Vec<_>>();
            if ui
                .add_enabled(
                    !selected.is_empty() && (d.every > 0 || d.days.contains(&true)),
                    egui::Button::new(format!(
                        "Schedule for {} checked repositories",
                        selected.len()
                    )),
                )
                .clicked()
            {
                d.last = Local::now().timestamp();
                d.enabled = true;
                d.paths = selected;
                schedules.push(d.clone());
                *d = Schedule::default();
                *saved = false;
                dirty = true;
            } else {
                if selected.is_empty() {
                    ui.weak("Check repositories in the repository list before scheduling.");
                }
                return;
            }
        }
        if schedules.is_empty() {
            ui.weak("No schedules yet. Choose a saved workflow to schedule it.");
        } else {
            let wide = ui.available_width() >= 660.;
            let name_width = (ui.available_width() - 519.).max(135.);
            let cell = |ui: &mut egui::Ui, w: f32, text: RichText| {
                ui.allocate_ui_with_layout(
                    egui::vec2(w, 26.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(w);
                        ui.add(egui::Label::new(text).truncate())
                    },
                )
                .inner
            };
            if wide {
                ui.horizontal(|ui| {
                    for (width, label) in [
                        (name_width, "Workflow"),
                        (166., "Schedule"),
                        (94., "Repositories"),
                        (65., "Status"),
                    ] {
                        cell(ui, width, RichText::new(label).weak());
                    }
                });
            }
            let mut order: Vec<_> = (0..schedules.len()).collect();
            order.sort_by_key(|&i| !schedules[i].waiting);
            for i in order {
                let s = &mut schedules[i];
                let when = s.timing();
                ui.push_id(("schedule", i), |ui| {
                    ui.separator();
                    let status = if s.waiting {
                        RichText::new("Due").color(ui.visuals().warn_fg_color)
                    } else if s.enabled {
                        RichText::new("Active").color(interface::accent(ui))
                    } else {
                        RichText::new("Paused").weak()
                    };
                    if !wide {
                        ui.strong(&s.name);
                        ui.label(format!("{when}  ·  {} repositories", s.paths.len()));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if wide {
                            cell(ui, name_width, RichText::new(&s.name).strong())
                                .on_hover_text(&s.name);
                            cell(ui, 166., RichText::new(&when)).on_hover_text(&when);
                            cell(ui, 94., RichText::new(s.paths.len().to_string()));
                        }
                        cell(ui, 65., status);
                        let expanded = *details == Some(i);
                        if s.waiting {
                            if interface::primary(ui, "Review").clicked() {
                                review = Some(i);
                            }
                        } else if ui
                            .button(if expanded { "Hide" } else { "Details" })
                            .clicked()
                        {
                            *details = if expanded { None } else { Some(i) };
                        }
                        ui.menu_button("•••", |ui| {
                            if s.waiting
                                && ui
                                    .button(if expanded { "Hide details" } else { "Details" })
                                    .clicked()
                            {
                                *details = if expanded { None } else { Some(i) };
                                ui.close_menu();
                            }
                            if ui.button("Review now").clicked() {
                                review = Some(i);
                                ui.close_menu();
                            }
                            if ui
                                .button(if s.enabled { "Pause" } else { "Resume" })
                                .clicked()
                            {
                                s.enabled = !s.enabled;
                                dirty = true;
                                ui.close_menu();
                            }
                            if ui.button("Copy to editor").clicked() {
                                *d = s.clone();
                                d.waiting = false;
                                ui.close_menu();
                            }
                            if ui.button("Delete schedule").clicked() {
                                delete = Some(i);
                                ui.close_menu();
                            }
                        });
                    });
                    if *details == Some(i) {
                        ui.monospace(&s.template);
                        ui.weak(if s.auto && s.unattended() {
                            "Runs automatically while open"
                        } else {
                            "Requires review"
                        });
                        for path in &s.paths {
                            ui.monospace(path.display().to_string());
                        }
                    }
                });
            }
        }
        if let Some(i) = delete {
            schedules.remove(i);
            *details = None;
            dirty = true;
        }
        if dirty {
            self.persist()
        }
        if let Some(i) = review {
            self.dispatch_schedule(i, false)
        }
    }
    fn dispatch_schedule(&mut self, index: usize, auto: bool) {
        let s = &mut self.settings.prefs.options.schedules[index];
        s.last = Local::now().timestamp();
        s.waiting = false;
        let s = s.clone();
        self.persist();
        let jobs = s
            .paths
            .iter()
            .map(|p| {
                if !self.repos.contains(p) {
                    return Err(format!("Unavailable · {}", p.display()));
                }
                desk::compile(
                    &s.template,
                    &s.values,
                    p,
                    self.details.get(p).and_then(|v| v.as_ref().ok()),
                )
                .map(|steps| (p.clone(), steps))
            })
            .collect::<Result<Vec<_>, String>>();
        match jobs {
            Ok(j) if !j.is_empty() => {
                if !auto {
                    self.open_desk(s.paths.clone(), "Changes")
                }
                self.desk.pending = j;
                if auto && s.unattended() {
                    self.run_jobs()
                } else {
                    self.review_steps()
                }
            }
            Err(e) => self.error = e,
            _ => (),
        }
    }
    pub fn tick(&mut self, ctx: &egui::Context, free: bool) {
        self.tray_tick(ctx, free);
        self.updates_tick(ctx);
        if self.studio.quit
            || !free
            || self.rx.is_some()
            || self.editing
            || self.settings.prefs.options.schedules.is_empty()
        {
            return;
        }
        ctx.request_repaint_after(Duration::from_secs(5));
        let now = Local::now();
        if let Some(i) = self
            .settings
            .prefs
            .options
            .schedules
            .iter()
            .position(|s| s.due(now))
        {
            let s = &mut self.settings.prefs.options.schedules[i];
            if s.auto && s.unattended() {
                self.dispatch_schedule(i, true)
            } else {
                s.waiting = true;
                self.persist();
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ))
            }
        }
    }
}
pub fn gh_args(topic: &str) -> Vec<String> {
    let (program, fields) = match topic {
        "Pull requests" => (
            "pr",
            "number,title,author,headRefName,baseRefName,createdAt,url,isDraft,body",
        ),
        "Issues" => ("issue", "number,title,author,createdAt,url,labels,body"),
        "Actions" => (
            "run",
            "databaseId,displayTitle,headBranch,createdAt,status,conclusion,url,workflowName",
        ),
        _ => ("release", "name,tagName,publishedAt,isDraft,isPrerelease"),
    };
    [program, "list", "--limit", "60", "--json", fields]
        .map(String::from)
        .to_vec()
}
impl Dashboard {
    pub fn cards(&mut self, ui: &mut egui::Ui) {
        let workers = self.workers();
        let targets = self.desk.paths.clone();
        let p = targets[0].clone();
        let mut chosen = None;
        let page = self.desk.page.clone();
        let st = &mut self.studio;
        let changed = st.loaded != p || st.topic != page;
        if changed {
            st.query.clear();
        }
        let mut reload = changed;
        ui.horizontal_wrapped(|ui| {
            ui.heading(if page == "Actions" {
                "Workflow runs"
            } else {
                page.as_str()
            });
            if !changed && !st.github.is_empty() {
                ui.add(
                    egui::TextEdit::singleline(&mut st.query)
                        .desired_width(185.)
                        .hint_text("Filter results"),
                );
                if !st.query.is_empty() && ui.small_button("Clear filter").clicked() {
                    st.query.clear();
                }
            }
            reload |= ui.button("Reload").clicked();
        });
        if reload && self.rx.is_none() {
            st.loaded = p.clone();
            st.topic = page.clone();
            st.github.clear();
            st.card_errors.clear();
            st.outstanding = targets.len();
            st.card.clear();
            let (tx, rx) = channel();
            self.rx = Some(rx);
            self.status = format!("Loading {page}");
            self.error.clear();
            thread::spawn(move || {
                tools::pool(targets, workers, PathBuf::clone, |path| {
                    let data = tools::gh()
                        .current_dir(&path)
                        .args(gh_args(&page))
                        .output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| {
                            if !o.status.success() {
                                return Err(desk::clean(&String::from_utf8_lossy(&o.stderr)));
                            }
                            let mut rows: Vec<serde_json::Value> =
                                serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?;
                            for row in &mut rows {
                                row["_repo"] = serde_json::Value::String(path.display().to_string())
                            }
                            Ok(rows)
                        })
                        .map_err(|e| format!("{} · {e}", path.display()));
                    let _ = tx.send(Event::Cards(data));
                });
            });
        }
        if st.outstanding > 0 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Loading {}…", st.topic.to_lowercase()));
            });
        }
        if !st.card_errors.is_empty() {
            let title = if st.github.is_empty() && st.outstanding == 0 {
                format!("Could not load {}", st.topic.to_lowercase())
            } else {
                format!("{} repositories failed to load", st.card_errors.len())
            };
            interface::state_panel(ui,&title,"Check GitHub CLI sign-in under Hosting → Accounts and confirm repository access. Then reload.");
            ui.collapsing("Error details", |ui| {
                for error in &st.card_errors {
                    ui.label(error);
                }
            });
        }
        if st.github.is_empty() {
            if st.outstanding == 0 && st.card_errors.is_empty() {
                let (title, detail) = match st.topic.as_str() {
                    "Pull requests" => (
                        "No open pull requests",
                        "Choose Create PR to propose changes from a published branch.",
                    ),
                    "Issues" => (
                        "No open issues",
                        "Choose New issue to report a problem or track work.",
                    ),
                    "Actions" => (
                        "No workflow runs",
                        "Choose Workflows to check which GitHub Actions workflows are available.",
                    ),
                    _ => (
                        "No releases yet",
                        "Choose Draft release to prepare release notes for an existing tag.",
                    ),
                };
                interface::state_panel(ui, title, detail);
            }
            return;
        }
        let query = st.query.trim().to_lowercase();
        let rows: Vec<_> = st
            .github
            .iter()
            .filter(|row| query.is_empty() || row.to_string().to_lowercase().contains(&query))
            .collect();
        if rows.is_empty() {
            if st.outstanding == 0 {
                interface::state_panel(
                    ui,
                    "No matching results",
                    "Clear the filter to see all loaded items.",
                );
            }
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("github-list")
            .max_height(340.)
            .show(ui, |ui| {
                for row in rows {
                    let get = |key: &str| row[key].as_str().unwrap_or("");
                    let id = row["number"]
                        .as_u64()
                        .or_else(|| row["databaseId"].as_u64())
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| get("tagName").to_owned());
                    let title = ["title", "displayTitle", "name", "tagName"]
                        .iter()
                        .map(|k| get(k))
                        .find(|s| !s.is_empty())
                        .unwrap_or("");
                    let state = if row["isDraft"] == true {
                        "Draft"
                    } else if !get("conclusion").is_empty() {
                        get("conclusion")
                    } else if !get("status").is_empty() {
                        get("status")
                    } else if st.topic == "Releases" {
                        "Published"
                    } else {
                        "Open"
                    };
                    let card = format!("{}#{id}", get("_repo"));
                    ui.push_id(&card, |ui| {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if self.desk.paths.len() > 1 {
                                ui.weak(get("_repo"));
                            }
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(
                                    match state {
                                        "failure" | "cancelled" => Color32::LIGHT_RED,
                                        "Draft" | "in_progress" => Color32::GOLD,
                                        _ => interface::accent(ui),
                                    },
                                    state,
                                );
                                if ui
                                    .selectable_label(st.card == card, format!("#{id}  {title}"))
                                    .clicked()
                                {
                                    st.card = if st.card == card {
                                        String::new()
                                    } else {
                                        card.clone()
                                    }
                                }
                                if st.topic == "Actions"
                                    && matches!(
                                        state,
                                        "cancelled"
                                            | "failure"
                                            | "timed_out"
                                            | "action_required"
                                            | "startup_failure"
                                    )
                                    && row["databaseId"].is_u64()
                                    && ui
                                        .small_button("Retry run…")
                                        .on_hover_text(
                                            "Review a full rerun, including cancelled jobs",
                                        )
                                        .clicked()
                                {
                                    if self.desk.paths.len() > 1 {
                                        chosen = Some(PathBuf::from(get("_repo")));
                                    }
                                    self.desk.values.insert("Number".into(), id.clone());
                                    self.desk.action = "gh run rerun {Number}".into();
                                    self.desk.search.clear();
                                    self.pane.extra = true;
                                }
                                if get("url").starts_with("https://github.com/") {
                                    ui.hyperlink_to("Open ↗", get("url"));
                                }
                            });
                            if st.card == card {
                                ui.horizontal_wrapped(|ui| {
                                    for text in [
                                        row["author"]["login"].as_str().unwrap_or(""),
                                        get("headRefName"),
                                        get("baseRefName"),
                                        get("workflowName"),
                                        get("headBranch"),
                                        get("createdAt"),
                                        get("publishedAt"),
                                    ] {
                                        if !text.is_empty() {
                                            ui.weak(text);
                                        }
                                    }
                                    if let Some(labels) = row["labels"].as_array() {
                                        for label in labels {
                                            ui.colored_label(
                                                Color32::LIGHT_BLUE,
                                                label["name"].as_str().unwrap_or(""),
                                            );
                                        }
                                    }
                                });
                                if !get("body").is_empty() {
                                    ui.label(get("body"));
                                }
                                ui.menu_button("Item actions", |ui| {
                                    for line in include_str!("actions.txt").lines() {
                                        let mut parts = line.split('|');
                                        if parts.next() != Some(st.topic.as_str()) {
                                            continue;
                                        }
                                        let label = parts.next().unwrap();
                                        let template = parts.next().unwrap();
                                        if (template.contains("{Number}")
                                            || template.contains("{Tag}"))
                                            && ui.button(label).clicked()
                                        {
                                            if self.desk.paths.len() > 1 {
                                                chosen = Some(PathBuf::from(get("_repo")));
                                            }
                                            self.desk.values.insert(
                                                if st.topic == "Releases" {
                                                    "Tag"
                                                } else {
                                                    "Number"
                                                }
                                                .into(),
                                                id.clone(),
                                            );
                                            ui.close_menu();
                                            self.desk.action = template.into();
                                            self.desk.search.clear();
                                        }
                                    }
                                });
                            }
                        })
                    });
                }
            });
        if let Some(repo) = chosen {
            if self.desk.paths.contains(&repo) {
                self.desk.paths = vec![repo];
                self.desk.files = desk::changes(&self.desk.paths[0]);
                self.studio.loaded.clear()
            } else {
                self.desk.action.clear();
                self.error = "Invalid repository selection".into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts_schedule_time() {
        let mut s = Schedule {
            days: [true, true, true, true, true, false, false],
            hour: 8,
            minute: 5,
            ..Default::default()
        };
        assert_eq!(s.timing(), "Mon – Fri · 08:05");
        s.every = 30;
        assert_eq!(s.timing(), "Every 30 min");
    }
    #[test]
    fn schedule_windows() {
        let now = Local::now();
        let mut s = Schedule {
            enabled: true,
            every: 5,
            last: now.timestamp() - 299,
            ..Default::default()
        };
        assert!(!s.due(now));
        s.last -= 1;
        assert!(s.due(now));
        s.waiting = true;
        assert!(!s.due(now));
        s.waiting = false;
        s.every = 0;
        s.last = 0;
        s.hour = now.hour();
        s.minute = now.minute();
        assert!(!s.due(now));
        s.days[now.weekday().num_days_from_monday() as usize] = true;
        assert!(s.due(now));
        s.last = now.timestamp();
        assert!(!s.due(now))
    }
    #[test]
    fn review_gate() {
        let mut s = Schedule {
            template: "git fetch ; git status --short --branch".into(),
            ..Default::default()
        };
        assert!(s.unattended());
        s.template.push_str(" ; git push");
        assert!(!s.unattended());
    }
    #[test]
    fn layout_storage() {
        let mut o = Options::default();
        o.layout.right = true;
        o.layout.sort = "Branch".into();
        o.layouts.insert("wide".into(), o.layout.clone());
        let saved: Options = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
        assert!(saved.layouts["wide"].right);
        assert_eq!(saved.layout.sort, "Branch");
    }
    #[test]
    fn hosting_distinguishes_empty_loading_errors_and_filters() {
        let mut app = Dashboard::default();
        app.desk.paths.push("demo".into());
        app.studio.loaded = "demo".into();
        app.desk.page = "Issues".into();
        app.studio.topic = "Issues".into();
        for (width, theme) in [
            (470., egui::Visuals::light()),
            (1024., egui::Visuals::dark()),
        ] {
            let ctx = egui::Context::default();
            ctx.set_visuals(theme);
            for state in [
                "Loading issues…",
                "Could not load issues",
                "No open issues",
                "No matching results",
            ] {
                app.studio.outstanding = usize::from(state.starts_with("Loading"));
                app.studio.card_errors.clear();
                app.studio.github.clear();
                app.studio.query.clear();
                if state.starts_with("Could") {
                    app.studio.card_errors.push("offline".into());
                }
                if state.starts_with("No matching") {
                    app.studio
                        .github
                        .push(serde_json::json!({"title":"demo","number":2}));
                    app.studio.query = "missing".into();
                }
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
                assert!(labels.contains(&state), "{labels:?}");
                assert!(labels.contains(&"New issue"));
                assert_eq!(
                    labels.contains(&"No open issues"),
                    state == "No open issues"
                );
                assert!(app.rx.is_none());
            }
        }
    }

    #[test]
    fn cards_ui() {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        app.desk.paths.push(PathBuf::from("demo"));
        for page in ["Issues", "Pull requests", "Actions", "Releases"] {
            app.desk.page = page.into();
            app.studio.topic = page.into();
            app.studio.loaded = "demo".into();
            app.studio.card = "#10".into();
            app.studio.github = vec![
                serde_json::json!({"number":10,"title":"Sample","body":"Text","labels":[{"name":"UI"}]}),
            ];
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.cards(ui);
                    app.layouts(ui);
                    app.scheduled_ui(ui);
                });
            });
            assert!(!frame.shapes.is_empty());
            assert!(app.rx.is_none());
            assert!(gh_args(page).contains(&"--json".into()))
        }
    }
}
