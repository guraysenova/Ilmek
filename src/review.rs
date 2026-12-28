mod assets;
mod cache;
pub(crate) mod chrome;
use chrome::ViewerControls;
mod composite;
pub(crate) mod gallery;
mod gesture;
mod images;
mod lines;
pub(crate) use lines::Action as LineAction;
mod pdf;
mod process;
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

// Keep a stable spoken name when a hint disappears as the user types.
trait PreviewLabel {
    fn named(self, label: &str) -> Self;
}
impl PreviewLabel for egui::Response {
    fn named(self, label: &str) -> Self {
        self.ctx
            .accesskit_node_builder(self.id, |node| node.set_label(label));
        self
    }
}

fn button_row_height(ui: &Ui) -> f32 {
    (ui.text_style_height(&egui::TextStyle::Button) + 2. * ui.spacing().button_padding.y)
        .ceil()
        .max(ui.spacing().interact_size.y)
}
fn stacked(ui: &Ui, single: Option<usize>) -> bool {
    single.is_none()
        && match options(ui.ctx()).split_direction {
            1 => false,
            2 => true,
            _ => ui.available_width() < 440.,
        }
}
fn comparison(ui: &mut Ui, single: Option<usize>, mut draw: impl FnMut(&mut Ui, usize)) {
    if let Some(index) = single {
        ui.push_id(index, |ui| draw(ui, index));
    } else if stacked(ui, single) {
        for i in 0..2 {
            ui.push_id(i, |ui| draw(ui, i));
        }
    } else {
        ui.columns(2, |cols| {
            for (index, col) in cols.iter_mut().enumerate() {
                draw(col, index);
            }
        });
    }
}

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

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Absent,
    Blob(String),
    Disk(String),
}

// Preview reads must remain local, including in partial clones and linked worktrees.
pub(crate) fn preview_git(root: &Path) -> std::process::Command {
    let mut cmd = git(root);
    // An IDE or parent Git hook can export a different checkout or index.
    // Preview commands only read the selected repository and never need transport.
    for key in [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_EXTERNAL_DIFF",
        "GIT_ASKPASS",
        "SSH_ASKPASS",
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        cmd.env_remove(key);
    }
    cmd.env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
        ]);
    cmd
}

fn protected_component(part: &str) -> bool {
    let name = part.trim_end_matches([' ', '.']);
    if name.eq_ignore_ascii_case(".git") || name.eq_ignore_ascii_case("git~1") {
        return true;
    }
    #[cfg(windows)]
    {
        if part.contains(':') || part.ends_with([' ', '.']) {
            return true;
        }
        let stem = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        ) {
            return true;
        }
        if stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        {
            return true;
        }
    }
    false
}

// Pin each directory while opening the next component. Path validation
// alone cannot protect the interval between canonicalization and open.
#[cfg(unix)]
fn open_beneath(root: &Path, relative: &Path) -> std::io::Result<fs::File> {
    use rustix::fs::{open, openat, statat, AtFlags, Mode, OFlags};
    let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOFOLLOW;
    let mut parent = open(
        root,
        OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let std::path::Component::Normal(name) = part else {
            return Err(denied());
        };
        if parts.peek().is_none() {
            return Ok(openat(&parent, name, flags, Mode::empty())?.into());
        }
        parent = openat(&parent, name, flags | OFlags::DIRECTORY, Mode::empty())?;
        if !matches!(
            statat(&parent, ".git", AtFlags::SYMLINK_NOFOLLOW),
            Err(rustix::io::Errno::NOENT)
        ) {
            return Err(denied());
        }
    }
    Err(denied())
}

#[cfg(windows)]
fn open_beneath(root: &Path, relative: &Path) -> std::io::Result<fs::File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const REPARSE_POINT: u32 = 0x400;
    const OPEN_REPARSE_POINT: u32 = 0x00200000;
    let mut path = root.to_owned();
    for part in relative.components() {
        path.push(part);
        if fs::symlink_metadata(&path)?.file_attributes() & REPARSE_POINT != 0 {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)?;
    if file.metadata()?.file_attributes() & REPARSE_POINT != 0 {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    Ok(file)
}

#[cfg(not(any(unix, windows)))]
fn open_beneath(root: &Path, relative: &Path) -> std::io::Result<fs::File> {
    fs::File::open(root.join(relative))
}
#[cfg(all(test, unix))]
#[test]
fn changed_parent_is_rechecked_at_open() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir(p.join("maps")).unwrap();
    fs::write(p.join("maps/a.png"), b"data").unwrap();
    let checked = Source::regular_path(p, "maps/a.png").unwrap();
    let relative = checked.strip_prefix(p).unwrap();
    assert!(open_beneath(p, relative).is_ok());
    fs::rename(p.join("maps"), p.join("other")).unwrap();
    symlink("other", p.join("maps")).unwrap();
    assert!(open_beneath(p, relative).is_err());
    symlink("other/a.png", p.join("linked")).unwrap();
    assert!(open_beneath(p, Path::new("linked")).is_err());
    fs::write(p.join("other/.git"), b"").unwrap();
    assert!(open_beneath(p, Path::new("other/a.png")).is_err());
}
impl Source {
    pub(crate) fn checked_path(p: &Path, file: &str) -> Result<PathBuf, String> {
        if file.is_empty()
            || file.split(['/', '\\']).any(protected_component)
            || Path::new(file)
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err("Invalid preview path.".into());
        }
        let path = p.join(file);
        for parent in path.ancestors().skip(1).take_while(|dir| *dir != p) {
            if parent.is_symlink() || parent.join(".git").exists() {
                return Err("Preview cannot cross linked folders or nested repositories.".into());
            }
        }
        Ok(path)
    }
    fn regular_path(p: &Path, file: &str) -> Result<PathBuf, String> {
        let path = Self::checked_path(p, file)?;
        if path.is_symlink()
            || !path.is_file()
            || !path
                .canonicalize()
                .map_err(|e| e.to_string())?
                .starts_with(p.canonicalize().map_err(|e| e.to_string())?)
        {
            return Err("No regular file to preview.".into());
        }
        Ok(path)
    }

    fn open_regular(root: &Path, file: &str) -> Result<fs::File, String> {
        let path = Self::regular_path(root, file)?;
        let relative = path
            .strip_prefix(root)
            .map_err(|_| "Invalid preview path.")?;
        let handle = open_beneath(root, relative).map_err(|_| "No regular file to preview.")?;
        if !handle.metadata().is_ok_and(|m| m.is_file()) {
            return Err("No regular file to preview.".into());
        }
        Ok(handle)
    }

    fn bytes(&self, p: &Path, mb: u64) -> Result<Vec<u8>, String> {
        let mb = mb.min(settings::current().input_limit());
        let limit = mb * 1024 * 1024;
        let mut data = Vec::new();
        let err = |e: std::io::Error| e.to_string();
        match self {
            Self::Absent => return Err("File does not exist in this version.".into()),
            Self::Blob(spec) => {
                let read_git = |args: &[&str], cap| {
                    let out = process::collect(preview_git(p).args(args), cap, &|| false)?;
                    if !out.status.success() {
                        return Err("Revision unavailable locally.".to_owned());
                    }
                    Ok(out.stdout)
                };
                let id = read_git(&["rev-parse", "--verify", "--end-of-options", spec], 128)?;
                let id = std::str::from_utf8(&id)
                    .map_err(|_| "Invalid object ID")?
                    .trim();
                if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("Invalid object ID".into());
                }
                let size = String::from_utf8_lossy(&read_git(&["cat-file", "-s", id], 64)?)
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(u64::MAX);
                if size > limit {
                    return Err(format!("File exceeds the {mb} MB preview limit."));
                }
                // Verify availability and size before consulting the process-local cache.
                thread_local! {
                    static BLOBS:std::cell::RefCell<cache::Cache<Vec<u8>>>=std::cell::RefCell::new(cache::Cache::new(4*1024*1024));
                }
                let key = cache::Key::new(p.as_os_str().as_encoded_bytes(), id, size as usize);
                if let Some(hit) = BLOBS.with(|c| c.borrow_mut().get(&key)) {
                    return Ok(hit);
                }
                data = read_git(&["cat-file", "blob", id], size as usize)?;
                if data.len() as u64 != size {
                    return Err("Unexpected Git blob size".into());
                }
                BLOBS.with(|c| c.borrow_mut().put(key, &data, data.len()));
            }
            Self::Disk(file) => {
                let file = Self::open_regular(p, file)?;
                let metadata = file.metadata().map_err(err)?;
                if !metadata.is_file() {
                    return Err("No regular file to preview.".into());
                }
                if metadata.len() > limit {
                    return Err(format!("File exceeds the {mb} MB preview limit."));
                }
                // Still cap the stream in case the working copy grows after metadata().
                file.take(limit + 1).read_to_end(&mut data).map_err(err)?;
                if data.len() as u64 > limit {
                    return Err(format!("File exceeds the {mb} MB preview limit."));
                }
            }
        }
        Ok(data)
    }
    fn link_text(&self, p: &Path) -> Option<String> {
        let Self::Disk(file) = self else { return None };
        let path = Self::checked_path(p, file).ok()?;
        if !path.is_symlink() {
            return None;
        }
        Some(fs::read_link(path).ok()?.to_string_lossy().into_owned())
    }
    fn read(&self, p: &Path) -> Result<String, String> {
        if let Some(target) = self.link_text(p) {
            return Ok(target);
        }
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
        ui.scope(|ui| {
            chrome::configure(ui);
            // Nested viewers retain their own pan/zoom and virtualized rows.
            // Give the surrounding controls a scroll path when they wrap.
            let viewport = ui.available_height().max(180.);
            ScrollArea::vertical()
                .id_salt("viewer-body")
                .max_height(viewport)
                .auto_shrink([false, true])
                .show(ui, |ui| self.draw_content(ui, p, mode, labels, height));
        });
    }
    fn draw_content(
        &mut self,
        ui: &mut Ui,
        p: &Path,
        mode: &mut Mode,
        labels: [&str; 2],
        height: f32,
    ) {
        chrome::file_header(ui, labels);
        let picture = images::Images::supported(&self.sources) || self.inspector.discovered_image();
        self.inspector
            .navigate(ui, &self.sources, picture, self.binary);
        chrome::workspace(ui, height, |ui, tools| {
            self.draw_workspace(ui, tools, p, mode, labels, height, picture)
        });
    }
    fn draw_workspace(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        p: &Path,
        mode: &mut Mode,
        labels: [&str; 2],
        height: f32,
        picture: bool,
    ) {
        if self
            .inspector
            .content(ui, tools, p, &self.sources, height, picture)
        {
            images::Images::suspend(&mut self.images);
            return;
        }
        if self.inspector.patch {
            images::Images::suspend(&mut self.images);
        }
        if std::mem::take(&mut self.inspector.invalidate_image) {
            self.images = None;
            self.animation_checked = false;
        }
        if picture && !self.inspector.patch {
            let images = self
                .images
                .get_or_insert_with(|| images::Images::load(p, &self.sources, ui.ctx()));
            images.draw_with(ui, tools, labels, height);
            if images.animated && !self.animation_checked {
                self.animation_checked = true;
                self.inspector.open_animation();
                ui.ctx().request_repaint();
            }
            return;
        }
        chrome::heading(tools, "Patch layout");
        chrome::bar(tools, |ui| {
            for (value, name) in [
                (Mode::Split, "Split"),
                (Mode::Unified, "Single pane"),
                (Mode::Before, "Before"),
                (Mode::After, "After"),
            ] {
                ui.choose(mode, value, name);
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
                .add_enabled(!self.rows.is_empty(), egui::Button::new("Copy diff"))
                .clicked()
            {
                ui.ctx().copy_text(self.text.clone());
            }
        });
        chrome::heading(tools, "Revisions");
        chrome::detail(tools, "Before", labels[0]);
        chrome::detail(tools, "After", labels[1]);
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
fn generation() -> std::sync::Arc<u64> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    std::sync::Arc::new(NEXT.fetch_add(1, Ordering::Relaxed))
}
// Soft ceiling for large uploads across all open previews. Count the
// textures egui still owns, including fonts and non-viewer controls.
fn upload_fits(
    ctx: &egui::Context,
    size: [usize; 2],
    previous: Option<&egui::TextureHandle>,
) -> bool {
    if !texture_fits(
        size,
        ctx.input(|i| i.max_texture_side),
        options(ctx).texture_pixels(),
    ) {
        return false;
    }
    let extra = (size[0] * size[1] * 4).saturating_sub(previous.map_or(0, |t| t.byte_size()));
    if extra == 0 {
        return true;
    }
    texture_room(ctx, extra, 128 * 1024 * 1024)
}
fn texture_room(ctx: &egui::Context, extra: usize, limit: usize) -> bool {
    ctx.tex_manager()
        .read()
        .allocated()
        .try_fold(extra, |used, (_, m)| used.checked_add(m.bytes_used()))
        .is_some_and(|used| used <= limit)
}
#[test]
fn texture_room_counts_live_handles_and_releases_dropped_images() {
    let ctx = egui::Context::default();
    let before = ctx
        .tex_manager()
        .read()
        .allocated()
        .map(|(_, m)| m.bytes_used())
        .sum::<usize>();
    let texture = ctx.load_texture(
        "budget",
        egui::ColorImage::new([8, 8], Color32::BLACK),
        Default::default(),
    );
    assert!(!texture_room(&ctx, 1, before + 256));
    assert!(!texture_room(&ctx, usize::MAX, usize::MAX));
    drop(texture);
    assert!(texture_room(&ctx, 1, before + 256));
}
fn texture_fits(size: [usize; 2], limit: usize, budget: usize) -> bool {
    size.iter().all(|&n| n != 0 && n <= limit)
        && size[0]
            .checked_mul(size[1])
            .is_some_and(|pixels| pixels <= budget)
}
#[test]
fn separate_generations_and_missing_backend() {
    let first = generation();
    let second = generation();
    let pending = std::sync::Arc::downgrade(&first);
    assert_ne!(first, second);
    drop(first);
    assert!(pending.upgrade().is_none());
    assert!(!texture_fits([usize::MAX, 2], usize::MAX, usize::MAX));
    assert!(!texture_fits([1024, 1025], 2048, 1024 * 1024));
    assert!(!texture_fits([1, 1], 0, 1));
    assert!(!texture_fits([4096, 4096], 8192, 8 * 1024 * 1024));
    assert!(texture_fits([2048, 2048], 2048, 4 * 1024 * 1024));
}
struct PreviewJob {
    ticket: std::sync::Weak<u64>,
    run: Box<dyn FnOnce() + Send>,
}

fn schedule(background: bool, ticket: &std::sync::Arc<u64>, job: impl FnOnce() + Send + 'static) {
    use std::collections::VecDeque;
    use std::sync::{Arc, Condvar, Mutex, OnceLock};
    type Queue = Arc<(Mutex<[VecDeque<PreviewJob>; 2]>, Condvar)>;
    static QUEUE: OnceLock<Queue> = OnceLock::new();
    let shared = QUEUE.get_or_init(|| {
        let shared: Queue = Arc::new((Mutex::new(Default::default()), Condvar::new()));
        let worker = shared.clone();
        thread::spawn(move || {
            let mut burst = 0usize;
            loop {
                let (lock, wake) = &*worker;
                let mut queues = lock.lock().unwrap();
                while queues.iter().all(VecDeque::is_empty) {
                    queues = wake.wait(queues).unwrap();
                }
                let low = queues[0].is_empty() || (burst >= 8 && !queues[1].is_empty());
                let work = queues[usize::from(low)].pop_front().unwrap();
                drop(queues);
                if work.ticket.strong_count() == 0 {
                    continue;
                }
                burst = if low { 0 } else { burst.saturating_add(1) };
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work.run));
            }
        });
        shared
    });
    let (lock, wake) = &**shared;
    let mut queues = lock.lock().unwrap();
    for queue in queues.iter_mut() {
        queue.retain(|job| job.ticket.strong_count() > 0);
    }
    if queues[0].len() + queues[1].len() >= 128 {
        if background {
            return;
        }
        if queues[1].pop_front().is_none() {
            queues[0].pop_front();
        }
    }
    let options = settings::current();
    queues[usize::from(background)].push_back(PreviewJob {
        ticket: Arc::downgrade(ticket),
        run: Box::new(move || {
            options.activate();
            job()
        }),
    });
    wake.notify_one();
}
// Dropping a selection cancels pending work and discards late results.
pub enum HistoryLoad<T> {
    Idle,
    Reading(Receiver<(u64, Result<T, String>)>, std::sync::Arc<u64>),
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
    pub(crate) fn request(
        &mut self,
        ui: &mut Ui,
        background: bool,
        start: impl FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send + 'static,
    ) -> Option<&mut T> {
        if matches!(self, Self::Idle) {
            let (tx, rx) = channel();
            let ticket = generation();
            let id = *ticket;
            let pending = std::sync::Arc::downgrade(&ticket);
            let ctx = ui.ctx().clone();
            schedule(background, &ticket, move || {
                let cancelled = || pending.strong_count() == 0;
                if cancelled() {
                    return;
                }
                if tx.send((id, start(&cancelled))).is_ok() {
                    ctx.request_repaint();
                }
            });
            *self = Self::Reading(rx, ticket);
        }
        if let Self::Reading(rx, ticket) = self {
            match rx.try_recv() {
                Ok((id, result)) if id == **ticket => *self = Self::Ready(result),
                Ok(_) => *self = Self::Ready(Err("Superseded preview".into())),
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
    patch: HistoryLoad<PatchLines>,
    message: String,
}
pub(crate) fn collect_patch(
    cmd: &mut std::process::Command,
    cancelled: &dyn Fn() -> bool,
) -> Result<std::process::Output, String> {
    process::collect(cmd, PATCH_LIMIT, cancelled)
}
struct PatchLines {
    text: String,
    ends: Vec<usize>,
}
impl PatchLines {
    fn new(text: String) -> Result<Self, String> {
        let mut ends = vec![0];
        for line in text.split_inclusive('\n') {
            if ends.len() > 60000 || line.len() > 65536 {
                return Err("Commit patch exceeds 60,000 lines or 64 KiB per line. Select an individual file.".into());
            }
            ends.push(ends.last().unwrap() + line.len());
        }
        Ok(Self { text, ends })
    }
    fn line(&self, i: usize) -> &str {
        self.text[self.ends[i]..self.ends[i + 1]].trim_end_matches(['\r', '\n'])
    }
}
const PATCH_LIMIT: usize = 4 * 1024 * 1024;
fn history_text(
    p: &Path,
    args: &[&str],
    limit: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<String, String> {
    let out = process::collect(preview_git(p).args(args), limit, cancelled)?;
    if !out.status.success() {
        return Err("Revision unavailable locally.".into());
    }
    if args.contains(&"-z") {
        String::from_utf8(out.stdout)
            .map_err(|_| "History contains unsupported non-UTF-8 paths.".into())
    } else {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}
impl Commit {
    pub fn load(p: &Path, hash: &str) -> Result<Self, String> {
        if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid commit ID".into());
        }
        let parents = history_text(
            p,
            &["rev-list", "--parents", "-1", hash, "--"],
            65536,
            &|| false,
        )?;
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
        let list = history_text(p, &args, 16 * 1024 * 1024, &|| false)?;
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
            if files.len() >= 100_000 {
                return Err("Commit exceeds 100,000 changed paths.".into());
            }
            files.push(Change { status, old, path });
        }
        let message = history_text(
            p,
            &[
                "show",
                "-s",
                "--no-show-signature",
                "--format=%B",
                hash,
                "--",
            ],
            1024 * 1024,
            &|| false,
        )?
        .trim_end()
        .to_owned();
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
        Self::file_preview(
            p,
            &self.hash,
            &self.parent,
            &self.files[self.index],
            &|| false,
        )
    }
    fn file_preview(
        p: &Path,
        hash: &str,
        parent: &str,
        f: &Change,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Preview, String> {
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
        let mut cmd = preview_git(p);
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
        let text = match collect_patch(&mut cmd, cancelled) {
            Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
            Ok(_) => "Patch unavailable locally.".into(),
            Err(e) if cancelled() => return Err(e),
            Err(e) => format!("Patch unavailable · {e}"),
        };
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
    fn adjacent_file(&self, forward: bool) -> Option<usize> {
        let query = self.filter.to_lowercase();
        let matches = |&i: &usize| {
            let f = &self.files[i];
            query.is_empty()
                || f.path.to_lowercase().contains(&query)
                || f.old.to_lowercase().contains(&query)
        };
        if forward {
            (self.index + 1..self.files.len()).find(matches)
        } else {
            (0..self.index).rev().find(matches)
        }
    }

    pub(crate) fn file_list(&mut self, ui: &mut Ui, p: &Path) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Changed files · {}", self.files.len()));
            if !self.files.is_empty() {
                self.summary.toggle(ui);
            }
        });
        if self.files.is_empty() {
            return;
        }
        ui.add(
            chrome::field(&mut self.filter)
                .desired_width(f32::INFINITY)
                .hint_text("Filter by path"),
        );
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
                    gallery::picture(&src).then(|| (i, format!("{}  {}", f.status, f.path), src))
                })
                .collect();
            if let Some(index) = self
                .gallery
                .grid(ui, entries, ui.available_height().max(115.))
            {
                self.index = index;
                self.preview = HistoryLoad::Idle;
            }
        } else {
            let mut matched = false;
            ScrollArea::vertical()
                .id_salt(("commit-files", &self.hash))
                .max_height(ui.available_height().max(100.))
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
                        let label = format!("{}    {}", f.status, f.path);
                        let response = ui
                            .add(
                                egui::Button::new(label)
                                    .min_size(egui::vec2(ui.available_width(), 32.))
                                    .selected(i == self.index)
                                    .truncate(),
                            )
                            .on_hover_text(format!("{desc} · {tip}"));
                        if response.clicked() && self.index != i {
                            self.index = i;
                            self.preview = HistoryLoad::Idle;
                        }
                    }
                    if !matched {
                        ui.weak("No matching files");
                    }
                });
        }
    }

    pub fn show(&mut self, ui: &mut Ui, p: &Path, mode: &mut Mode, expanded: &mut bool) {
        chrome::configure(ui);
        if self.files.is_empty() {
            ui.label(&self.message);
            ui.weak("No file changes in this commit.");
            return;
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 148.).max(1.);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 30.),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_width(width);
                    ui.add(
                        egui::Label::new(
                            RichText::new(self.message.lines().next().unwrap_or_default())
                                .strong()
                                .size(16.),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&self.message);
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
        });
        ui.horizontal(|ui| {
            for (forward, icon, hint) in [(false, "←", "Previous file"), (true, "→", "Next file")]
            {
                let target = self.adjacent_file(forward);
                if ui
                    .add_enabled(target.is_some(), egui::Button::new(icon))
                    .on_hover_text(hint)
                    .clicked()
                {
                    if let Some(index) = target {
                        self.index = index;
                        self.preview = HistoryLoad::Idle;
                    }
                }
            }
            ui.small(format!("{} / {}", self.index + 1, self.files.len()));
            let f = &self.files[self.index];
            let name = if f.old != f.path {
                format!("{} → {}", f.old, f.path)
            } else {
                f.path.clone()
            };
            ui.add(egui::Label::new(RichText::new(&name).strong().size(16.)).truncate())
                .on_hover_text(name);
        });
        let f = &self.files[self.index];
        let before = if self.parent.is_empty() {
            "Empty tree".into()
        } else {
            format!("Parent · {}", &self.parent[..8])
        };
        let after = format!("Commit · {}", &self.hash[..8]);
        let h = (ui.available_height() - 180.).max(205.);
        let path = p.to_owned();
        let hash = self.hash.clone();
        let parent = self.parent.clone();
        let file = f.clone();
        if let Some(view) = self.preview.request(ui, false, move |cancelled| {
            Self::file_preview(&path, &hash, &parent, &file, cancelled)
        }) {
            ui.push_id((&self.hash, self.index), |ui| {
                view.draw(ui, p, mode, [&before, &after], h)
            });
        }
        ui.collapsing("Full commit patch", |ui| {
            let path = p.to_owned();
            let hash = self.hash.clone();
            if let Some(text) = self.patch.request(ui, false, move |cancelled| {
                history_text(
                    &path,
                    &[
                        "show",
                        "--no-show-signature",
                        "--no-color",
                        "--no-ext-diff",
                        "--no-textconv",
                        &hash,
                        "--",
                    ],
                    PATCH_LIMIT,
                    cancelled,
                )
                .and_then(PatchLines::new)
            }) {
                let height = ui.text_style_height(&egui::TextStyle::Monospace);
                ScrollArea::both().max_height(220.).show_rows(
                    ui,
                    height,
                    text.ends.len() - 1,
                    |ui, rows| {
                        for i in rows {
                            ui.add(
                                egui::Label::new(RichText::new(text.line(i)).monospace()).extend(),
                            );
                        }
                    },
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_patch_preserves_unicode_and_blank_rows() {
        let lines = PatchLines::new("α\r\n\n+β ".into()).unwrap();
        assert_eq!(
            [lines.line(0), lines.line(1), lines.line(2)],
            ["α", "", "+β "]
        );
        assert!(PatchLines::new("x".repeat(65537)).is_err());
        assert!(PatchLines::new("\n".repeat(60001)).is_err());
    }
    #[test]
    fn history_rejects_options_and_caps_output() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(matches!(Commit::load(root,"--all"),Err(e) if e=="Invalid commit ID"));
        output(root, &["init"]).unwrap();
        let args = ["rev-parse", "--git-dir"];
        assert!(history_text(root, &args, 2, &|| false)
            .unwrap_err()
            .contains("exceeded"));
        assert_eq!(
            history_text(root, &args, 128, &|| true).unwrap_err(),
            "Cancelled"
        );
    }
    #[test]
    fn history_file_arrows_follow_filtered_and_renamed_paths() {
        let mut commit = Commit {
            files: [("a.png", "a.png"), ("b.txt", "b.txt"), ("c.png", "c.jpg")]
                .into_iter()
                .map(|(old, path)| Change {
                    old: old.into(),
                    path: path.into(),
                    status: 'M',
                })
                .collect(),
            filter: ".PNG".into(),
            ..Default::default()
        };
        assert_eq!(commit.adjacent_file(false), None);
        assert_eq!(commit.adjacent_file(true), Some(2));
        commit.index = 2;
        assert_eq!(commit.adjacent_file(false), Some(0));
        assert_eq!(commit.adjacent_file(true), None);
        commit.filter.clear();
        assert_eq!(commit.adjacent_file(false), Some(1));
    }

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

#[derive(Clone)]
pub(crate) enum RevisionAction {
    Open(String),
    Restore { hash: String, path: String },
}
impl RevisionAction {
    fn queue(self, ui: &Ui, root: &Path) {
        ui.ctx()
            .data_mut(|data| data.insert_temp(egui::Id::new(("revision action", root)), self));
        ui.ctx().request_repaint();
    }
    pub(crate) fn take(ui: &Ui, root: &Path) -> Option<Self> {
        let id = egui::Id::new(("revision action", root));
        ui.ctx().data_mut(|data| {
            let action = data.get_temp::<Self>(id);
            data.remove::<Self>(id);
            action
        })
    }
}
