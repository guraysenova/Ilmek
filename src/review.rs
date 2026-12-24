mod images;
mod lines;
use super::*;
use egui::{RichText, ScrollArea, Ui};
use std::io::Read;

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
        let limit = mb * 1024 * 1024;
        let mut data = Vec::new();
        let err = |e: std::io::Error| e.to_string();
        match self {
            Self::Absent => return Err("File does not exist in this version.".into()),
            Self::Blob(spec) => {
                let size = output(p, &["cat-file", "-s", spec])?
                    .parse::<u64>()
                    .unwrap_or(u64::MAX);
                if size > limit {
                    return Err(format!("File exceeds the {mb} MB preview limit."));
                }
                let o = git(p)
                    .args(["cat-file", "blob", spec])
                    .output()
                    .map_err(err)?;
                if !o.status.success() {
                    return Err(String::from_utf8_lossy(&o.stderr).into_owned());
                }
                data = o.stdout;
            }
            Self::Disk(file) => {
                let path = p.join(file);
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
    pub text: String,
    rows: Vec<Row>,
    split: Vec<[Option<usize>; 2]>,
    sources: [Source; 2],
    snapshots: [Option<Result<Vec<String>, String>>; 2],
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
            text,
            rows,
            split,
            sources,
            snapshots: [None, None],
            images: None,
            selection: Default::default(),
            adds,
            dels,
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: &Path, mode: &mut Mode, labels: [&str; 2], height: f32) {
        if images::Images::supported(&self.sources) {
            self.images
                .get_or_insert_with(|| images::Images::load(p, &self.sources, ui.ctx()))
                .draw(ui, labels, height);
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
            let snapshot = self.snapshots[side].get_or_insert_with(|| {
                self.sources[side]
                    .read(p)
                    .map(|s| s.lines().map(str::to_owned).collect())
            });
            match snapshot {
                Err(e) => {
                    ui.weak(e.as_str());
                }
                Ok(lines) if lines.is_empty() => {
                    ui.weak("Empty file");
                }
                Ok(lines) => {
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

// Dropping a selection drops its receiver, so late results cannot replace the current preview.
pub enum HistoryLoad<T> {
    Idle,
    Reading(Receiver<Result<T, String>>),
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
        if matches!(self, Self::Idle) {
            let (tx, rx) = channel();
            *self = Self::Reading(rx);
            let ctx = ui.ctx().clone();
            thread::spawn(move || {
                let _ = tx.send(start());
                ctx.request_repaint();
            });
        }
        if let Self::Reading(rx) = self {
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
        ];
        if !parent.is_empty() {
            args.push(parent);
        }
        args.extend([hash, "--", &f.old]);
        if f.path != f.old {
            args.push(&f.path);
        }
        let out = git(p).args(args).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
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
        Ok(Preview::new(text, false, [before, after]))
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
            let query = self.filter.to_lowercase();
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
