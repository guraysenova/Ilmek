use super::*;
use egui::Ui;

#[derive(Default)]
pub(crate) struct Overview {
    logs: [String; 2],
    pub(super) operation: Option<&'static str>,
    error: Option<String>,
}

fn operation(path: &Path) -> Result<Option<&'static str>, String> {
    let dir = PathBuf::from(output(path, &["rev-parse", "--absolute-git-dir"])?);
    for (marker, name) in [
        ("rebase-merge", "rebase"),
        ("rebase-apply/rebasing", "rebase"),
        ("rebase-apply/applying", "mail patch"),
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
    ] {
        if dir.join(marker).try_exists().map_err(|e| e.to_string())? {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

fn logs(path: &Path, info: &RepoStatus) -> [String; 2] {
    let (ahead, behind) = info.counts.unwrap_or_default();
    [(behind, "HEAD..@{u}"), (ahead, "@{u}..HEAD")].map(|(count, range)| {
        if count == 0 {
            String::new()
        } else {
            output(path, &["log", "--oneline", "-8", range, "--"])
                .unwrap_or_else(|err| format!("Could not list commits · {err}"))
        }
    })
}

impl Dashboard {
    fn load_overview(&mut self, fetch: bool) {
        if self.rx.is_some() {
            return;
        }
        let path = self.desk.paths[0].clone();
        let sync = self.desk.page == "Sync";
        let cached_error = self
            .details
            .get(&path)
            .and_then(|v| v.as_ref().ok())
            .and_then(|s| s.fetch_error.clone());
        if fetch {
            askpass::reset();
        }
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.pane.tab = self.desk.page.clone();
        self.desk.overview = None;
        thread::spawn(move || {
            let mut view = Overview::default();
            let mut status = inspect(&path, fetch);
            if let Ok(info) = &mut status {
                if !fetch {
                    info.fetch_error = cached_error;
                }
                if sync {
                    view.logs = logs(&path, info);
                } else {
                    match operation(&path) {
                        Ok(op) => view.operation = op,
                        Err(e) => view.error = Some(e),
                    }
                    match read_changes(&path) {
                        Ok(files) => {
                            if info.conflicts
                                && !files.iter().any(|(code, _)| changes::conflicted(code))
                            {
                                view.error=Some("Git reported conflicts but the file list is incomplete. Reload or check git status.".into());
                            }
                            let _ = tx.send(Event::Files(path.clone(), files));
                        }
                        Err(e) => view.error = Some(e),
                    }
                }
            }
            let _ = tx.send(Event::Overview(path, status, view));
        });
    }

    pub(super) fn overview_ui(&mut self, ui: &mut Ui) {
        let sync = self.desk.page == "Sync";
        if self.pane.tab != self.desk.page {
            self.load_overview(false);
        }
        ui.horizontal_wrapped(|ui| {
            if sync {
                if ui
                    .button("Fetch")
                    .on_hover_text(
                        "Update remote tracking information without changing local files",
                    )
                    .clicked()
                {
                    self.load_overview(true);
                }
            }
            if ui
                .button("Reload")
                .on_hover_text("Refresh local information without fetching")
                .clicked()
            {
                self.load_overview(false);
            }
            if sync && self.desk.overview.is_some() {
                ui.weak("Based on the last fetch");
            }
            if self.desk.overview.is_none() {
                ui.spinner();
                ui.label(if sync {
                    "Checking commits…"
                } else {
                    "Checking files…"
                });
            }
        });
        let Some(view) = self.desk.overview.as_ref() else {
            return;
        };
        let Some(status) = self.details.get(&self.desk.paths[0]) else {
            interface::state_panel(
                ui,
                "Status unavailable",
                "Reload to check this repository again.",
            );
            return;
        };
        if let Some(error) = &view.error {
            interface::state_panel(ui, "Could not check conflicts", error);
            return;
        }
        match status {
            Err(e) => interface::state_panel(ui, "Repository status unavailable", &clean(e)),
            Ok(info) if sync => {
                if sync_summary(ui, info, &view.logs) {
                    self.smart_sync();
                }
            }
            Ok(_) => self.files_ui(ui),
        }
    }
}

fn sync_summary(ui: &mut Ui, info: &RepoStatus, logs: &[String; 2]) -> bool {
    if let Some(error) = &info.fetch_error {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Fetch failed. Showing cached tracking data.",
        )
        .on_hover_text(clean(error));
    }
    let Some(upstream) = &info.upstream else {
        if info.branch == "Detached HEAD" {
            interface::state_panel(
                ui,
                "Detached HEAD",
                "Switch to a local branch in Branches to compare it with its upstream.",
            );
        } else {
            interface::state_panel(ui,"No upstream configured","Open Branches → More Git actions & workflows → Publish branch to track a remote branch. Add a remote under More → Remotes if needed.");
        }
        return false;
    };
    let Some((ahead, behind)) = info.counts else {
        interface::state_panel(ui,"Comparison unavailable",&format!("Fetch to check whether {upstream} still exists. Check the tracking branch in Branches if counts remain unavailable."));
        return false;
    };
    if ahead == 0 && behind == 0 {
        let title = if info.fetch_error.is_some() {
            "Cached commits match"
        } else {
            "In sync"
        };
        interface::state_panel(
            ui,
            title,
            &format!(
                "{} and {upstream} point to the same commit. Nothing to pull or push.",
                info.branch
            ),
        );
    } else {
        if ahead > 0 && behind > 0 {
            interface::state_panel(ui,"Branches have diverged","Both sides have unique commits. Review History before choosing a merge or rebase. Fast-forward pull is unavailable.");
        }
        let card = |ui: &mut Ui, i: usize| {
            let (title, count, from, to, empty) = if i == 0 {
                (
                    "Incoming",
                    behind,
                    upstream,
                    &info.branch,
                    "Nothing to pull",
                )
            } else {
                ("Outgoing", ahead, &info.branch, upstream, "Nothing to push")
            };
            egui::Frame::group(ui.style())
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("{title} · {count}"))
                            .strong()
                            .size(18.)
                            .color(if count > 0 {
                                interface::accent(ui)
                            } else {
                                ui.visuals().text_color()
                            }),
                    );
                    ui.label(format!("{from} → {to}"));
                    ui.separator();
                    if count == 0 {
                        ui.weak(empty);
                    } else {
                        for line in logs[i].lines() {
                            ui.add(egui::Label::new(line).truncate())
                                .on_hover_text(line);
                        }
                        if count > 8 {
                            ui.weak(format!("Showing 8 of {count} commits"));
                        }
                    }
                });
        };
        if ui.available_width() < 600. {
            card(ui, 0);
            card(ui, 1);
        } else {
            ui.columns(2, |cols| {
                card(&mut cols[0], 0);
                card(&mut cols[1], 1);
            });
        }
    }
    if info.conflicts {
        ui.label("Resolve files in Conflicts before syncing.");
    } else if info.changed > 0 {
        ui.label("Uncommitted files are separate from these counts. Commit or stash them before automatic sync.");
    }
    sync_plan(info).is_some()
        && interface::primary(
            ui,
            if behind > 0 {
                "Review fast-forward pull"
            } else {
                "Review push"
            },
        )
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(app: &mut Dashboard, width: f32) -> String {
        let ctx = egui::Context::default();
        ctx.set_visuals(if width < 600. {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        });
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 800.),
            )),
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.desk_ui(ui));
        });
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.pos.x + t.galley.size().x <= width + 1. => {
                    Some(t.galley.text())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn sync_and_conflict_states() {
        let mut app = Dashboard::default();
        let path = PathBuf::from("/sample/project");
        app.desk.paths.push(path.clone());
        for width in [470., 1024.] {
            app.desk.page = "Sync".into();
            app.pane.tab = app.desk.page.clone();
            app.desk.overview = Some(Overview::default());
            let info = |counts| {
                Ok(RepoStatus {
                    branch: "main".into(),
                    upstream: Some("origin/main".into()),
                    counts,
                    ..Default::default()
                })
            };
            app.details.insert(path.clone(), info(Some((2, 3))));
            let text = labels(&mut app, width);
            for label in [
                "Incoming · 3",
                "origin/main → main",
                "Outgoing · 2",
                "main → origin/main",
                "Branches have diverged",
            ] {
                assert!(text.contains(label), "{text}");
            }
            assert!(!text.contains("Review push"));
            app.details.insert(path.clone(), info(Some((0, 1))));
            assert!(labels(&mut app, width).contains("Review fast-forward pull"));
            app.details.insert(path.clone(), info(Some((0, 0))));
            assert!(labels(&mut app, width).contains("In sync"));
            app.details.insert(path.clone(), info(None));
            assert!(labels(&mut app, width).contains("Comparison unavailable"));
            app.details.insert(path.clone(), Ok(RepoStatus::default()));
            assert!(labels(&mut app, width).contains("No upstream configured"));
            app.desk.page = "Conflicts".into();
            app.pane.tab = app.desk.page.clone();
            assert!(labels(&mut app, width).contains("No conflicts"));
            app.desk.overview.as_mut().unwrap().operation = Some("merge");
            app.desk.files = vec![("UU".into(), "file".into())];
            let text = labels(&mut app, width);
            assert!(text.contains("Both modified"), "{text}");
            assert!(!text.contains("Continue merge"));
            app.nav.file_filter = "missing".into();
            assert!(labels(&mut app, width).contains("No matching files"));
            app.nav.file_filter.clear();
            app.desk.files.clear();
            let text = labels(&mut app, width);
            assert!(
                text.contains("Continue merge") && text.contains("No unresolved files"),
                "{text}"
            );
        }
    }

    #[test]
    fn diverged_logs_and_merge_in_progress() {
        let root = std::env::temp_dir().join(format!("ilmek-overview-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        output(&root, &["init", "-b", "main"]).unwrap();
        let commit = |text: &str| {
            fs::write(root.join("file"), text).unwrap();
            output(&root, &["add", "file"]).unwrap();
            output(
                &root,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.org",
                    "commit",
                    "--no-gpg-sign",
                    "-m",
                    text,
                ],
            )
            .unwrap();
        };
        commit("base");
        output(&root, &["switch", "-c", "upstream"]).unwrap();
        commit("incoming");
        output(&root, &["switch", "main"]).unwrap();
        output(&root, &["branch", "--set-upstream-to=upstream"]).unwrap();
        commit("outgoing");
        let info = inspect(&root, false).unwrap();
        let [incoming, outgoing] = logs(&root, &info);
        assert!(incoming.ends_with("incoming") && outgoing.ends_with("outgoing"));
        assert_eq!(operation(&root).unwrap(), None);
        assert!(output(
            &root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "merge",
                "--no-edit",
                "upstream"
            ]
        )
        .is_err());
        assert_eq!(operation(&root).unwrap(), Some("merge"));
        assert!(inspect(&root, false).unwrap().conflicts);
        fs::write(root.join("file"), "resolved").unwrap();
        output(&root, &["add", "file"]).unwrap();
        assert!(!inspect(&root, false).unwrap().conflicts);
        assert_eq!(operation(&root).unwrap(), Some("merge"));
        fs::remove_dir_all(root).unwrap();
    }
}
