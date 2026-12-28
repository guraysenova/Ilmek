use super::*;

pub(super) struct Revision {
    path: String,
    hash: String,
    label: String,
    thumbnail: HistoryLoad<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
}
#[cfg(test)]
pub(super) fn revisions(root: &Path, file: &str) -> Result<Vec<Revision>, String> {
    revisions_scan(root, file, &|| false)
}
fn revisions_scan(
    root: &Path,
    file: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Revision>, String> {
    let result = process::collect(
        preview_git(root).env("GIT_NO_LAZY_FETCH", "1").args([
            "--literal-pathspecs",
            "log",
            "--no-show-signature",
            "--no-ext-diff",
            "--no-textconv",
            "-64",
            "--all",
            "--diff-filter=AMT",
            "--format=%H %as %an · %s",
            "--",
            file,
        ]),
        2 * 1024 * 1024,
        cancelled,
    )?;
    if !result.status.success() {
        return Err("File history unavailable.".into());
    }
    Ok(String::from_utf8_lossy(&result.stdout)
        .lines()
        .filter_map(|line| {
            let (hash, label) = line.split_once(' ')?;
            if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            Some(Revision {
                path: file.to_owned(),
                hash: hash.into(),
                label: label.chars().take(240).collect(),
                thumbnail: Default::default(),
                texture: None,
            })
        })
        .collect())
}
#[cfg(test)]
fn followed(root: &Path, file: &str, start: &str) -> Result<Vec<Revision>, String> {
    followed_scan(root, file, start, &|| false)
}
fn followed_scan(
    root: &Path,
    file: &str,
    start: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Revision>, String> {
    let result = process::collect(
        preview_git(root).env("GIT_NO_LAZY_FETCH", "1").args([
            "--literal-pathspecs",
            "log",
            "--no-show-signature",
            "--no-ext-diff",
            "--no-textconv",
            "-64",
            "--follow",
            "--diff-filter=AMTR",
            "--format=%H%x00%as %an · %s",
            "--name-status",
            "-z",
            start,
            "--",
            file,
        ]),
        2 * 1024 * 1024,
        cancelled,
    )?;
    if !result.status.success() {
        return Err("No history from this revision".into());
    }
    let utf8 = std::str::from_utf8(&result.stdout).map_err(|_| "Cannot follow a non-UTF-8 path")?;
    let mut parts = utf8.split_terminator('\0');
    let mut entries = Vec::new();
    while let Some(hash) = parts.next() {
        if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Unexpected history record".into());
        }
        let label = parts.next().ok_or("Missing commit subject")?;
        let status = parts.next().ok_or("Missing status")?.trim();
        let first = parts.next().ok_or("Missing path")?;
        let path = if status.starts_with('R') {
            parts.next().ok_or("Missing rename destination")?
        } else {
            first
        };
        entries.push(Revision {
            path: path.into(),
            hash: hash.into(),
            label: label.chars().take(240).collect(),
            thumbnail: Default::default(),
            texture: None,
        })
    }
    Ok(entries)
}
pub(super) fn exact_pair(
    root: &Path,
    file: &str,
    ids: [String; 2],
) -> Result<Vec<Revision>, String> {
    let mut revisions = vec![];
    for input in ids {
        let id = input.trim();
        if !(7..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Enter two commit IDs (7–64 hexadecimal digits).".into());
        }
        let result = process::collect(
            preview_git(root).args([
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{id}^{{commit}}"),
            ]),
            128,
            &|| false,
        )?;
        let hash = String::from_utf8_lossy(&result.stdout).trim().to_owned();
        if !result.status.success()
            || !matches!(hash.len(), 40 | 64)
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(format!("Commit {id} is ambiguous or unavailable locally."));
        }
        revisions.push(Revision {
            path: file.into(),
            label: format!("Commit {}", &hash[..12]),
            hash,
            thumbnail: Default::default(),
            texture: None,
        });
    }
    Ok(revisions)
}
#[derive(Default)]
pub(super) struct Timeline {
    ids: [String; 2],
    exact: bool,
    follow: bool,
    animation_checked: bool,
    slideshow: bool,
    next_at: f64,
    sizes: HistoryLoad<Vec<Option<u64>>>,
    show_sizes: bool,
    stats: Option<HistoryLoad<Vec<String>>>,
    save: Option<(Source, PathBuf, HistoryLoad<String>)>,
    list: HistoryLoad<Vec<Revision>>,
    selected: [usize; 2],
    pictures: Option<images::Images>,
    inspector: Option<Box<Inspector>>,
}
impl Timeline {
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        root: &Path,
        source: &Source,
        image: bool,
        height: f32,
    ) {
        chrome::heading(tools, "Revision history");
        let file = source.name();
        if tools
            .checkbox(&mut self.follow, "Follow renames from this commit or HEAD")
            .changed()
        {
            *self = Self {
                follow: self.follow,
                ..Default::default()
            };
        }
        tools.collapsing("Compare commit IDs", |ui| {
            ui.weak(
                "Use local commit IDs at this exact path. Choose Follow renames for moved files.",
            );
            for (label, id) in ["Before", "After"].into_iter().zip(&mut self.ids) {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.add(
                        chrome::field(id)
                            .char_limit(64)
                            .desired_width(ui.available_width()),
                    );
                });
            }
            chrome::bar(ui, |ui| {
                if ui.button("Compare").clicked() {
                    *self = Self {
                        ids: self.ids.clone(),
                        exact: true,
                        selected: [0, 1],
                        ..Default::default()
                    };
                }
                if self.exact && ui.button("All revisions").clicked() {
                    *self = Self {
                        ids: self.ids.clone(),
                        ..Default::default()
                    };
                }
            });
        });
        let start = match source {
            Source::Blob(spec) => spec
                .split(':')
                .next()
                .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .unwrap_or("HEAD"),
            _ => "HEAD",
        }
        .to_owned();
        let follow = self.follow;
        let path = root.to_owned();
        let name = file.to_owned();
        let ids = self.ids.clone();
        let exact = self.exact;
        let Some(list) = self.list.request(ui, false, move |cancelled| {
            if exact {
                exact_pair(&path, &name, ids)
            } else if follow {
                followed_scan(&path, &name, &start, cancelled)
            } else {
                revisions_scan(&path, &name, cancelled)
            }
        }) else {
            return;
        };
        if list.is_empty() {
            ui.weak("No commits at this exact path.");
            return;
        }
        let old = self.selected;
        ui.weak(if exact {
            "Selected commits · A is Before and B is After"
        } else if follow {
            "Up to 64 revisions including renames · choose A and B"
        } else {
            "All refs · up to 64 revisions at this path · choose A and B"
        });
        chrome::bar(tools, |ui| {
            if ui.button("Older B").clicked() {
                self.selected[1] = (self.selected[1] + 1).min(list.len() - 1);
                self.slideshow = false;
            }
            if ui.button("Newer B").clicked() {
                self.selected[1] = self.selected[1].saturating_sub(1);
                self.slideshow = false;
            }
            if exact {
                self.slideshow = false;
            } else if reduced_motion(ui.ctx()) {
                self.slideshow = false;
                ui.weak("Reduced motion · use Older or Newer");
            } else if list.len() > 1 {
                let now = ui.input(|i| i.time);
                if ui.switch(&mut self.slideshow, "Slideshow").changed() {
                    self.next_at = now;
                }
                if self.slideshow {
                    if now >= self.next_at {
                        let newer = if self.selected[1] == 0 {
                            list.len() - 2
                        } else {
                            self.selected[1] - 1
                        };
                        self.selected = [newer + 1, newer];
                        self.next_at = now + 4.;
                    }
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs_f64(
                            (self.next_at - now).clamp(0.01, 4.),
                        ));
                }
            }
            ui.switch(&mut self.show_sizes, "Blob sizes");
            if ui
                .button(if self.stats.is_some() {
                    "Close statistics"
                } else {
                    "Asset statistics"
                })
                .clicked()
            {
                self.stats = if self.stats.is_some() {
                    None
                } else {
                    Some(HistoryLoad::Idle)
                };
            }
            if let Some(rev) = list.get(self.selected[1]) {
                if ui.button("Open B commit").clicked() {
                    self.slideshow = false;
                    RevisionAction::Open(rev.hash.clone()).queue(ui, root);
                }
                if ui
                    .add_enabled(
                        restorable(&rev.path),
                        egui::Button::new("Review restore B…").small(),
                    )
                    .on_hover_text(format!(
                        "Open Recovery for {} at its historical path. Review before running.",
                        rev.path
                    ))
                    .clicked()
                {
                    self.slideshow = false;
                    RevisionAction::Restore {
                        hash: rev.hash.clone(),
                        path: rev.path.clone(),
                    }
                    .queue(ui, root);
                }
                if ui.add_enabled(!matches!(self.save,Some((_,_,HistoryLoad::Reading(..)))),egui::Button::new("Save B copy…")).on_hover_text("Save the exact Git blob as a new file. LFS pointer blobs remain pointers. Existing files are never replaced.").clicked(){
                    self.slideshow=false;
                    if let Some(dest)=rfd::FileDialog::new().set_file_name(format!("revision-{}.bin",&rev.hash[..8])).save_file(){
                        self.save=Some((Source::Blob(format!("{}:{}",rev.hash,rev.path)),dest,HistoryLoad::Idle));
                    }
                }
            }
        });
        if let Some((src, dest, load)) = &mut self.save {
            let (src, dest, root) = (src.clone(), dest.clone(), root.to_owned());
            if let Some(message) = load.get(ui, move || save_copy(&src, &root, &dest)) {
                ui.weak(message.as_str());
            }
        }
        if let Some(load) = &mut self.stats {
            let root = root.to_owned();
            let sources = list
                .iter()
                .take(8)
                .map(|r| Source::Blob(format!("{}:{}", r.hash, r.path)))
                .collect::<Vec<_>>();
            ui.weak("First eight revisions · measured in sequence · up to 32 MiB before the last request");
            if let Some(rows) = load.request(ui, false, move |cancelled| {
                let mut rows = vec![];
                let mut budget = 32 * 1024 * 1024i64;
                for src in sources {
                    if cancelled() || budget <= 0 {
                        break;
                    }
                    let label = match stats::measure(&root, &src) {
                        Ok((bytes, values)) => {
                            budget -= bytes;
                            let details = values
                                .into_iter()
                                .map(|(k, v)| format!("{k} {v}"))
                                .collect::<Vec<_>>()
                                .join(" · ");
                            format!("{} · {bytes} B · {details}", src.revision())
                        }
                        Err(_) => format!("{} · unavailable", src.revision()),
                    };
                    rows.push(label);
                }
                Ok(rows)
            }) {
                ScrollArea::vertical()
                    .id_salt("revision statistics")
                    .max_height(126.)
                    .show(ui, |ui| {
                        for (i, label) in rows.iter().enumerate() {
                            if ui.choice(i == self.selected[1], label).clicked() {
                                self.selected[1] = i;
                                self.slideshow = false;
                            }
                        }
                    });
            }
        }
        if self.show_sizes {
            let root = root.to_owned();
            let specs = list
                .iter()
                .map(|r| format!("{}:{}", r.hash, r.path))
                .collect::<Vec<_>>();
            if let Some(sizes) = self.sizes.request(ui, false, move |cancelled| {
                blob_sizes(&root, &specs, cancelled)
            }) {
                let max = sizes.iter().flatten().max().copied().unwrap_or(1).max(1);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 42.),
                    egui::Sense::hover(),
                );
                let step = rect.width() / list.len() as f32;
                for (i, size) in sizes.iter().enumerate() {
                    let left = rect.left() + step * i as f32;
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(left, rect.top()),
                        egui::vec2(step, 42.),
                    );
                    let label = size.map_or("Unavailable".to_owned(), |n| format!("{n} bytes"));
                    if ui
                        .interact(cell, ui.id().with(("size", i)), egui::Sense::click())
                        .on_hover_text(format!("{} · {label}", list[i].label))
                        .clicked()
                    {
                        self.selected[1] = i;
                        self.slideshow = false
                    }
                    if let Some(n) = size {
                        let color = if i == self.selected[1] {
                            ui.visuals().selection.bg_fill
                        } else {
                            ui.visuals().text_color()
                        };
                        let h = (40. * (*n as f32 / max as f32)).max(1.);
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(left, rect.bottom() - h),
                                egui::vec2((step - 1.).max(1.), h),
                            ),
                            0.,
                            color,
                        );
                    }
                }
                ui.weak(
                    "Newest first · Git blob bytes including LFS pointer sizes · click to set B",
                );
            }
        }
        let w = ui.available_width();
        let cols = ((w / 185.) as usize).max(1);
        let visual =
            !options(ui.ctx()).no_thumbnails && gallery::picture(&Source::Disk(file.to_owned()));
        let mut visible = BTreeSet::new();
        let tile_height = if visual { 144. } else { 78. };
        ScrollArea::vertical()
            .id_salt("revisions")
            .max_height(tile_height + 6.)
            .show_rows(ui, tile_height, list.len().div_ceil(cols), |ui, range| {
                for row in range {
                    ui.columns(cols, |columns| {
                        for (j, col) in columns.iter_mut().enumerate() {
                            let i = row * cols + j;
                            let Some(rev) = list.get_mut(i) else { break };
                            visible.insert(i);
                            col.push_id(i, |ui| {
                                if visual {
                                    let src = Source::Blob(format!("{}:{}", rev.hash, rev.path));
                                    let path = root.to_owned();
                                    ui.allocate_ui(egui::vec2(ui.available_width(), 60.), |ui| {
                                        if rev.texture.is_none() {
                                            if rev
                                                .thumbnail
                                                .thumbnail(ui, move || thumb::thumbnail(&path, src))
                                                .is_some()
                                            {
                                                let HistoryLoad::Ready(Ok(thumbnail)) =
                                                    std::mem::take(&mut rev.thumbnail)
                                                else {
                                                    return;
                                                };
                                                rev.texture = Some(ui.ctx().load_texture(
                                                    "revision",
                                                    thumbnail,
                                                    Default::default(),
                                                ));
                                            }
                                        }
                                        if let Some(tex) = &rev.texture {
                                            ui.add(
                                                egui::Image::new(tex)
                                                    .max_height(60.)
                                                    .max_width(ui.available_width()),
                                            );
                                        }
                                    });
                                }
                                ui.add(egui::Label::new(&rev.label).truncate())
                                    .on_hover_text(format!("{}\n{}", rev.path, rev.label));
                                ui.horizontal(|ui| {
                                    for (side, label) in ["A", "B"].iter().enumerate() {
                                        if ui.choose(&mut self.selected[side], i, *label).clicked()
                                        {
                                            self.slideshow = false;
                                        }
                                    }
                                    if ui
                                        .button(&rev.hash[..8])
                                        .on_hover_text("Copy commit SHA")
                                        .clicked()
                                    {
                                        ui.ctx().copy_text(rev.hash.clone())
                                    }
                                });
                            });
                        }
                    });
                }
            });
        // Only retain thumbnail textures for the visible rows.
        for (index, revision) in list.iter_mut().enumerate() {
            if !visible.contains(&index) {
                revision.texture = None;
                revision.thumbnail = HistoryLoad::Idle;
            }
        }
        if self.selected != old {
            self.animation_checked = false;
            self.pictures = None;
            self.inspector = None
        }
        if self.selected[0] == self.selected[1] {
            ui.weak("Select another revision to compare.");
            return;
        }
        let sources = self
            .selected
            .map(|i| Source::Blob(format!("{}:{}", list[i].hash, list[i].path)));
        let labels = self.selected.map(|i| &list[i].hash[..8]);
        let height = (height - tile_height - 25.).max(100.);
        ui.label(format!("A {} → B {}", labels[0], labels[1]));
        let inspector = self.inspector.get_or_insert_with(|| {
            let mut viewer = Inspector::for_sources(&sources);
            viewer.historical = true;
            if !image {
                viewer.active = Some(true);
            }
            Box::new(viewer)
        });
        let image = image || inspector.discovered_image();
        inspector.navigate(ui, &sources, image, false);
        if !inspector.content(ui, tools, root, &sources, height, image) && image {
            if std::mem::take(&mut inspector.invalidate_image) {
                self.pictures = None;
                self.animation_checked = false;
            }
            let pictures = self
                .pictures
                .get_or_insert_with(|| images::Images::load(root, &sources, ui.ctx()));
            pictures.draw_with(ui, tools, labels, height);
            if pictures.animated && !self.animation_checked {
                self.animation_checked = true;
                inspector.open_animation();
                ui.ctx().request_repaint();
            }
        } else {
            images::Images::suspend(&mut self.pictures)
        }
    }
}

pub(in crate::review) fn blob_sizes(
    root: &Path,
    specs: &[String],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Option<u64>>, String> {
    let mut request = Vec::new();
    for spec in specs {
        if spec.contains(['\n', '\r', '\0'])
            || spec.len() > 8192
            || request.len() + spec.len() + 1 > 1024 * 1024
        {
            return Err("Invalid or oversized Git size request".into());
        }
        request.extend_from_slice(spec.as_bytes());
        request.push(b'\n');
    }
    let result = process::exchange(
        preview_git(root).args(["cat-file", "--batch-check=%(objectsize)", "--buffer"]),
        Some(request),
        2 * 1024 * 1024,
        cancelled,
    )?;
    let sizes = String::from_utf8_lossy(&result.stdout)
        .lines()
        .map(|s| s.parse().ok())
        .collect::<Vec<_>>();
    if !result.status.success() || sizes.len() != specs.len() {
        return Err("Blob sizes unavailable".into());
    }
    Ok(sizes)
}
#[test]
fn paths_follow_renames() {
    let temp = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| output(temp.path(), args).unwrap();
    run(&["init"]);
    fs::write(temp.path().join("old name.obj"), "v 1 2 3").unwrap();
    let save = || {
        run(&[
            "-c",
            "user.name=Example",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-m",
            "example",
        ])
    };
    run(&["add", "-A"]);
    save();
    run(&["mv", "old name.obj", "new.obj"]);
    save();
    let list = followed(temp.path(), "new.obj", "HEAD").unwrap();
    assert_eq!(list[0].path, "new.obj");
    assert_eq!(list[1].path, "old name.obj");
    assert_eq!(
        blob_sizes(
            temp.path(),
            &["HEAD:new.obj".into(), "HEAD~1:old name.obj".into()],
            &|| false
        )
        .unwrap(),
        vec![Some(7), Some(7)]
    );
}

fn save_copy(src: &Source, root: &Path, path: &Path) -> Result<String, String> {
    if !matches!(src, Source::Blob(_)) {
        return Err("Expected a committed blob".into());
    }
    let data = src.bytes(root, 32)?;
    write_new(path, &data)?;
    Ok(format!(
        "Saved {} bytes from {} to {}",
        data.len(),
        src.revision(),
        path.display()
    ))
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing destination folder")?;
    let mut file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|_| "Cannot create a copy in that folder")?;
    use std::io::Write;
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "Failed to write the copy")?;
    file.persist_noclobber(path)
        .map_err(|_| "Choose a new filename in a writable folder")?;
    Ok(())
}
#[test]
fn historical_copy_never_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("version.bin");
    write_new(&p, b"first").unwrap();
    assert!(write_new(&p, b"second").is_err());
    assert_eq!(fs::read(&p).unwrap(), b"first");
}

// The action editor trims values and expands placeholders. Refuse paths that
// would be changed by that transformation.
fn restorable(path: &str) -> bool {
    !path.is_empty()
        && path.trim() == path
        && !path.starts_with('-')
        && !path.contains(['\0', '\n', '\r', '{', '}', '\\', ':'])
        && path.split('/').all(|s| {
            !matches!(s, "" | "." | "..")
                && !s.trim_end_matches([' ', '.']).eq_ignore_ascii_case(".git")
        })
}
#[test]
fn restore_preserves_literal_paths() {
    assert!(restorable("art/[one] two.png"));
    for path in [
        "",
        "../a",
        "art/.git/config",
        "/a",
        "-n",
        "a ",
        "{repo}",
        "a\nb",
    ] {
        assert!(!restorable(path));
    }
}

#[test]
fn missing_objects_do_not_block_pipes() {
    let root = tempfile::tempdir().unwrap();
    output(root.path(), &["init"]).unwrap();
    let specs = vec![format!(":0:{}", "x".repeat(256)); 1024];
    let result = blob_sizes(root.path(), &specs, &|| false).unwrap();
    assert_eq!(result, vec![None; 1024]);
}

#[test]
fn reject_invalid_size_batches_before_starting_git() {
    let dir = tempfile::tempdir().unwrap();
    for spec in ["a\nb".into(), "a\0b".into(), "x".repeat(8193)] {
        assert!(blob_sizes(dir.path(), &[spec], &|| false)
            .unwrap_err()
            .contains("Invalid"));
    }
    assert_eq!(
        blob_sizes(dir.path(), &["HEAD:x".into()], &|| true).unwrap_err(),
        "Cancelled"
    );
}
