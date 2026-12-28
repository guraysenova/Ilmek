//! Explicit, read-only reverse lookup. Resolve a bounded subset of tracked text matches.
use super::*;

#[cfg(test)]
fn candidates(root: &Path, source: &Source) -> Result<Vec<String>, String> {
    search(root, source, None, &|| false)
}
fn search(
    root: &Path,
    source: &Source,
    old: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<String>, String> {
    let file = source
        .name()
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.contains(['\r', '\n', '\0']))
        .ok_or("No searchable filename")?;
    let mut cmd = preview_git(root);
    cmd.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args(["grep", "--no-textconv", "--threads=1", "-IlzF", "-e", file]);
    if let Some(other) = old.and_then(|n| n.rsplit('/').next()).filter(|&s| {
        s != file && !s.is_empty() && s.len() <= 512 && !s.contains(['\r', '\n', '\0'])
    }) {
        cmd.args(["-e", other]);
    }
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
    let result = process::collect(cmd.arg("--"), 1024 * 1024, cancelled)?;
    let status = result.status;
    let bytes = result.stdout;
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
#[derive(Clone)]
struct Hit {
    path: String,
    detail: Option<String>,
}

fn resolve(owner: &Source, text: &str, target: &str, old: Option<&str>) -> Option<String> {
    let ext = owner.name().rsplit('.').next()?.to_ascii_lowercase();
    let mut material = "";
    let mut found = None;
    for line in text.lines().take(16384).filter(|l| l.len() <= 2048) {
        let line = line.trim();
        let (kind, path) = match ext.as_str() {
            "mtl" | "obj" => {
                let Some((tag, value)) = line
                    .split('#')
                    .next()?
                    .trim()
                    .split_once(char::is_whitespace)
                else {
                    continue;
                };
                let value = value.trim();
                if tag == "newmtl" {
                    material = value;
                    continue;
                }
                if !matches!(
                    tag,
                    "map_Kd"
                        | "map_Ka"
                        | "map_Ke"
                        | "map_Pr"
                        | "map_Pm"
                        | "map_d"
                        | "map_Bump"
                        | "disp"
                        | "bump"
                        | "norm"
                        | "mtllib"
                ) {
                    continue;
                }
                let Some((_, path)) = material::texture_options(value) else {
                    continue;
                };
                (format!("{material} {tag}"), path)
            }
            "tscn" | "tres" if line.starts_with("[ext_resource ") => {
                let Some((_, rest)) = line.split_once("path=\"res://") else {
                    continue;
                };
                let Some((path, _)) = rest.split_once('"') else {
                    continue;
                };
                ("Godot resource (assuming repository root)".to_owned(), path)
            }
            "css" => {
                let Some((_, rest)) = line.split_once("url(") else {
                    continue;
                };
                let Some((path, _)) = rest.split_once(')') else {
                    continue;
                };
                ("CSS url".to_owned(), path.trim().trim_matches(['\'', '"']))
            }
            _ => continue,
        };
        let base = if matches!(ext.as_str(), "tscn" | "tres") {
            Source::Disk("project.godot".into())
        } else {
            owner.clone()
        };
        let Some(link) = base.related(path) else {
            continue;
        };
        if Some(link.name()) == old {
            return Some(format!("Check old path · {kind}"));
        }
        if link.name() == target {
            found = Some(kind)
        }
    }
    found
}

fn lookup(
    root: &Path,
    source: &Source,
    old: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Hit>, String> {
    thread_local! {
        static INDEX:std::cell::RefCell<cache::Cache<Vec<Hit>>>=std::cell::RefCell::new(cache::Cache::new(2*1024*1024));
    }
    // Only immutable commit snapshots can reuse a reverse lookup.
    let key = match source {
        Source::Blob(spec) if !spec.starts_with(':') => {
            use sha2::{Digest, Sha256};
            let mut hash = Sha256::new();
            hash.update(root.as_os_str().as_encoded_bytes());
            hash.update([0]);
            hash.update(spec);
            hash.update([0]);
            hash.update(old.unwrap_or(""));
            Some(cache::Key::new(&hash.finalize(), "references", 1))
        }
        _ => None,
    };
    if let Some(hit) = key
        .as_ref()
        .and_then(|k| INDEX.with(|c| c.borrow_mut().get(k)))
    {
        return Ok(hit);
    }
    let mut hits = vec![];
    if matches!(source, Source::Absent) {
        return Ok(hits);
    }
    let old_missing = old.is_some_and(|old| match source {
        Source::Disk(_) => Source::checked_path(root, old).ok().is_some_and(|p| {
            fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        }),
        Source::Blob(spec) => spec.strip_suffix(source.name()).is_some_and(|prefix| {
            timeline::blob_sizes(root, &[format!("{prefix}{old}")], cancelled)
                .is_ok_and(|v| v == [None])
        }),
        _ => false,
    });
    let mut remaining = 8 * 1024 * 1024;
    let mut reads = 0;
    for path in search(root, source, old, cancelled)? {
        if cancelled() {
            return Err("Cancelled".into());
        }
        let mut detail = None;
        if reads < 32
            && remaining >= 1024 * 1024
            && matches!(
                path.rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "mtl" | "obj" | "tscn" | "tres" | "css"
            )
        {
            let owner = match source {
                Source::Disk(_) => Source::Disk(path.clone()),
                Source::Blob(spec) => Source::Blob(format!(
                    "{}{path}",
                    spec.strip_suffix(source.name()).ok_or("Invalid source")?
                )),
                _ => continue,
            };
            reads += 1;
            if let Ok(data) = owner.bytes(root, 1) {
                remaining -= data.len();
                if let Ok(text) = std::str::from_utf8(&data) {
                    detail = resolve(&owner, text, source.name(), old);
                    if old_missing {
                        if let Some(reason) = detail
                            .as_mut()
                            .filter(|s| s.starts_with("Check old path · "))
                        {
                            *reason = reason.replacen(
                                "Check old path",
                                "Old path unavailable after rename",
                                1,
                            );
                        }
                    }
                }
            }
        }
        hits.push(Hit { path, detail });
    }
    if let Some(key) = key {
        let size = hits
            .iter()
            .map(|h| h.path.capacity() + h.detail.as_ref().map_or(0, String::capacity) + 128)
            .sum();
        INDEX.with(|c| c.borrow_mut().put(key, &hits, size));
    }
    Ok(hits)
}

#[derive(Default)]
pub(super) struct References {
    load: HistoryLoad<[Vec<Hit>; 2]>,
    query: String,
    resolved: bool,
}
impl References {
    pub(super) fn draw(&mut self, ui: &mut Ui, tools: &mut Ui, root: &Path, sources: &[Source; 2]) {
        chrome::heading(ui, "References");
        ui.weak("Up to 512 tracked filename matches per side · inspect up to 32 OBJ, MTL, Godot and CSS files per side");
        let root = root.to_owned();
        let pair = sources.clone();
        let Some(results) = self.load.request(ui, false, move |cancelled| {
            let before = lookup(&root, &pair[0], None, cancelled)?;
            if cancelled() {
                return Err("Cancelled".into());
            }
            let old = (!pair[0].name().is_empty() && pair[0].name() != pair[1].name())
                .then(|| pair[0].name());
            Ok([before, lookup(&root, &pair[1], old, cancelled)?])
        }) else {
            return;
        };
        chrome::heading(tools, "Reference filter");
        chrome::bar(tools, |ui| {
            ui.add(chrome::field(&mut self.query).hint_text("Filter paths or materials"));
            ui.checkbox(&mut self.resolved, "Resolved paths only");
        });
        comparison(ui, None, |col, i| {
            col.strong(format!("{} · {}", ["Before", "After"][i], results[i].len()));
            ScrollArea::vertical()
                .id_salt(("references", i))
                .max_height(165.)
                .show(col, |ui| {
                    for hit in &results[i] {
                        let path = &hit.path;
                        let detail = hit.detail.as_deref().unwrap_or("Filename match");
                        if (self.resolved && hit.detail.is_none())
                            || (!path.contains(&self.query) && !detail.contains(&self.query))
                        {
                            continue;
                        }
                        let mark = if results[1 - i].iter().any(|h| h.path == *path) {
                            ""
                        } else if i == 0 {
                            "− "
                        } else {
                            "+ "
                        };
                        if ui
                            .add(
                                egui::Button::new(format!("{mark}{path} · {detail}"))
                                    .truncate()
                                    .frame(false),
                            )
                            .on_hover_text(format!("{detail} · Copy {path}"))
                            .clicked()
                        {
                            ui.ctx().copy_text(path.clone())
                        }
                    }
                });
        });
    }
}
#[test]
fn relative_and_old_links() {
    let owner = Source::Blob(":0:obj/test.mtl".into());
    let text = "newmtl Clay\nmap_Kd -s 2 2 1 ../brick.png";
    assert_eq!(
        resolve(&owner, text, "brick.png", None).as_deref(),
        Some("Clay map_Kd")
    );
    assert!(resolve(&owner, text, "obj/brick.png", None).is_none());
    assert!(resolve(&owner, text, "new.png", Some("brick.png"))
        .unwrap()
        .contains("old path"));
    assert!(resolve(&owner, "map_Kd ../../brick.png", "brick.png", None).is_none());
    assert!(resolve(
        &Source::Disk("ui/site.css".into()),
        "src:url('../font.ttf')",
        "font.ttf",
        None
    )
    .is_some());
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

#[test]
fn distinguish_retained_and_missing_rename_targets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    output(root, &["init"]).unwrap();
    fs::write(root.join("test.mtl"), "newmtl paint\nmap_Kd original.png").unwrap();
    output(root, &["add", "test.mtl"]).unwrap();
    let search = || {
        lookup(
            root,
            &Source::Disk("renamed.png".into()),
            Some("original.png"),
            &|| false,
        )
        .unwrap()[0]
            .detail
            .clone()
            .unwrap()
    };
    assert!(search().contains("unavailable"));
    fs::write(root.join("original.png"), "present").unwrap();
    assert!(!search().contains("unavailable"));
}
