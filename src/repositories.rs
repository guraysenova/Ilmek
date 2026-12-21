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
                self.refresh(false);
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
