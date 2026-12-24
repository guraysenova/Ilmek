use super::*;

struct Preview {
    selected: bool,
    path: PathBuf,
    directory: String,
}

fn directory(path: &Path) -> Result<String, String> {
    if !path.is_absolute() || path.parent().is_none() {
        return Err("Choose a specific repository folder.".into());
    }
    let value = path.to_str().ok_or("Git trust requires a UTF-8 path.")?;
    #[cfg(windows)]
    let value = value.replace('\\', "/");
    #[cfg(windows)]
    let value = if let Some(share) = value.strip_prefix("//?/UNC/") {
        format!("//{share}")
    } else {
        value.strip_prefix("//?/").unwrap_or(&value).to_owned()
    };
    if value.contains('*')
        || value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err("This path cannot be safely displayed or trusted by Ilmek.".into());
    }
    Ok(value.to_owned())
}

impl Preview {
    fn read(path: PathBuf) -> Result<Self, String> {
        if !path.is_absolute() || checkout(&path) != Err(OWNERSHIP) {
            return Err("Git no longer reports an ownership block here. Scan again.".into());
        }
        let directory = directory(&path.canonicalize().map_err(|e| e.to_string())?)?;
        Ok(Self {
            path,
            directory,
            selected: false,
        })
    }

    fn apply(&self) -> Result<PathBuf, String> {
        let current = Self::read(self.path.clone())?;
        if current.directory != self.directory {
            return Err("The repository path changed. Scan again before trusting it.".into());
        }
        // Only add the reviewed canonical checkout. Never read or edit the local config here.
        let result = git(&std::env::temp_dir())
            .args([
                "config",
                "--global",
                "--add",
                "safe.directory",
                &self.directory,
            ])
            .output()
            .map_err(|e| format!("Cannot start Git: {e}"))?;
        if !result.status.success() {
            return Err("Git could not update your global configuration. Check its permissions and try again.".into());
        }
        checkout(&current.path).map_err(|reason| {
            format!("Git saved the trust setting but could not open the checkout. {reason}")
        })?;
        Ok(current.path)
    }
}

pub(super) fn button(ui: &mut egui::Ui, reason: &str, ready: bool) -> bool {
    reason == OWNERSHIP
        && ui
            .add_enabled(ready, egui::Button::new("Trust repository…"))
            .on_hover_text("Review this checkout before changing Git’s trust settings")
            .clicked()
}

pub(super) fn bulk_button<'a>(
    ui: &mut egui::Ui,
    paths: impl Iterator<Item = &'a PathBuf>,
    ready: bool,
) -> Option<Vec<PathBuf>> {
    let paths: Vec<_> = paths.collect();
    let label = format!("Trust blocked repositories… ({})", paths.len());
    (paths.len() > 1 && ui.add_enabled(ready, egui::Button::new(label)).clicked())
        .then(|| paths.into_iter().cloned().collect())
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Step {
    Single,
    Choose,
    Confirm,
}

pub(super) struct Review {
    entries: Vec<Preview>,
    skipped: Vec<String>,
    step: Step,
}

pub(super) struct Outcome {
    trusted: Vec<(PathBuf, Result<RepoStatus, String>)>,
    errors: Vec<String>,
}

impl Review {
    fn read(paths: Vec<PathBuf>) -> Result<Self, String> {
        let single = paths.len() == 1;
        let mut seen = BTreeSet::new();
        let mut entries = Vec::new();
        let mut skipped = Vec::new();
        for path in paths {
            match Preview::read(path.clone()) {
                Ok(mut entry) => {
                    if seen.insert(entry.directory.clone()) {
                        entry.selected = single;
                        entries.push(entry);
                    }
                }
                Err(reason) => skipped.push(format!("{} · {reason}", path.display())),
            }
        }
        if entries.is_empty() {
            return Err(skipped.join("\n"));
        }
        Ok(Self {
            entries,
            skipped,
            step: if single { Step::Single } else { Step::Choose },
        })
    }

    fn selected(&self) -> usize {
        self.entries.iter().filter(|p| p.selected).count()
    }

    fn apply(self) -> Outcome {
        let mut outcome = Outcome {
            trusted: vec![],
            errors: vec![],
        };
        // All writes target the same global Git config. Recheck and apply serially.
        for entry in self.entries.into_iter().filter(|p| p.selected) {
            match entry.apply() {
                Ok(path) => {
                    let status = inspect_checkout(&path, false);
                    outcome.trusted.push((path, status));
                }
                Err(e) => outcome.errors.push(format!("{} · {e}", entry.directory)),
            }
        }
        outcome
    }

    fn show_paths(&mut self, ui: &mut egui::Ui, height: f32) {
        let choosing = self.step == Step::Choose;
        if choosing {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "{} of {} selected",
                    self.selected(),
                    self.entries.len()
                ));
                let all = ui.button("Select all").clicked();
                if ui.button("Clear selection").clicked() || all {
                    for entry in &mut self.entries {
                        entry.selected = all;
                    }
                }
            });
        }
        egui::ScrollArea::vertical()
            .id_salt(("trust paths", choosing))
            .max_height(height)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                for entry in &mut self.entries {
                    let label = RichText::new(&entry.directory).monospace();
                    if choosing {
                        ui.checkbox(&mut entry.selected, label);
                    } else if entry.selected {
                        ui.add(egui::Label::new(label).wrap());
                    }
                }
                if choosing && !self.skipped.is_empty() {
                    ui.separator();
                    ui.strong("Unavailable for trust");
                    for reason in &self.skipped {
                        ui.add(egui::Label::new(reason).wrap());
                    }
                }
            });
    }
}

impl Dashboard {
    pub(super) fn request_trust(&mut self, path: PathBuf) {
        self.request_trust_paths(vec![path]);
    }

    pub(super) fn request_trust_paths(&mut self, paths: Vec<PathBuf>) {
        if self.rx.is_some()
            || self.trust.is_some()
            || paths.is_empty()
            || paths
                .iter()
                .any(|p| self.unavailable.get(p).map(String::as_str) != Some(OWNERSHIP))
        {
            return;
        }
        self.error.clear();
        self.status = "Checking repository ownership…".into();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(Event::TrustPreview(Review::read(paths)));
        });
    }

    pub(super) fn finish_trust(&mut self, outcome: Outcome) {
        let count = outcome.trusted.len();
        let failed = outcome.errors.len();
        let mut unavailable = 0;
        for (path, status) in outcome.trusted {
            self.unavailable.remove(&path);
            if let Err(index) = self.repos.binary_search(&path) {
                self.repos.insert(index, path.clone());
            }
            unavailable += usize::from(status.is_err());
            self.details.insert(path, status);
        }
        self.status = format!("{count} trusted · {failed} failed");
        if unavailable > 0 {
            self.status
                .push_str(&format!(" · {unavailable} local statuses unavailable"));
        }
        self.error = outcome.errors.join("\n");
    }

    pub(super) fn trust_dialog(&mut self, ctx: &egui::Context, unlocked: bool) {
        let Some(review) = &mut self.trust else {
            return;
        };
        let mut cancel = false;
        let mut confirm = false;
        let choosing = review.step == Step::Choose;
        let single = review.step == Step::Single;
        let modal = egui::Modal::new(egui::Id::new(("trust repository", choosing)))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(18.))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                ui.set_width((screen.width() - 64.).clamp(140., if single { 450. } else { 560. }));
                ui.spacing_mut().item_spacing.y = 10.;
                if choosing {
                    ui.heading("Choose repositories to trust");
                    ui.label("Git blocked these checkouts because they belong to another user.");
                } else if single {
                    ui.heading("Trust this repository?");
                    ui.label("Git blocked this checkout because it belongs to another user.");
                } else {
                    ui.heading("Confirm repository trust");
                }
                let extra = if choosing { 250. } else { 320. };
                review.show_paths(ui, (screen.height() - extra).clamp(58., 300.));
                if !choosing {
                    ui.label(concat!(
                        "Git will add only the listed paths to safe.directory in your global ",
                        "configuration. Other Git clients using it will trust them too."
                    ));
                    ui.strong(concat!(
                        "Git can read repository settings and run hooks. ",
                        "Continue only if you trust everyone who can modify these files."
                    ));
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let back = ui.button("Cancel");
                    if ctx.memory(|m| m.focused().is_none()) {
                        back.request_focus();
                    }
                    cancel = back.clicked();
                    if review.step == Step::Confirm && ui.button("Back").clicked() {
                        review.step = Step::Choose;
                    }
                    let count = review.selected();
                    let label = if choosing {
                        format!("Review selected ({count})")
                    } else if single {
                        "Trust repository".to_owned()
                    } else {
                        format!("Trust selected ({count})")
                    };
                    let enabled = unlocked && count > 0;
                    if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                        if choosing {
                            review.step = Step::Confirm;
                        } else {
                            confirm = true;
                        }
                    }
                });
            });
        if cancel || modal.should_close() {
            self.trust = None;
        } else if confirm {
            let review = self.trust.take().unwrap();
            self.status = "Updating Git trust…".into();
            let (tx, rx) = channel();
            self.rx = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(Event::Trusted(review.apply()));
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_rejects_ambiguous_paths() {
        for path in [
            PathBuf::from("."),
            std::env::temp_dir().join("*"),
            std::env::temp_dir().join("two\nlines"),
        ] {
            assert!(directory(&path).is_err());
        }
    }

    #[test]
    fn trust_only_after_confirmation() {
        // Use a separate process so the fixture never changes other tests' Git environment.
        let root = std::env::temp_dir().join(format!("ilmek-trust-{}", std::process::id()));
        if std::env::var_os("ILMEK_TRUST_FIXTURE").is_none() {
            fs::create_dir(&root).unwrap();
            // Match the child's getcwd() when TMPDIR goes through a symlink
            // (notably /var -> /private/var on macOS).
            #[cfg(unix)]
            let root = root.canonicalize().unwrap();
            let config = root.join("isolated.gitconfig");
            let project = root.join("project with spaces");
            let sibling = root.join("other");
            for path in [
                &project,
                &sibling,
                &root.join("api"),
                &root.join("web"),
                &root.join("moved"),
            ] {
                fs::create_dir(path).unwrap();
                output(path, &["init"]).unwrap();
            }
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "trust::tests::trust_only_after_confirmation",
                    "--nocapture",
                ])
                .current_dir(&root)
                .env("ILMEK_TRUST_FIXTURE", "1")
                .env("GIT_CONFIG_GLOBAL", &config)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_COUNT", "0")
                .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            assert!(config.exists());
            fs::remove_dir_all(root).unwrap();
            return;
        }
        let root = std::env::current_dir().unwrap();
        let config = root.join("isolated.gitconfig");
        assert_eq!(
            std::env::var_os("GIT_CONFIG_GLOBAL").unwrap(),
            config.as_os_str()
        );
        assert!(!config.exists());
        let project = root.join("project with spaces");
        let mut app = Dashboard::default();
        let ctx = egui::Context::default();
        app.unavailable.insert(project.clone(), OWNERSHIP.into());
        let poll = |app: &mut Dashboard| {
            let (tx, rx) = channel();
            for event in app.rx.take().unwrap() {
                tx.send(event).unwrap();
            }
            drop(tx);
            app.rx = Some(rx);
            app.poll(&ctx);
        };
        let render = |app: &mut Dashboard, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(760., 620.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.trust_dialog(ctx, true),
            )
        };
        let click = |app: &mut Dashboard, button: &str| {
            let _ = render(app, vec![]);
            let frame = render(app, vec![]);
            let pos = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == button => {
                        Some(t.pos + egui::vec2(3., t.galley.size().y.min(16.) * 0.5))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Missing control {button}"));
            for pressed in [true, false] {
                let _ = render(
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        };
        for button in ["Cancel", "Trust repository"] {
            app.request_trust(project.clone());
            poll(&mut app);
            assert!(app.trust.is_some(), "{}", app.error);
            assert!(!config.exists());
            click(&mut app, button);
            assert!(app.trust.is_none());
            if button == "Cancel" {
                assert!(!config.exists() && app.rx.is_none());
            }
        }
        poll(&mut app);
        assert!(app.error.is_empty(), "{}", app.error);
        assert_eq!(app.repos, vec![project.clone()]);
        assert!(app.details[&project].is_ok());
        assert!(app.unavailable.is_empty());
        assert_eq!(checkout(&root.join("other")), Err(OWNERSHIP));
        assert_eq!(
            output(
                &project,
                &["config", "--global", "--get-all", "safe.directory"]
            )
            .unwrap(),
            directory(&project.canonicalize().unwrap()).unwrap()
        );

        let api = root.join("api");
        let web = root.join("web");
        let moved = root.join("moved");
        let other = root.join("other");
        let paths = vec![api.clone(), moved.clone(), web.clone(), other.clone()];
        for path in &paths {
            app.unavailable.insert(path.clone(), OWNERSHIP.into());
        }
        let before = fs::read(&config).unwrap();
        for cancel in [true, false] {
            app.request_trust_paths(paths.clone());
            poll(&mut app);
            assert_eq!(app.trust.as_ref().unwrap().selected(), 0);
            click(&mut app, "Review selected (0)");
            assert!(app.trust.as_ref().unwrap().step == Step::Choose);
            click(&mut app, "Select all");
            assert_eq!(app.trust.as_ref().unwrap().selected(), 4);
            click(&mut app, "Clear selection");
            assert_eq!(app.trust.as_ref().unwrap().selected(), 0);
            for path in [&api, &moved, &web] {
                let label = directory(&path.canonicalize().unwrap()).unwrap();
                click(&mut app, &label);
            }
            click(&mut app, "Review selected (3)");
            assert!(app.trust.as_ref().unwrap().step == Step::Confirm);
            click(&mut app, "Back");
            assert_eq!(app.trust.as_ref().unwrap().selected(), 3);
            click(&mut app, "Review selected (3)");
            assert_eq!(fs::read(&config).unwrap(), before);
            if cancel {
                click(&mut app, "Cancel");
                assert!(app.trust.is_none() && app.rx.is_none());
                assert_eq!(fs::read(&config).unwrap(), before);
            } else {
                fs::rename(&moved, root.join("elsewhere")).unwrap();
                click(&mut app, "Trust selected (3)");
                poll(&mut app);
            }
        }
        assert!(app.error.contains("moved"));
        assert!(app.status.contains("2 trusted · 1 failed"));
        for path in [&api, &web] {
            assert!(app.details[path].is_ok());
            assert!(!app.unavailable.contains_key(path));
        }
        assert_eq!(checkout(&other), Err(OWNERSHIP));
        let trusted = output(
            &project,
            &["config", "--global", "--get-all", "safe.directory"],
        )
        .unwrap();
        let expected = [project, api, web].map(|p| directory(&p.canonicalize().unwrap()).unwrap());
        assert_eq!(trusted.lines().collect::<Vec<_>>(), expected);
    }
}
