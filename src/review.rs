mod assets;
mod cache;
mod composite;
pub(crate) mod gallery;
mod images;
mod lines;
mod pdf;
mod settings;
use settings::options;
pub(crate) use settings::Options;
mod raster;
mod registry;
pub(crate) mod summary;
mod vector;
use super::*;
use egui::{RichText, ScrollArea, Ui};
use std::io::Read;

fn reduced_motion(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(egui::Id::new("preview_reduced_motion")))
        .unwrap_or(false)
}

// Leave keyboard input with editors, modal windows and focused widgets.
fn shortcut(ui: &Ui, key: egui::Key) -> bool {
    !ui.ctx().wants_keyboard_input()
        && ui.is_enabled()
        && !ui.ctx().memory(|m| m.any_popup_open())
        && ui.input_mut(|i| !i.modifiers.any() && i.consume_key(egui::Modifiers::NONE, key))
}
fn zoom_step(ui: &Ui) -> f32 {
    if shortcut(ui, egui::Key::Plus) || shortcut(ui, egui::Key::Equals) {
        0.25
    } else if shortcut(ui, egui::Key::Minus) {
        -0.25
    } else {
        0.
    }
}

fn defaults(ctx: &egui::Context) -> (bool, bool, bool, bool, bool) {
    ctx.data(|d| d.get_temp(egui::Id::new("preview_defaults")))
        .unwrap_or_default()
}

#[derive(Default, Copy, Clone, PartialEq)]
pub enum Mode {
    #[default]
    Split,
    Unified,
    Before,
    After,
}

#[derive(Clone)]
pub enum Source {
    Absent,
    Blob(String),
    Disk(String),
}

impl Source {
    fn bytes(&self, p: &Path, mb: u64) -> Result<Vec<u8>, String> {
        let mb = mb.min(settings::current().input_limit());
        let limit = mb * 1024 * 1024;
        let mut data = Vec::new();
        let err = |e: std::io::Error| e.to_string();
        match self {
            Self::Absent => return Err("File does not exist in this version.".into()),
            Self::Blob(spec) => {
                let read_git = |args: &[&str]| {
                    let out = git(p)
                        .env("GIT_NO_LAZY_FETCH", "1")
                        .env("GIT_NO_REPLACE_OBJECTS", "1")
                        .args(args)
                        .output()
                        .map_err(err)?;
                    if !out.status.success() {
                        return Err("Revision unavailable locally.".to_owned());
                    }
                    Ok(out.stdout)
                };
                let id = read_git(&["rev-parse", "--verify", "--end-of-options", spec])?;
                let id = std::str::from_utf8(&id)
                    .map_err(|_| "Invalid object ID")?
                    .trim();
                if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("Invalid object ID".into());
                }
                let size = String::from_utf8_lossy(&read_git(&["cat-file", "-s", id])?)
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(u64::MAX);
                if size > limit {
                    return Err(format!("File exceeds the {mb} MB preview limit."));
                }
                data = read_git(&["cat-file", "blob", id])?;
            }
            Self::Disk(file) => {
                if Path::new(file)
                    .components()
                    .any(|part| !matches!(part, std::path::Component::Normal(_)))
                {
                    return Err("Invalid preview path.".into());
                }
                let path = p.join(file);
                for parent in path.ancestors().skip(1).take_while(|dir| *dir != p) {
                    if parent.is_symlink() || parent.join(".git").exists() {
                        return Err(
                            "Preview cannot cross linked folders or nested repositories.".into(),
                        );
                    }
                }
                if path.is_symlink()
                    || !path.is_file()
                    || !path
                        .canonicalize()
                        .map_err(err)?
                        .starts_with(p.canonicalize().map_err(err)?)
                {
                    return Err("No regular file to preview.".into());
                }
                fs::File::open(path)
                    .map_err(err)?
                    .take(limit + 1)
                    .read_to_end(&mut data)
                    .map_err(err)?;
                if data.len() as u64 > limit {
                    return Err(format!("File exceeds the {mb} MB preview limit."));
                }
            }
        }
        Ok(data)
    }
    fn read(&self, p: &Path) -> Result<String, String> {
        let data = self.bytes(p, 2)?;
        if data.contains(&0) {
            return Err("Binary file · no text preview.".into());
        }
        Ok(String::from_utf8_lossy(&data).into_owned())
    }
}
struct Row {
    old: Option<usize>,
    new: Option<usize>,
    kind: char,
    text: String,
}
fn parse(text: &str, untracked: bool) -> Vec<Row> {
    let mut rows = vec![];
    let (mut old, mut new) = (1, 1);
    let mut active = untracked;
    for line in text.lines() {
        let mut row = Row {
            old: None,
            new: None,
            kind: '@',
            text: String::new(),
        };
        if line.starts_with("@@ ") {
            let mut nums = line
                .split_whitespace()
                .skip(1)
                .take(2)
                .filter_map(|v| v.get(1..)?.split(',').next()?.parse().ok());
            old = nums.next().unwrap_or(1);
            new = nums.next().unwrap_or(1);
            active = true;
        } else if active {
            row.kind = line.chars().next().unwrap_or(' ');
            if matches!(row.kind, '-' | ' ') {
                row.old = Some(old);
                old += 1;
            }
            if matches!(row.kind, '+' | ' ') {
                row.new = Some(new);
                new += 1;
            }
        } else {
            continue;
        }
        row.text = line.to_owned();
        rows.push(row);
    }
    rows
}
fn pairs(rows: &[Row]) -> Vec<[Option<usize>; 2]> {
    let mut out = vec![];
    let mut i = 0;
    while i < rows.len() {
        if !matches!(rows[i].kind, '+' | '-') {
            out.push([Some(i), Some(i)]);
            i += 1;
            continue;
        }
        // The missing-newline marker belongs to the preceding line. It
        // must not split an adjacent replacement into two different blocks.
        let mut sides = [vec![], vec![]];
        let mut markers = [None, None];
        while i < rows.len() && matches!(rows[i].kind, '+' | '-') {
            let side = usize::from(rows[i].kind == '+');
            sides[side].push(i);
            i += 1;
            if i < rows.len() && rows[i].kind == '\\' {
                markers[side] = Some(i);
                i += 1;
            }
        }
        for j in 0..sides[0].len().max(sides[1].len()) {
            out.push([sides[0].get(j).copied(), sides[1].get(j).copied()]);
        }
        if markers != [None, None] {
            out.push(markers);
        }
    }
    out
}
pub struct Preview {
    binary: bool,
    animation_checked: bool,
    pub text: String,
    rows: Vec<Row>,
    split: Vec<[Option<usize>; 2]>,
    sources: [Source; 2],
    snapshots: [HistoryLoad<Vec<String>>; 2],
    inspector: assets::Inspector,
    images: Option<images::Images>,
    selection: lines::Selection,
    adds: usize,
    dels: usize,
}
impl Preview {
    pub fn new(text: String, untracked: bool, sources: [Source; 2]) -> Self {
        let text = if text.len() > 4 * 1024 * 1024 || text.lines().take(60001).count() > 60000 {
            "Large diff · preview limited to 4 MB or 60,000 lines. Try Before or After.".to_owned()
        } else {
            text
        };
        let rows = parse(&text, untracked && text.starts_with('+'));
        let split = pairs(&rows);
        let adds = rows.iter().filter(|r| r.kind == '+').count();
        let dels = rows.iter().filter(|r| r.kind == '-').count();
        Self {
            animation_checked: false,
            binary: text.lines().any(|line| line.starts_with("Binary files ")),
            text,
            rows,
            split,
            inspector: assets::Inspector::for_sources(&sources),
            sources,
            snapshots: Default::default(),
            images: None,
            selection: Default::default(),
            adds,
            dels,
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: &Path, mode: &mut Mode, labels: [&str; 2], height: f32) {
        let picture = images::Images::supported(&self.sources) || self.inspector.discovered_image();
        if self
            .inspector
            .show(ui, p, &self.sources, height, picture, self.binary)
        {
            return;
        }
        if picture && !self.inspector.patch {
            let images = self
                .images
                .get_or_insert_with(|| images::Images::load(p, &self.sources, ui.ctx()));
            images.draw(ui, labels, height);
            if images.animated && !self.animation_checked {
                self.animation_checked = true;
                self.inspector.open_animation();
                ui.ctx().request_repaint();
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (value, name) in [
                (Mode::Split, "Split"),
                (Mode::Unified, "Single pane"),
                (Mode::Before, "Before"),
                (Mode::After, "After"),
            ] {
                ui.selectable_value(mode, value, name);
            }
            ui.colored_label(interface::accent(ui), format!("+{}", self.adds));
            ui.colored_label(
                if ui.visuals().dark_mode {
                    Color32::LIGHT_RED
                } else {
                    Color32::DARK_RED
                },
                format!("−{}", self.dels),
            );
            if ui
                .add_enabled(
                    !self.rows.is_empty(),
                    egui::Button::new("Copy diff").small(),
                )
                .clicked()
            {
                ui.ctx().copy_text(self.text.clone());
            }
        });
        ui.separator();
        let side = usize::from(*mode == Mode::After);
        if matches!(mode, Mode::Before | Mode::After) {
            ui.strong(labels[side]);
            let src = self.sources[side].clone();
            let path = p.to_owned();
            let snapshot = self.snapshots[side].get(ui, move || {
                src.read(&path)
                    .map(|s| s.lines().map(str::to_owned).collect())
            });
            match snapshot {
                None => {}
                Some(lines) if lines.is_empty() => {
                    ui.weak("Empty file");
                }
                Some(lines) => {
                    ScrollArea::both()
                        .id_salt(("version", side))
                        .auto_shrink([false, false])
                        .max_height(height)
                        .show_rows(ui, 18., lines.len(), |ui, range| {
                            for i in range {
                                code(ui, format!("{:>5}   {}", i + 1, lines[i]), ' ', |_| {});
                            }
                        });
                }
            }
            return;
        }
        if self.rows.is_empty() {
            if self.text.contains("\n@@@ ") {
                ScrollArea::both().max_height(height).show(ui, |ui| {
                    ui.monospace(&self.text);
                });
                return;
            }
            ui.weak(if self.text.is_empty() {
                "No text changes in this file."
            } else {
                &self.text
            });
            return;
        }
        let num = |v: Option<usize>| v.map(|n| n.to_string()).unwrap_or_default();
        if *mode == Mode::Split {
            ui.columns(2, |cols| {
                for (col, ui) in cols.iter_mut().enumerate() {
                    ui.strong(labels[col]);
                    ui.spacing_mut().item_spacing.y = 0.;
                    ScrollArea::both()
                        .id_salt(("split", col))
                        .auto_shrink([false, false])
                        .max_height(height)
                        .show_rows(ui, 18., self.split.len(), |ui, range| {
                            for i in range {
                                if let Some(idx) = self.split[i][col] {
                                    let r = &self.rows[idx];
                                    let n = if col == 0 { r.old } else { r.new };
                                    code(ui, format!("{:>4}  {}", num(n), r.text), r.kind, |ui| {
                                        self.selection.gutter(ui, idx, &self.rows)
                                    });
                                } else {
                                    ui.allocate_space(egui::vec2(1., 18.));
                                }
                            }
                        });
                }
            });
        } else {
            ui.weak(format!("{}   →   {}", labels[0], labels[1]));
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::both()
                .id_salt("unified")
                .auto_shrink([false, false])
                .max_height(height)
                .show_rows(ui, 18., self.rows.len(), |ui, range| {
                    for i in range {
                        let r = &self.rows[i];
                        code(
                            ui,
                            format!("{:>5} {:>5}  {}", num(r.old), num(r.new), r.text),
                            r.kind,
                            |ui| self.selection.gutter(ui, i, &self.rows),
                        );
                    }
                });
        }
    }
}
fn tint(ui: &Ui, kind: char) -> Color32 {
    match kind {
        '+' => Color32::from_rgba_unmultiplied(35, 180, 99, 47),
        '-' => Color32::from_rgba_unmultiplied(230, 67, 78, 46),
        '@' => ui.visuals().faint_bg_color,
        _ => Color32::TRANSPARENT,
    }
}
fn code(ui: &mut Ui, line: String, kind: char, gutter: impl FnOnce(&mut Ui)) {
    let color = tint(ui, kind);
    ui.painter().rect_filled(
        egui::Rect::from_min_size(
            ui.cursor().min,
            egui::vec2(ui.clip_rect().width().max(ui.available_width()), 18.),
        ),
        0.,
        color,
    );
    ui.allocate_ui_with_layout(
        egui::vec2(1., 18.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            gutter(ui);
            ui.add(
                egui::Label::new(RichText::new(line).monospace().size(13.))
                    .extend()
                    .selectable(true),
            );
        },
    );
}

// Keep expensive decoders serialized. The batch pool waits for a whole list,
// whereas this queue must accept new visible tiles while a batch is running.
fn enqueue(job: impl FnOnce() + Send + 'static) {
    schedule(false, job)
}
fn schedule(background: bool, job: impl FnOnce() + Send + 'static) {
    use std::collections::VecDeque;
    use std::sync::{Arc, Condvar, Mutex, OnceLock};
    type Job = Box<dyn FnOnce() + Send>;
    type Queue = Arc<(Mutex<[VecDeque<Job>; 2]>, Condvar)>;
    static QUEUE: OnceLock<Queue> = OnceLock::new();
    let shared = QUEUE.get_or_init(|| {
        let shared: Queue = Arc::new((Mutex::new(Default::default()), Condvar::new()));
        let worker = shared.clone();
        thread::spawn(move || {
            let mut burst = 0;
            loop {
                let (lock, wake) = &*worker;
                let mut queues = lock.lock().unwrap();
                while queues.iter().all(VecDeque::is_empty) {
                    queues = wake.wait(queues).unwrap();
                }
                let low = queues[0].is_empty() || (burst >= 8 && !queues[1].is_empty());
                let work = queues[usize::from(low)].pop_front().unwrap();
                drop(queues);
                burst = if low { 0 } else { burst + 1 };
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            }
        });
        shared
    });
    let (lock, wake) = &**shared;
    let mut queues = lock.lock().unwrap();
    if queues[0].len() + queues[1].len() >= 128 {
        if background {
            return;
        }
        if queues[1].pop_front().is_none() {
            queues[0].pop_front();
        }
    }
    let options = settings::current();
    queues[usize::from(background)].push_back(Box::new(move || {
        options.activate();
        job()
    }));
    wake.notify_one();
}
// Dropping a selection cancels pending work and discards late results.
pub enum HistoryLoad<T> {
    Idle,
    Reading(Receiver<Result<T, String>>, std::sync::Arc<()>),
    Ready(Result<T, String>),
}
impl<T> Default for HistoryLoad<T> {
    fn default() -> Self {
        Self::Idle
    }
}
impl<T: Send + 'static> HistoryLoad<T> {
    pub fn get(
        &mut self,
        ui: &mut Ui,
        start: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Option<&mut T> {
        self.request(ui, false, move |_| start())
    }
    fn thumbnail(
        &mut self,
        ui: &mut Ui,
        start: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Option<&mut T> {
        self.request(ui, true, move |_| start())
    }
    fn request(
        &mut self,
        ui: &mut Ui,
        background: bool,
        start: impl FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send + 'static,
    ) -> Option<&mut T> {
        if matches!(self, Self::Idle) {
            let (tx, rx) = channel();
            let ticket = std::sync::Arc::new(());
            let pending = std::sync::Arc::downgrade(&ticket);
            *self = Self::Reading(rx, ticket);
            let ctx = ui.ctx().clone();
            schedule(background, move || {
                let cancelled = || pending.strong_count() == 0;
                if cancelled() {
                    return;
                }
                if tx.send(start(&cancelled)).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        if let Self::Reading(rx, _ticket) = self {
            match rx.try_recv() {
                Ok(result) => *self = Self::Ready(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return None;
                }
                Err(_) => *self = Self::Ready(Err("Could not load this revision.".into())),
            }
        }
        match self {
            Self::Ready(Ok(value)) => Some(value),
            Self::Ready(Err(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                None
            }
            _ => None,
        }
    }
}

#[derive(Clone)]
struct Change {
    status: char,
    old: String,
    path: String,
}
#[derive(Default)]
pub struct Commit {
    summary: summary::Summary,
    gallery: gallery::Gallery,
    hash: String,
    parent: String,
    files: Vec<Change>,
    index: usize,
    filter: String,
    preview: HistoryLoad<Preview>,
    patch: HistoryLoad<String>,
    message: String,
}
impl Commit {
    pub fn load(p: &Path, hash: &str) -> Result<Self, String> {
        let parents = output(p, &["rev-list", "--parents", "-1", hash])?;
        let parent = parents
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned();
        let mut args = vec![
            "diff-tree",
            "--root",
            "-r",
            "--no-commit-id",
            "--name-status",
            "-z",
            "-M",
            "-C",
            "--find-copies-harder",
            "-l512",
        ];
        if !parent.is_empty() {
            args.push(&parent);
        }
        args.extend([hash, "--"]);
        let list = output(p, &args)?;
        let mut parts = list.split_terminator('\0');
        let mut files = vec![];
        while let Some(code) = parts.next() {
            let status = code.chars().next().ok_or("Missing status")?;
            let old = parts.next().ok_or("Missing file")?.to_owned();
            let path = if matches!(status, 'R' | 'C') {
                parts.next().ok_or("Missing destination")?.to_owned()
            } else {
                old.clone()
            };
            files.push(Change { status, old, path });
        }
        let message = output(p, &["show", "-s", "--format=%B", hash])?;
        Ok(Self {
            hash: hash.into(),
            parent,
            files,
            message,
            ..Default::default()
        })
    }
    #[cfg(test)]
    fn preview(&self, p: &Path) -> Result<Preview, String> {
        Self::file_preview(p, &self.hash, &self.parent, &self.files[self.index])
    }
    fn file_preview(p: &Path, hash: &str, parent: &str, f: &Change) -> Result<Preview, String> {
        let mut args = vec![
            "--literal-pathspecs",
            "diff-tree",
            "--root",
            "-r",
            "--no-commit-id",
            "-p",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-M",
            "-C",
            "--find-copies-harder",
            "-l512",
        ];
        if !parent.is_empty() {
            args.push(parent);
        }
        args.extend([hash, "--", &f.old]);
        if f.path != f.old {
            args.push(&f.path);
        }
        // A path-limited diff of a copy can also include edits to its source.
        // Compare exactly the two blobs in that case.
        let mut cmd = git(p);
        cmd.env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_NO_REPLACE_OBJECTS", "1");
        if f.status == 'C' {
            cmd.args([
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--end-of-options",
            ])
            .arg(format!("{parent}:{}", f.old))
            .arg(format!("{hash}:{}", f.path))
            .arg("--");
        } else {
            cmd.args(args);
        }
        let out = cmd.output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        Ok(Preview::new(text, false, Self::sources(hash, parent, f)))
    }
    fn sources(hash: &str, parent: &str, f: &Change) -> [Source; 2] {
        let before = if f.status == 'A' || parent.is_empty() {
            Source::Absent
        } else {
            Source::Blob(format!("{}:{}", parent, f.old))
        };
        let after = if f.status == 'D' {
            Source::Absent
        } else {
            Source::Blob(format!("{}:{}", hash, f.path))
        };
        [before, after]
    }
    pub fn show(&mut self, ui: &mut Ui, p: &Path, mode: &mut Mode, expanded: &mut bool) {
        ui.add(
            egui::Label::new(
                RichText::new(self.message.lines().next().unwrap_or_default())
                    .strong()
                    .size(16.),
            )
            .truncate(),
        )
        .on_hover_text(&self.message);
        if self.files.is_empty() {
            ui.weak("No file changes in this commit.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Changed files · {}", self.files.len()));
            if !*expanded {
                self.summary.toggle(ui);
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .desired_width(135.)
                        .hint_text("Filter by path"),
                );
                if !self.filter.is_empty() && ui.small_button("Clear").clicked() {
                    self.filter.clear();
                }
            }
            if ui
                .button(if *expanded {
                    "Show commits"
                } else {
                    "Expand preview"
                })
                .clicked()
            {
                *expanded = !*expanded;
            }
        });
        if !*expanded {
            self.summary.show(ui, p, || {
                self.files
                    .iter()
                    .map(|f| Self::sources(&self.hash, &self.parent, f))
                    .collect()
            });
            let query = self.filter.to_lowercase();
            self.gallery.toggle(ui, p);
            if self.gallery.enabled() {
                let entries = self
                    .files
                    .iter()
                    .enumerate()
                    .filter_map(|(i, f)| {
                        if !f.path.to_lowercase().contains(&query)
                            && !f.old.to_lowercase().contains(&query)
                        {
                            return None;
                        }
                        let src = if f.status == 'D' {
                            Source::Blob(format!("{}:{}", self.parent, f.old))
                        } else {
                            Source::Blob(format!("{}:{}", self.hash, f.path))
                        };
                        gallery::picture(&src)
                            .then(|| (i, format!("{}  {}", f.status, f.path), src))
                    })
                    .collect();
                if let Some(index) = self.gallery.grid(ui, entries, 112.) {
                    self.index = index;
                    self.preview = HistoryLoad::Idle;
                }
            } else {
                let mut matched = false;
                ScrollArea::vertical()
                    .id_salt(("commit-files", &self.hash))
                    .max_height(112.)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.;
                        for (i, f) in self.files.iter().enumerate() {
                            if !query.is_empty()
                                && !f.path.to_lowercase().contains(&query)
                                && !f.old.to_lowercase().contains(&query)
                            {
                                continue;
                            }
                            matched = true;
                            let desc = match f.status {
                                'A' => "Added",
                                'D' => "Deleted",
                                'R' => "Renamed",
                                'C' => "Copied",
                                'T' => "Type changed",
                                _ => "Modified",
                            };
                            let tip = if f.old != f.path {
                                format!("{} → {}", f.old, f.path)
                            } else {
                                f.path.clone()
                            };
                            ui.horizontal(|ui| {
                                let width = (ui.available_width() - 97.).max(85.);
                                let label = format!("{}   {}", f.status, f.path);
                                let select = ui
                                    .add_sized(
                                        [width, 26.],
                                        egui::Button::new(label)
                                            .selected(i == self.index)
                                            .truncate(),
                                    )
                                    .on_hover_text(format!("{desc} · {tip}"))
                                    .clicked();
                                if ui
                                    .small_button(if i == self.index {
                                        "Viewing"
                                    } else {
                                        "Preview"
                                    })
                                    .on_hover_text(desc)
                                    .clicked()
                                    || select
                                {
                                    if self.index != i {
                                        self.index = i;
                                        self.preview = HistoryLoad::Idle;
                                    }
                                }
                            });
                        }
                        if !matched {
                            ui.weak("No matching files");
                        }
                    });
            }
        }
        ui.separator();
        let f = &self.files[self.index];
        let name = if f.old != f.path {
            format!("{} → {}", f.old, f.path)
        } else {
            f.path.clone()
        };
        ui.add(egui::Label::new(RichText::new(&name).strong()).truncate())
            .on_hover_text(name);
        let before = if self.parent.is_empty() {
            "Empty tree".into()
        } else {
            format!("Parent · {}", &self.parent[..8])
        };
        let after = format!("Commit · {}", &self.hash[..8]);
        let h = (ui.ctx().screen_rect().bottom() - ui.cursor().top() - 155.).clamp(205., 960.);
        let path = p.to_owned();
        let hash = self.hash.clone();
        let parent = self.parent.clone();
        let file = f.clone();
        if let Some(view) = self
            .preview
            .get(ui, move || Self::file_preview(&path, &hash, &parent, &file))
        {
            ui.push_id((&self.hash, self.index), |ui| {
                view.draw(ui, p, mode, [&before, &after], h)
            });
        }
        ui.collapsing("Full commit patch", |ui| {
            let path = p.to_owned();
            let hash = self.hash.clone();
            if let Some(text) = self.patch.get(ui, move || {
                output(&path, &["show", "--no-ext-diff", "--no-textconv", &hash])
            }) {
                ScrollArea::both().max_height(220.).show(ui, |ui| {
                    ui.monospace(text.as_str());
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn asset_selection_opens_inline_in_changes_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| output(root, args).unwrap();
        run(&["init"]);
        let name = "sample.OBJ";
        let save = |height| {
            fs::write(
                root.join(name),
                format!("v 0 0 0\nv 1 0 0\nv 0 {height} 0\nf 1 2 3\n"),
            )
            .unwrap()
        };
        save(1);
        run(&["add", name]);
        run(&[
            "-c",
            "user.name=Example",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-m",
            "sample",
        ]);
        let mut history = Commit::load(root, &run(&["rev-parse", "HEAD"])).unwrap();
        save(2);
        let mut dashboard = Dashboard::default();
        dashboard.desk.paths.push(root.to_owned());
        dashboard.desk.files = desk::changes(root);
        let ctx = egui::Context::default();
        for page in 0..3 {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            loop {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(960., 820.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if page == 0 {
                                dashboard.split_changes(ui)
                            } else {
                                history.show(ui, root, &mut Mode::Split, &mut (page == 2))
                            }
                        });
                    },
                );
                if output.shapes.iter().any(
                    |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Wireframe"),
                ) {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "No automatic viewer on page {page}"
                );
                thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
    #[test]
    fn aligns_edits_and_resets_numbers_between_hunks() {
        let rows=parse("--- a/test\n+++ b/test\n@@ -10,2 +10,3 @@\n-old\n+new\n+extra\n same\n@@ -50 +51 @@\n--- literal\n+++ literal\n",false);
        assert_eq!(
            pairs(&rows),
            vec![
                [Some(0), Some(0)],
                [Some(1), Some(2)],
                [None, Some(3)],
                [Some(4), Some(4)],
                [Some(5), Some(5)],
                [Some(6), Some(7)]
            ]
        );
        assert_eq!((rows[4].old, rows[4].new), (Some(11), Some(12)));
        assert_eq!((rows[6].old, rows[7].new), (Some(50), Some(51)));
        assert_eq!(parse("+new\n", true)[0].new, Some(1));
    }

    #[test]
    fn copies_and_literal_paths() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let run = |args: &[&str]| output(p, args).unwrap();
        run(&["init"]);
        let save = || {
            run(&["add", "-A"]);
            run(&[
                "-c",
                "user.name=Example",
                "-c",
                "user.email=example@example.invalid",
                "commit",
                "--no-gpg-sign",
                "-m",
                "test",
            ]);
            run(&["rev-parse", "HEAD"])
        };
        let name = "İpek [1] $ &.bin";
        fs::write(p.join(name), [0, 1, 2]).unwrap();
        save();
        fs::copy(p.join(name), p.join("copy.bin")).unwrap();
        let id = save();
        let c = Commit::load(p, &id).unwrap();
        assert_eq!(c.files[0].status, 'C');
        assert_eq!(c.files[0].old, name);
        let preview = c.preview(p).unwrap();
        assert_eq!(preview.sources[0].bytes(p, 1).unwrap(), [0, 1, 2]);
        assert_eq!(preview.sources[1].bytes(p, 1).unwrap(), [0, 1, 2]);
        assert!(preview.text.is_empty());
    }

    #[test]
    fn committed_files_are_independent_of_worktree_and_index() {
        let root = std::env::temp_dir().join(format!("gd-review-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let run = |args: &[&str]| output(&root, args).unwrap();
        run(&["init"]);
        run(&["config", "user.name", "Test"]);
        run(&["config", "user.email", "test@example.com"]);
        let save = || {
            run(&["add", "-A"]);
            run(&["commit", "--no-gpg-sign", "-m", "Example"]);
            run(&["rev-parse", "HEAD"])
        };
        let name = "one [1].txt";
        fs::write(root.join(name), "original\n").unwrap();
        fs::write(root.join("remove"), "gone\n").unwrap();
        fs::write(root.join("old"), "renamed\n").unwrap();
        let first = save();
        let initial = Commit::load(&root, &first).unwrap();
        assert!(initial.files.iter().all(|f| f.status == 'A'));
        let added = initial.preview(&root).unwrap();
        assert_eq!(added.adds, 1);
        assert!(added.sources[0].read(&root).is_err());
        fs::rename(root.join("old"), root.join("new")).unwrap();
        fs::remove_file(root.join("remove")).unwrap();
        fs::write(root.join(name), "committed\n").unwrap();
        fs::write(root.join("binary"), [0, 1, 2]).unwrap();
        let next = save();
        fs::write(root.join(name), "index\n").unwrap();
        run(&["add", "-A"]);
        fs::write(root.join(name), "working\n").unwrap();
        let mut commit = Commit::load(&root, &next).unwrap();
        assert_eq!(commit.parent, first);
        assert_eq!(commit.files.len(), 4);
        for (file, code) in [(name, 'M'), ("remove", 'D'), ("new", 'R'), ("binary", 'A')] {
            commit.index = commit.files.iter().position(|f| f.path == file).unwrap();
            assert_eq!(commit.files[commit.index].status, code);
            let view = commit.preview(&root).unwrap();
            let [old, new] = &view.sources;
            match code {
                'M' => {
                    assert_eq!(old.read(&root).unwrap(), "original\n");
                    assert_eq!(new.read(&root).unwrap(), "committed\n");
                    assert_eq!((view.adds, view.dels), (1, 1));
                    assert!(!view.text.contains("gone"));
                }
                'R' => assert_eq!(old.read(&root).unwrap(), new.read(&root).unwrap()),
                'D' => assert!(new.read(&root).is_err()),
                _ => assert!(new.read(&root).unwrap_err().contains("Binary")),
            }
        }
        assert_eq!(
            Source::Blob(format!(":0:{name}")).read(&root).unwrap(),
            "index\n"
        );
        assert_eq!(Source::Disk(name.into()).read(&root).unwrap(), "working\n");
        fs::remove_dir_all(root).unwrap();
    }
}
