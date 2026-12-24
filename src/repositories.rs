use super::*;

pub fn ignored(path: &Path, folders: &BTreeSet<PathBuf>) -> bool {
    if folders.is_empty() {
        return false;
    }
    path.ancestors().any(|p| folders.contains(p)) || {
        #[cfg(windows)]
        {
            folders.iter().any(|folder| {
                let mut parts = path.components();
                folder.components().all(|part| {
                    parts
                        .next()
                        .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
                })
            })
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

impl Settings {
    pub fn has_workspace(&self) -> bool {
        self.root.is_some()
            || self
                .categories
                .iter()
                .any(|c| !c.folders.is_empty() || !c.members.is_empty())
    }
    // Old settings contain only paths referenced by user choices. Never walk a
    // directory to fill a missing cache, and distinguish an intentionally empty list.
    pub fn saved_paths(&mut self) -> BTreeSet<PathBuf> {
        let mut saved = self.repositories.take().unwrap_or_else(|| {
            self.selected
                .iter()
                .chain(&self.prefs.favorites)
                .chain(&self.prefs.tabs)
                .chain(&self.prefs.auto_pull)
                .chain(self.categories.iter().flat_map(|c| &c.members))
                .cloned()
                .collect()
        });
        let allowed = |path: &Path| {
            !path.iter().any(|part| {
                part == ".git" || self.prefs.excluded.split(',').any(|v| part == v.trim())
            })
        };
        saved.retain(|path| {
            path.is_absolute()
                && !path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                && (self.root.iter().chain(&self.prefs.roots)
                    .chain(self.categories.iter().flat_map(|c| &c.folders))
                    .any(|root| path.strip_prefix(root).is_ok_and(allowed))
                    // Unlinking stops discovery without forgetting existing members.
                    || (self.categories.iter().any(|c| c.members.contains(path)) && allowed(path)))
        });
        self.repositories = Some(saved.clone());
        saved.retain(|path| !ignored(path, &self.ignored));
        saved
    }
}

pub fn unavailable_reason(path: &Path) -> Option<String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Some("Folder missing. It may have moved or the drive is offline.".into())
        }
        Err(e) => return Some(format!("Cannot access folder: {e}")),
        Ok(m) if !m.is_dir() => {
            return Some("The saved path is no longer a repository folder.".into())
        }
        _ => {}
    }
    match path.join(".git").try_exists() {
        Ok(true) => None,
        Ok(false) => Some("Git metadata missing. This folder is no longer a checkout.".into()),
        Err(e) => Some(format!("Cannot read Git metadata: {e}")),
    }
}

impl Dashboard {
    pub fn start_workspace(&mut self) {
        if !self.settings.has_workspace() {
            return;
        }
        self.tray_background = true;
        self.check_workspace(false, true, BTreeSet::new());
    }

    fn delete_saved_entry(&mut self, path: &Path) {
        self.unavailable.remove(path);
        self.status = format!(
            "{} available · {} unavailable",
            self.repos.len(),
            self.unavailable.len()
        );
        if let Some(saved) = &mut self.settings.repositories {
            saved.remove(path);
        }
        self.settings.selected.remove(path);
        self.settings.prefs.favorites.remove(path);
        self.settings.prefs.tabs.retain(|p| p != path);
        self.settings.prefs.auto_pull.remove(path);
        self.settings.prefs.notes.remove(path);
        for category in &mut self.settings.categories {
            category.members.remove(path);
        }
    }

    pub fn unavailable_rows(&mut self, ui: &mut egui::Ui, ready: bool) -> bool {
        if self.unavailable.is_empty() || self.editing {
            return false;
        }
        let prefs = &self.settings.prefs;
        let query = prefs.query.to_lowercase();
        let mut delete = None;
        let mut shown = false;
        let mut trust_path = None;
        let visible: Vec<_> = self
            .unavailable
            .iter()
            .filter_map(|(path, reason)| {
                if self
                    .category
                    .is_some_and(|i| !self.settings.categories[i].includes(path))
                    || (self.nav.selected_only && !self.settings.selected.contains(path))
                    || !desk::matches_filter(
                        &prefs.filter,
                        None,
                        prefs.favorites.contains(path),
                        true,
                    )
                    || !query
                        .split_whitespace()
                        .all(|term| path.to_string_lossy().to_lowercase().contains(term))
                {
                    None
                } else {
                    Some((path, reason))
                }
            })
            .collect();
        let bulk = trust::bulk_button(
            ui,
            visible
                .iter()
                .filter_map(|(p, r)| (r.as_str() == OWNERSHIP).then_some(*p)),
            ready,
        );
        let height = if self.repos.is_empty() {
            ui.available_height()
        } else {
            (ui.available_height() * 0.36).max(94.)
        };
        egui::ScrollArea::vertical()
            .id_salt("unavailable repositories")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (path, reason) in visible {
                    shown = true;
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(ready, egui::Button::new("Delete entry"))
                            .on_hover_text("Forget this saved path only. No files will be deleted.")
                            .clicked()
                        {
                            delete = Some(path.clone());
                        }
                        ui.vertical(|ui| {
                            ui.add_enabled(
                                false,
                                egui::Label::new(
                                    egui::RichText::new(path.display().to_string()).strong(),
                                )
                                .truncate(),
                            )
                            .on_disabled_hover_text(path.display().to_string());
                            ui.add(egui::Label::new(egui::RichText::new(reason).weak()).wrap());
                            if trust::button(ui, reason, ready) {
                                trust_path = Some(path.clone());
                            }
                        });
                    });
                    ui.separator();
                }
            });
        if let Some(paths) = bulk {
            self.request_trust_paths(paths);
        } else if let Some(path) = trust_path {
            self.request_trust(path);
        }
        if let Some(path) = delete {
            self.delete_saved_entry(&path);
            self.persist();
        }
        shown
    }
}

#[derive(Debug, PartialEq)]
pub struct Preview {
    path: PathBuf,
    canonical: PathBuf,
    status: String,
    head: String,
    worktrees: String,
}

impl Preview {
    fn read(path: PathBuf) -> Result<Self, String> {
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;
        if !path.is_absolute()
            || canonical.parent().is_none()
            || path.is_symlink()
            || !path.join(".git").is_dir()
            || path.join(".git").is_symlink()
            || dirs::home_dir()
                .and_then(|p| p.canonicalize().ok())
                .is_some_and(|home| home.starts_with(&canonical))
            || !valid(&path)
        {
            return Err("Only a standalone repository folder can be sent to Trash.".into());
        }
        let worktrees = output(&path, &["worktree", "list", "--porcelain"])?;
        if worktrees
            .lines()
            .filter(|l| l.starts_with("worktree "))
            .count()
            != 1
        {
            return Err("This repository has linked worktrees. Manage them in Git first.".into());
        }
        let head = output(&path, &["rev-parse", "--verify", "HEAD"])
            .unwrap_or_else(|_| "No commit".into());
        let status = output(
            &path,
            &["status", "--short", "--branch", "--untracked-files=normal"],
        )?;
        Ok(Self {
            path,
            canonical,
            status,
            head,
            worktrees,
        })
    }

    fn apply(self, send: impl FnOnce(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
        if Self::read(self.path.clone())? != self {
            return Err("Repository changed. Review it again before deleting.".into());
        }
        send(&self.path)?;
        Ok(self.path)
    }
}

impl Dashboard {
    pub fn forget_tree(&mut self, path: &Path) {
        let folders = BTreeSet::from([path.to_owned()]);
        let keep = |p: &PathBuf| !ignored(p, &folders);
        self.repos.retain(keep);
        self.unavailable.retain(|p, _| keep(p));
        if !self.settings.ignored.contains(path) {
            if let Some(saved) = &mut self.settings.repositories {
                saved.retain(keep);
            }
        }
        self.details.retain(|p, _| keep(p));
        self.results.retain(|p, _| keep(p));
        self.settings.prefs.tabs.retain(keep);
        let browser = &mut self.desk.browser;
        browser.checked_local.retain(keep);
        browser.local.retain(|_, paths| {
            paths.retain(keep);
            !paths.is_empty()
        });
    }

    pub fn ignore_folder(&mut self, path: PathBuf) {
        self.settings.ignored.insert(path.clone());
        self.forget_tree(&path);
        self.persist();
    }

    pub fn ignored_folders(&mut self, ui: &mut egui::Ui) {
        ui.strong("Ignored repositories and folders");
        ui.weak("Scans skip each folder and everything inside it.");
        ui.add_enabled_ui(self.rx.is_none(), |ui| {
            if ui.button("Ignore folder…").clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.ignore_folder(path);
                }
            }
            let mut restore = None;
            for p in &self.settings.ignored {
                ui.horizontal(|ui| {
                    if ui.button("Unignore").clicked() {
                        restore = Some(p.clone());
                    }
                    ui.add(egui::Label::new(p.display().to_string()).wrap());
                });
            }
            if let Some(path) = restore {
                self.settings.ignored.remove(&path);
                self.persist();
                self.check_workspace(false, false, BTreeSet::new());
            }
        });
    }

    pub fn preview_delete(&mut self, path: PathBuf) {
        if self.rx.is_some() || !self.repos.contains(&path) {
            return;
        }
        self.error.clear();
        self.status = "Checking repository…".into();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(Event::DeletePreview(Preview::read(path)));
        });
    }

    pub fn delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(preview) = &self.deletion else {
            return;
        };
        let mut confirmed = false;
        let mut cancelled = false;
        let response = egui::Modal::new(egui::Id::new("delete repository")).show(ctx, |ui| {
            ui.set_max_width((ctx.screen_rect().width() - 48.).clamp(120., 460.));
            ui.heading("Delete local repository?");
            ui.add(egui::Label::new(preview.path.display().to_string()).wrap());
            ui.label(
                "The entire folder goes to the system Trash or Recycle Bin. This includes \
                local history, unpushed commits, ignored files and nested repositories. \
                The remote stays intact.",
            );
            ui.add(egui::Label::new(format!("HEAD · {}", preview.head)).wrap());
            egui::ScrollArea::vertical()
                .max_height(140.)
                .show(ui, |ui| {
                    ui.monospace(&preview.status);
                });
            ui.horizontal_wrapped(|ui| {
                cancelled = ui.button("Cancel").clicked();
                confirmed = ui
                    .add_enabled(self.rx.is_none(), egui::Button::new("Move folder to Trash"))
                    .clicked();
            });
        });
        if confirmed {
            let preview = self.deletion.take().unwrap();
            let (tx, rx) = channel();
            self.rx = Some(rx);
            thread::spawn(move || {
                let result = preview.apply(|p| trash::delete(p).map_err(|e| e.to_string()));
                let _ = tx.send(Event::Deleted(result));
            });
        } else if cancelled || response.should_close() {
            self.deletion = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_startup_fetches_only_known_paths_and_preserves_missing_entries() {
        let root = std::env::temp_dir().join(format!("ilmek-startup-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let run = |p: &Path, args: &[&str]| output(p, args).unwrap();
        run(
            &root,
            &["init", "--bare", "--initial-branch=main", "remote.git"],
        );
        run(&root, &["clone", "remote.git", "writer"]);
        let writer = root.join("writer");
        let commit = |msg: &str| {
            run(
                &writer,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.org",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "--allow-empty",
                    "-m",
                    msg,
                ],
            )
        };
        commit("first");
        run(&writer, &["push", "origin", "main"]);
        run(&root, &["clone", "remote.git", "saved"]);
        let repo = root.join("saved");
        fs::write(repo.join("local"), "untouched").unwrap();
        commit("second");
        run(&writer, &["push", "origin", "main"]);
        let missing = root.join("missing");
        let offline = root.join("offline");
        run(&root, &["init", "offline"]);
        run(&offline, &["remote", "add", "origin", "../not-a-remote"]);
        let mut app = Dashboard::default();
        app.settings.root = Some(root.clone());
        app.settings.selected.insert(missing.clone());
        app.settings.repositories = Some(BTreeSet::from([
            repo.clone(),
            missing.clone(),
            offline.clone(),
        ]));
        app.settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
        app.start_workspace();
        assert!(app.repos.contains(&repo));
        let events: Vec<_> = app.rx.take().unwrap().into_iter().collect();
        assert!(!events
            .iter()
            .any(|e| matches!(e, Event::Scanning(..) | Event::Found(..))));
        let (tx, rx) = channel();
        for e in events {
            tx.send(e).unwrap();
        }
        drop(tx);
        app.rx = Some(rx);
        app.poll(&egui::Context::default());
        assert!(!app.repos.contains(&writer));
        assert!(!app.repos.contains(&missing));
        assert!(app.settings.selected.contains(&missing));
        assert!(app.unavailable[&missing].contains("missing"));
        assert!(app.details[&offline]
            .as_ref()
            .unwrap()
            .fetch_error
            .is_some());
        assert_eq!(app.details[&repo].as_ref().unwrap().counts, Some((0, 1)));
        assert_eq!(fs::read_to_string(repo.join("local")).unwrap(), "untouched");
        app.refresh(false);
        let events: Vec<_> = app.rx.take().unwrap().into_iter().collect();
        assert!(events.iter().any(|e|matches!(e,Event::Found(paths,_,_) if paths.contains(&writer)&&paths.contains(&missing))));
        fs::create_dir(&missing).unwrap();
        fs::write(missing.join("keep"), "safe").unwrap();
        app.delete_saved_entry(&missing);
        assert!(!app.settings.saved_paths().contains(&missing));
        assert!(!app.settings.selected.contains(&missing));
        assert!(missing.join("keep").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_settings_and_unavailable_rows() {
        let root = std::env::temp_dir();
        let missing = root.join("missing-project");
        let mut app = Dashboard::default();
        app.settings = serde_json::from_value(
            serde_json::json!({"root":root,"selected":[missing],"prefs":{"start_fetch":false}}),
        )
        .unwrap();
        assert!(app.settings.saved_paths().contains(&missing));
        app.settings.ignored.insert(missing.clone());
        assert!(app.settings.saved_paths().is_empty());
        app.settings.ignored.clear();
        assert!(app.settings.saved_paths().contains(&missing));
        app.unavailable
            .insert(missing.clone(), "Folder missing. Check the path.".into());
        for (width, dark) in [(360., true), (960., false)] {
            let ctx = egui::Context::default();
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 540.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.panel(ui, true, &mut vec![]);
                });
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
            assert!(labels.contains(&"Delete entry"));
            assert!(labels.iter().any(|t| t.contains("Folder missing")));
            assert!(!labels.iter().any(|t| t.contains("No saved repositories")));
        }
    }

    #[test]
    fn ignored_subtrees_survive_reload_and_unignore() {
        let root = std::env::temp_dir().join(format!("ilmek-ignore-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let blocked = root.join("demo");
        let nested = blocked.join("app");
        let sibling = root.join("demo-two");
        for repo in [&blocked, &nested, &sibling] {
            fs::create_dir(repo).unwrap();
            output(repo, &["init"]).unwrap();
        }
        fs::create_dir(blocked.join("invalid")).unwrap();
        fs::write(blocked.join("invalid/.git"), "broken").unwrap();
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.ignored.is_empty());
        settings.ignored.insert(blocked.clone());
        let mut saved: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(
            scan_root(root.clone(), "", &saved.ignored),
            (vec![sibling], 0)
        );
        assert_eq!(scan_root(nested.clone(), "", &saved.ignored), (vec![], 0));
        saved.ignored.remove(&blocked);
        assert_eq!(
            scan_root(blocked.clone(), "", &saved.ignored),
            (vec![blocked, nested], 1)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn trash_requires_an_unchanged_preview() {
        let path = std::env::temp_dir().join(format!("ilmek-delete-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        assert!(Preview::read(path.clone()).is_err());
        output(&path, &["init"]).unwrap();
        let before = Preview::read(path.clone()).unwrap();
        fs::write(path.join("local.txt"), "untracked").unwrap();
        assert!(before.apply(|_| panic!("stale preview")).is_err());
        let preview = Preview::read(path.clone()).unwrap();
        assert!(preview.status.contains("local.txt"));
        let mut app = Dashboard::default();
        app.deletion = Some(preview);
        app.settings.ignored.insert(path.join("ignored"));
        for dark in [true, false] {
            let ctx = egui::Context::default();
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360., 540.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.ignored_folders(ui));
                app.delete_dialog(ctx);
            });
            assert!(!frame.shapes.is_empty());
        }
        let mut called = false;
        app.deletion
            .take()
            .unwrap()
            .apply(|p| {
                assert_eq!(p, path);
                called = true;
                Ok(())
            })
            .unwrap();
        assert!(called);
        let sibling = path.with_file_name("sibling");
        app.repos = vec![path.clone(), path.join("child"), sibling.clone()];
        app.settings.selected.insert(path.clone());
        app.forget_tree(&path);
        assert_eq!(app.repos, vec![sibling]);
        assert!(app.settings.selected.contains(&path));
        fs::remove_dir_all(path).unwrap();
    }
}
