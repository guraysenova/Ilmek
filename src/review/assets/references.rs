//! Explicit, read-only reverse lookup. Candidates are text matches, not resolved links.
use super::*;
use std::io::Read;
fn candidates(root: &Path, source: &Source) -> Result<Vec<String>, String> {
    let file = source
        .name()
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.contains(['\r', '\n', '\0']))
        .ok_or("No searchable filename")?;
    let mut cmd = git(root);
    cmd.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args(["grep", "--no-textconv", "--threads=1", "-IlzF", "-e", file]);
    let mut prefix = String::new();
    match source {
        Source::Blob(s) if s.starts_with(":0:") => {
            cmd.arg("--cached");
        }
        Source::Blob(s) => {
            let id = s.split(':').next().unwrap_or("");
            if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("A committed revision is required for this side".into());
            }
            cmd.arg(id);
            prefix = format!("{id}:");
        }
        Source::Disk(_) => {}
        _ => return Ok(vec![]),
    }
    let mut child = cmd
        .arg("--")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| "Git unavailable")?;
    let mut bytes = vec![];
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > 1024 * 1024 {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Reference results exceed 1 MiB".into());
    }
    let status = child
        .wait()
        .map_err(|_| "Cannot complete reference search")?;
    if !matches!(status.code(), Some(0 | 1)) {
        return Err("Reference search unavailable".into());
    }
    Ok(bytes
        .split(|&b| b == 0)
        .filter_map(|v| {
            let raw = std::str::from_utf8(v).ok()?;
            let name = raw.strip_prefix(&prefix)?;
            (!name.is_empty() && name != source.name()).then(|| name.to_owned())
        })
        .take(512)
        .collect())
}
#[derive(Default)]
pub(super) struct References {
    load: HistoryLoad<[Vec<String>; 2]>,
    query: String,
}
impl References {
    pub(super) fn draw(&mut self, ui: &mut Ui, root: &Path, sources: &[Source; 2]) {
        ui.weak("Tracked text containing the filename · up to 512 paths per side · possible references only");
        let root = root.to_owned();
        let pair = sources.clone();
        let Some(results) = self.load.get(ui, move || {
            Ok([candidates(&root, &pair[0])?, candidates(&root, &pair[1])?])
        }) else {
            return;
        };
        ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Filter paths"));
        ui.columns(2, |cols| {
            for (i, col) in cols.iter_mut().enumerate() {
                col.strong(format!("{} · {}", ["Before", "After"][i], results[i].len()));
                ScrollArea::vertical()
                    .id_salt(("references", i))
                    .max_height(165.)
                    .show(col, |ui| {
                        for path in results[i].iter().filter(|p| p.contains(&self.query)) {
                            let mark = if results[1 - i].contains(path) {
                                ""
                            } else if i == 0 {
                                "− "
                            } else {
                                "+ "
                            };
                            if ui
                                .add(
                                    egui::Label::new(format!("{mark}{path}"))
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_text(format!("Copy {path}"))
                                .clicked()
                            {
                                ui.ctx().copy_text(path.clone())
                            }
                        }
                    });
            }
        });
    }
}
#[test]
fn lookup_in_each_source() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let run = |args: &[&str]| output(root, args).unwrap();
    run(&["init"]);
    fs::write(root.join("scene"), "texture.png").unwrap();
    run(&["add", "scene"]);
    run(&[
        "-c",
        "user.name=Example",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-m",
        "reference",
    ]);
    let id = run(&["rev-parse", "HEAD"]);
    fs::write(root.join("scene"), "none").unwrap();
    assert_eq!(
        candidates(root, &Source::Disk("texture.png".into()))
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        candidates(root, &Source::Blob(":0:texture.png".into())).unwrap(),
        ["scene"]
    );
    assert_eq!(
        candidates(root, &Source::Blob(format!("{}:texture.png", id.trim()))).unwrap(),
        ["scene"]
    );
}
