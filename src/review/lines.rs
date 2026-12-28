use super::*;
use std::{io::Write, process::Stdio};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Stage,
    Unstage,
    Discard,
}

#[derive(Default)]
pub(super) struct Selection {
    pub enabled: bool,
    pub selected: BTreeSet<usize>,
    pub confirm: bool,
    anchor: Option<usize>,
}
impl Selection {
    pub fn gutter(&mut self, ui: &mut Ui, index: usize, rows: &[Row]) {
        if !self.enabled {
            return;
        }
        if !matches!(rows[index].kind, '+' | '-') {
            ui.allocate_space(egui::vec2(16., 18.));
            return;
        }
        let checked = self.selected.contains(&index);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(16., 18.), egui::Sense::click());
        let center = rect.center();
        let icon = egui::Rect::from_center_size(center, egui::vec2(14., 14.));
        let fg = ui.visuals().text_color();
        let painter = ui.painter();
        if checked {
            painter.rect_filled(icon, 3., fg);
            let ink = ui.visuals().panel_fill;
            let joint = center + egui::vec2(-1., 3.);
            painter.line_segment([center + egui::vec2(-4., 0.), joint], (1.8, ink));
            painter.line_segment([joint, center + egui::vec2(4., -3.)], (1.8, ink));
        } else {
            if response.hovered() {
                painter.rect_filled(icon, 3., fg.gamma_multiply(0.2));
            }
            painter.rect_stroke(
                icon,
                3.,
                (1., fg.gamma_multiply(0.65)),
                egui::StrokeKind::Inside,
            );
            painter.hline(icon.shrink(3.5).x_range(), center.y, (1.5, fg));
            if rows[index].kind == '+' {
                painter.vline(center.x, icon.shrink(3.5).y_range(), (1.5, fg));
            }
        }
        if response
            .on_hover_text("Select line · Shift-click for a range")
            .clicked()
        {
            let first = if ui.input(|i| i.modifiers.shift) {
                self.anchor.unwrap_or(index)
            } else {
                index
            };
            for i in first.min(index)..=first.max(index) {
                if matches!(rows[i].kind, '+' | '-') {
                    if checked {
                        self.selected.remove(&i);
                    } else {
                        self.selected.insert(i);
                    }
                }
            }
            self.anchor = Some(index);
            self.confirm = false;
        }
    }
}

impl Preview {
    pub fn actions(
        &mut self,
        ui: &mut Ui,
        staged: bool,
        locked: bool,
        mode: Mode,
    ) -> Option<Action> {
        let s = &mut self.selection;
        s.enabled = !locked
            && !self.inspector.showing_asset()
            && self.adds + self.dels > 0
            && !images::Images::supported(&self.sources)
            && !self.text.contains('\u{fffd}')
            && !self
                .text
                .lines()
                .take_while(|l| !l.starts_with("@@ "))
                .any(|l| l.contains("120000") || l.contains("160000"))
            && matches!(mode, Mode::Split | Mode::Unified);
        if !s.enabled {
            return None;
        }
        let mut action = None;
        chrome::bar(ui, |ui| {
            let n = s.selected.len();
            if n == 0 {
                ui.weak("Select lines in the gutter · Shift-click for a range");
            } else if s.confirm {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    if n == self.adds + self.dels && matches!(self.sources[0], Source::Absent) {
                        "Delete this new file? This cannot be undone.".to_string()
                    } else {
                        format!("Discard {n} selected changes? This cannot be undone.")
                    },
                );
                if ui.button("Cancel").clicked() {
                    s.confirm = false;
                }
                if ui.button("Confirm discard").clicked() {
                    s.confirm = false;
                    action = Some(Action::Discard);
                }
            } else {
                if ui
                    .button(format!(
                        "{} selected ({n})",
                        if staged { "Unstage" } else { "Stage" }
                    ))
                    .clicked()
                {
                    action = Some(if staged {
                        Action::Unstage
                    } else {
                        Action::Stage
                    });
                }
                if !staged && ui.button("Discard selected…").clicked() {
                    s.confirm = true;
                }
                if ui.small_button("Clear").clicked() {
                    s.selected.clear();
                    s.anchor = None;
                }
            }
        });
        action
    }

    pub fn apply(&self, p: &Path, file: &str, new: bool, action: Action) -> Result<(), String> {
        let staged = action == Action::Unstage;
        // A no-index patch stays identical when a new file becomes tracked.
        // Check the index separately before reversing a creation patch.
        if new {
            let check = git(p)
                .args([
                    "--literal-pathspecs",
                    "ls-files",
                    "--stage",
                    "-z",
                    "--",
                    file,
                ])
                .output()
                .map_err(|e| e.to_string())?;
            if !check.status.success() || !check.stdout.is_empty() {
                return Err("File is now tracked. Reload and select the lines again.".into());
            }
        }
        if changes::patch(p, file, staged, new)? != self.text {
            return Err("File changed since preview. Reload and select the lines again.".into());
        }
        let patch = self.partial(file, action)?;
        let mut cmd = git(p);
        cmd.args(["apply", "--whitespace=nowarn"]);
        if action != Action::Discard {
            cmd.arg("--cached");
        }
        if action != Action::Stage {
            cmd.arg("--reverse");
        }
        let mut child = cmd
            .arg("-")
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let write = child.stdin.take().unwrap().write_all(patch.as_bytes());
        let result = child.wait_with_output().map_err(|e| e.to_string())?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned());
        }
        write.map_err(|e| e.to_string())
    }

    // Keep the side Git will apply against intact. On the other side, turn
    // unchecked removals into context and omit unchecked additions (vice versa
    // when reversing). Preserve raw line endings and Git's EOF markers.
    fn partial(&self, file: &str, action: Action) -> Result<String, String> {
        let selected = &self.selection.selected;
        if selected.is_empty()
            || self.text.contains('\u{fffd}')
            || file.chars().any(char::is_control)
        {
            return Err("Cannot apply this line selection.".into());
        }
        let reverse = action != Action::Stage;
        let (header, body) = self.text.split_once("\n@@ ").ok_or("No text changes")?;
        if header.contains("120000")
            || header.contains("160000")
            || header.contains("old mode 120")
            || self
                .text
                .lines()
                .filter(|l| l.starts_with("diff --git "))
                .count()
                != 1
        {
            return Err("Use whole-file actions for this file type.".into());
        }
        let added = header.contains("\nnew file mode ");
        let deleted = header.contains("\ndeleted file mode ");
        let all = selected.len() == self.adds + self.dels;
        let mut patch = if (added && (!reverse || all)) || (deleted && (reverse || all)) {
            format!("{header}\n")
        } else {
            let name = file.replace('\\', "\\\\").replace('"', "\\\"");
            format!("diff --git \"a/{name}\" \"b/{name}\"\n--- \"a/{name}\"\n+++ \"b/{name}\"\n")
        };
        let raw = format!("@@ {body}");
        let lines: Vec<_> = raw.split_inclusive('\n').collect();
        if lines.len() != self.rows.len() {
            return Err("Unexpected patch format.".into());
        }
        let mut delta = 0isize;
        let mut groups = self
            .split
            .split(|pair| pair[0].is_some_and(|i| self.rows[i].kind == '@'));
        let _ = groups.next();
        let headers = self.rows.iter().filter(|row| row.kind == '@');
        for (hunk, head) in groups.zip(headers) {
            if !hunk
                .iter()
                .flatten()
                .flatten()
                .any(|i| selected.contains(i))
            {
                continue;
            }
            let anchor = head
                .text
                .split_whitespace()
                .nth(if reverse { 2 } else { 1 })
                .and_then(|v| v.get(1..)?.split(',').next()?.parse::<isize>().ok())
                .ok_or("Bad hunk header")?;
            let mut counts = [0isize; 2];
            let mut eof = [false; 2];
            let mut data = String::new();
            for pair in hunk {
                for (side, idx) in pair.iter().enumerate() {
                    let Some(i) = *idx else { continue };
                    if side == 1 && pair[0] == pair[1] {
                        continue;
                    }
                    let mut kind = self.rows[i].kind;
                    if kind == '\\' {
                        continue;
                    }
                    if kind != ' ' && !selected.contains(&i) {
                        if kind == if reverse { '-' } else { '+' } {
                            continue;
                        }
                        kind = ' ';
                    }
                    let marker = lines.get(i + 1).filter(|l| l.starts_with("\\ "));
                    for col in 0..2 {
                        if kind == ['+', '-'][col] {
                            continue;
                        }
                        if eof[col] {
                            return Err("Select both sides of the final line to preserve its missing newline.".into());
                        }
                        counts[col] += 1;
                        eof[col] = marker.is_some();
                    }
                    data.push(kind);
                    data.push_str(&lines[i][1..]);
                    if let Some(marker) = marker {
                        data.push_str(marker);
                    }
                }
            }
            let base = usize::from(reverse);
            let mut starts = [anchor; 2];
            starts[1 - base] = anchor + delta + isize::from(counts[base] == 0)
                - isize::from(counts[1 - base] == 0);
            delta += counts[1 - base] - counts[base];
            patch.push_str(&format!(
                "@@ -{},{} +{},{} @@\n{data}",
                starts[0], counts[0], starts[1], counts[1]
            ));
        }
        Ok(patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FILE: &str = "code [1].rs";
    struct Repo(PathBuf);
    impl Drop for Repo {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    impl Repo {
        fn setup(name: &str, base: &str) -> Self {
            let root = std::env::temp_dir().join(format!("gd-lines-{name}-{}", std::process::id()));
            fs::create_dir(&root).unwrap();
            let repo = Self(root);
            repo.git(&["init"]);
            repo.git(&["config", "core.autocrlf", "false"]);
            if !base.is_empty() {
                repo.write(base);
                repo.git(&["add", "-A"]);
                repo.git(&[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.org",
                    "commit",
                    "--no-gpg-sign",
                    "-m",
                    "base",
                ]);
            }
            repo
        }
        fn git(&self, args: &[&str]) {
            output(&self.0, args).unwrap();
        }
        fn write(&self, text: &str) {
            fs::write(self.0.join(FILE), text).unwrap();
        }
        fn disk(&self) -> String {
            fs::read_to_string(self.0.join(FILE)).unwrap()
        }
        fn index(&self) -> String {
            Source::Blob(format!(":0:{FILE}")).read(&self.0).unwrap()
        }
        fn select(&self, staged: bool, new: bool, want: &[&str]) -> Preview {
            let text = changes::patch(&self.0, FILE, staged, new).unwrap();
            let mut view = Preview::new(text, new, [Source::Absent, Source::Absent]);
            for (i, row) in view.rows.iter().enumerate() {
                if want.contains(&row.text.as_str()) {
                    view.selection.selected.insert(i);
                }
            }
            assert_eq!(view.selection.selected.len(), want.len(), "{}", view.text);
            view
        }
        fn edit(&self, action: Action, new: bool, want: &[&str]) {
            self.select(action == Action::Unstage, new, want)
                .apply(&self.0, FILE, new, action)
                .unwrap()
        }
    }
    #[test]
    fn selected_lines_recheck_in_the_worker_before_mutation() {
        let r = Repo::setup("background", "base\n");
        r.write("base\nadded\n");
        let mut app = Dashboard::default();
        app.desk.paths = vec![r.0.clone()];
        let queue = |app: &mut Dashboard, view, action| {
            app.file_work(
                r.0.clone(),
                changes::FileWork::Apply(Box::new(view), FILE.into(), false, action),
            );
            let events = app.rx.take().unwrap().into_iter().collect::<Vec<_>>();
            assert!(matches!(
                events.as_slice(),
                [Event::Status(..), Event::Files(..), Event::FileReview(..)]
            ));
            events.into_iter().last().unwrap()
        };
        let stale = r.select(false, false, &["+added"]);
        r.write("base\nexternal\n");
        assert!(matches!(
            queue(&mut app, stale, Action::Discard),
            Event::FileReview(_, Err(_))
        ));
        assert_eq!(r.disk(), "base\nexternal\n");
        assert!(matches!(
            queue(
                &mut app,
                r.select(false, false, &["+external"]),
                Action::Stage
            ),
            Event::FileReview(_, Ok(changes::FileReview::Applied(_)))
        ));
        assert_eq!(r.index(), r.disk());
        app.file_work(r.0.clone(), changes::FileWork::Draft);
        assert!(
            matches!(app.rx.take().unwrap().recv().unwrap(),Event::FileReview(_,Ok(changes::FileReview::Draft(text))) if text.contains("+external"))
        );
    }
    #[test]
    fn partial_replacements_preserve_adjacent_lines_and_staging() {
        let r = Repo::setup("adjacent", "a\nb\nc\nd\n");
        r.write("a\nB\nC\nd\n");
        r.edit(Action::Stage, false, &["-b", "+B"]);
        assert_eq!(r.index(), "a\nB\nc\nd\n");
        assert_eq!(r.disk(), "a\nB\nC\nd\n");
        r.edit(Action::Discard, false, &["-c", "+C"]);
        assert_eq!(r.disk(), r.index());
        r.edit(Action::Unstage, false, &["-b", "+B"]);
        assert_eq!(r.index(), "a\nb\nc\nd\n");
        assert_eq!(r.disk(), "a\nB\nc\nd\n");
    }
    #[test]
    fn new_and_deleted_files() {
        let r = Repo::setup("new", "");
        r.write("one\ntwo\nthree\n");
        r.edit(Action::Discard, true, &["+two"]);
        assert_eq!(r.disk(), "one\nthree\n");
        r.edit(Action::Stage, true, &["+three"]);
        assert_eq!(r.index(), "three\n");
        r.edit(Action::Stage, false, &["+one"]);
        r.edit(Action::Unstage, false, &["+three"]);
        assert_eq!(r.index(), "one\n");
        assert_eq!(r.disk(), "one\nthree\n");
        let r = Repo::setup("delete", "a\nb\nc\n");
        fs::remove_file(r.0.join(FILE)).unwrap();
        r.edit(Action::Stage, false, &["-b"]);
        assert_eq!(r.index(), "a\nc\n");
        r.edit(Action::Discard, false, &["-c"]);
        assert_eq!(r.disk(), "c\n");
    }
    #[test]
    fn multi_hunk_and_stale_discard() {
        let base = (0..30).map(|i| format!("line{i}\n")).collect::<String>();
        let r = Repo::setup("multi", &base);
        let changed = base
            .replace("line2\n", "line2\ninsert\n")
            .replace("line25\n", "");
        r.write(&changed);
        let stale = r.select(false, false, &["+insert"]);
        r.write(&changed.replace("insert", "external"));
        assert!(stale.apply(&r.0, FILE, false, Action::Discard).is_err());
        assert!(r.disk().contains("external"));
        r.write(&changed);
        r.edit(Action::Stage, false, &["+insert", "-line25"]);
        assert_eq!(r.index(), changed);
        r.edit(Action::Unstage, false, &["-line25"]);
        assert_eq!(r.index(), base.replace("line2\n", "line2\ninsert\n"));
        assert_eq!(r.disk(), changed);
    }
    #[test]
    fn reject_discard_after_external_add() {
        let r = Repo::setup("tracked", "");
        r.write("one\ntwo\n");
        let preview = r.select(false, true, &["+one", "+two"]);
        r.git(&["add", "-A"]);
        assert!(preview.apply(&r.0, FILE, true, Action::Discard).is_err());
        assert_eq!(r.disk(), r.index());
    }
    #[test]
    fn one_line_actions_and_discard_only_unstaged_changes() {
        let r = Repo::setup("single", "a\nb\n");
        r.write("a\ninsert\nb\nextra\n");
        r.edit(Action::Stage, false, &["+insert"]);
        r.edit(Action::Discard, false, &["+extra"]);
        assert_eq!(r.index(), "a\ninsert\nb\n");
        assert_eq!(r.disk(), r.index());
        r.edit(Action::Unstage, false, &["+insert"]);
        assert_eq!(r.index(), "a\nb\n");
        assert_eq!(r.disk(), "a\ninsert\nb\n");
    }
    #[test]
    fn raw_line_endings() {
        let r = Repo::setup("endings", "x\r\ny\r\nz");
        r.write("X\r\nY\r\nZ");
        r.edit(Action::Stage, false, &["-y", "+Y"]);
        assert_eq!(r.index(), "x\r\nY\r\nz");
        r.edit(Action::Discard, false, &["-z", "+Z"]);
        assert_eq!(r.disk(), "X\r\nY\r\nz");
    }
}
