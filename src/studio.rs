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
    pub tray: Option<crate::tray::Native>,
    pub tray_labels: Vec<String>,
    pub quit: bool,
    pub login: bool,
    pub message: String,
    pub update_time: Option<Instant>,
    pub update_rx: Option<Receiver<String>>,
    pub github: Vec<serde_json::Value>,
    pub topic: String,
    pub query: String,
    pub loaded: PathBuf,
    pub card: String,
}
impl Dashboard {
    pub fn layouts(&mut self, ui: &mut egui::Ui) {
        ui.heading("Layout presets");
        let opts = &mut self.settings.prefs.options;
        let mut dirty = false;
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
        let l = &mut opts.layout;
        for (flag, label) in [
            (&mut l.right, "Categories on right"),
            (&mut l.hide, "Hide categories"),
            (&mut l.compact, "Compact rows"),
            (&mut l.no_path, "Hide directory"),
            (&mut l.no_status, "Hide status line"),
            (&mut l.no_tabs, "Hide recent tabs"),
            (&mut l.reverse, "Reverse order"),
        ] {
            dirty |= ui.checkbox(flag, label).changed()
        }
        if l.scale == 0 {
            l.scale = 100
        }
        dirty |= ui
            .add(egui::Slider::new(&mut l.scale, 80..=160).text("Interface size %"))
            .changed();
        ui.horizontal(|ui| {
            ui.label("Selection color");
            dirty |= ui.color_edit_button_srgb(&mut l.accent).changed()
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Order by");
            for label in ["Path", "Name", "Branch", "Changes", "Ahead", "Behind"] {
                dirty |= ui
                    .selectable_value(&mut l.sort, label.into(), label)
                    .changed()
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.studio.layout_name).hint_text("Preset name"),
            );
            let name = self.studio.layout_name.trim();
            if !name.is_empty() && ui.button("Save preset").clicked() {
                opts.layouts.insert(name.into(), l.clone());
                dirty = true
            }
            if opts.layouts.contains_key(name) && ui.button("Delete preset").clicked() {
                opts.layouts.remove(name);
                dirty = true
            }
        });
        if dirty {
            self.persist()
        }
    }
    pub fn scheduled_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.heading("Workflow schedules");
        ui.label("Save a workflow in a repository first. Schedules use a snapshot of the selected paths and command templates. Changes require review.");
        let d = &mut self.studio.draft;
        let mut dirty = false;
        let mut review = None;
        let prefs = &mut self.settings.prefs;
        ui.horizontal_wrapped(|ui| {
            for (name, steps) in &prefs.recipes {
                if ui.selectable_label(*name == d.name, name).clicked() {
                    d.name = name.clone();
                    d.template = steps.join(" ; ");
                    d.values.clear();
                    d.days = [true; 7];
                    d.auto = false
                }
            }
        });
        if !d.template.is_empty() {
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
                prefs.options.schedules.push(d.clone());
                dirty = true
            }
        }
        let mut delete = None;
        for (i, s) in prefs.options.schedules.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    dirty |= ui.checkbox(&mut s.enabled, &s.name).changed();
                    ui.label(if s.every > 0 {
                        format!("Every {} min", s.every)
                    } else {
                        format!(
                            "{:02}:{:02}  {}",
                            s.hour,
                            s.minute,
                            ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                                .iter()
                                .enumerate()
                                .filter_map(|(i, v)| s.days[i].then_some(*v))
                                .collect::<Vec<_>>()
                                .join(" ")
                        )
                    });
                    if ui
                        .button(if s.waiting {
                            "Review due workflow"
                        } else {
                            "Review now"
                        })
                        .clicked()
                    {
                        review = Some(i)
                    }
                    if ui.button("Copy to editor").clicked() {
                        *d = s.clone();
                        d.waiting = false;
                    }
                    if ui.button("Delete").clicked() {
                        delete = Some(i)
                    }
                });
                ui.collapsing(
                    format!("{} repositories · {}", s.paths.len(), s.template),
                    |ui| {
                        for p in &s.paths {
                            ui.monospace(p.display().to_string());
                        }
                    },
                );
            });
        }
        if let Some(i) = delete {
            prefs.options.schedules.remove(i);
            dirty = true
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
        let mut reload = st.loaded != p || st.topic != page;
        ui.horizontal_wrapped(|ui| {
            ui.heading(&page);
            ui.add(
                egui::TextEdit::singleline(&mut st.query)
                    .hint_text("Filter by title, author or state"),
            );
            reload |= ui.button("Reload").clicked();
        });
        if reload && self.rx.is_none() {
            st.loaded = p.clone();
            st.topic = page.clone();
            st.github.clear();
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
            return;
        }
        if st.github.is_empty() {
            ui.weak("No entries loaded");
        }
        egui::ScrollArea::vertical()
            .id_salt("github-list")
            .max_height(340.)
            .show(ui, |ui| {
                for row in &st.github {
                    if !row
                        .to_string()
                        .to_lowercase()
                        .contains(&st.query.to_lowercase())
                    {
                        continue;
                    }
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
                                        _ => GREEN,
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
                                if get("url").starts_with("https://github.com/") {
                                    ui.hyperlink_to("Open ↗", get("url"));
                                }
                            });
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
                            if st.card == card {
                                ui.label(get("body"));
                                ui.horizontal_wrapped(|ui| {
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
