use super::*;
use toml_edit::DocumentMut;

#[derive(Clone)]
pub(super) struct Project {
    pub name: String,
    pub file: String,
    pub version: Version,
    field: String,
    section: String,
}

#[derive(Clone)]
pub(super) struct Edit {
    pub file: String,
    pub before: Option<String>,
    pub after: String,
}

fn read(root: &Path, file: &str) -> R<Option<String>> {
    let path = Path::new(file);
    if file.is_empty()
        || file.starts_with('-')
        || file.contains(['\\', ':', '*', '?', '[', ']'])
        || file.chars().any(char::is_control)
        || file.split('/').any(|c| {
            c.is_empty()
                || c == "."
                || c == ".."
                || c.trim_end_matches(['.', ' ']).eq_ignore_ascii_case(".git")
        })
        || path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err("Use a relative file path inside the checkout.".into());
    }
    let mut p = root.to_owned();
    for part in path {
        p.push(part);
        match p.symlink_metadata() {
            Ok(meta) if meta.is_symlink() => return Err(format!("Refusing a link at {file}")),
            Ok(meta) if meta.is_file() && meta.len() > 8 * 1024 * 1024 => {
                return Err(format!("{file} exceeds 8 MiB."))
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
    }
    if !p.is_file()
        || !p
            .canonicalize()
            .map_err(err)?
            .starts_with(root.canonicalize().map_err(err)?)
    {
        return Err("Expected a regular file inside the checkout.".into());
    }
    fs::read_to_string(p).map(Some).map_err(err)
}

fn version_range(text: &str, key: &str, section: &str) -> R<std::ops::Range<usize>> {
    let mut inside = section.is_empty();
    let mut offset = 0;
    let mut found = None;
    for line in text.split_inclusive('\n') {
        let clean = line.trim();
        if clean.starts_with('[') {
            inside = section.is_empty() || clean == section
        }
        if inside {
            let rest = if key.is_empty() {
                Some(clean)
            } else {
                clean
                    .strip_prefix(key)
                    .and_then(|s| s.trim_start().strip_prefix([':', '=']))
            };
            if let Some(rest) = rest {
                let start = rest.trim_start().trim_start_matches(['"', '\'']);
                let value = start
                    .split(['"', '\'', ' ', '\t', '\r', '\n', '#'])
                    .next()
                    .unwrap_or("");
                Version::parse(value).map_err(|_| "Expected a literal semantic version.")?;

                let i = offset + line.trim_end().len() - start.len();
                if found.replace(i..i + value.len()).is_some() {
                    return Err("Multiple matching version fields.".into());
                }
            }
        }
        offset += line.len()
    }
    found.ok_or_else(|| "No matching version field.".into())
}
fn toml(s: &str) -> R<DocumentMut> {
    s.parse().map_err(|_| "Cannot parse TOML safely.".into())
}
fn json(s: &str) -> R<serde_json::Value> {
    serde_json::from_str(s).map_err(|_| "Cannot parse JSON safely.".into())
}

impl Project {
    fn detect(root: &Path, name: &str, file: &str, field: &str, section: &str) -> R<Self> {
        let s = read(root, file)?.ok_or("No such version file.")?;
        let value = match name {
            "Rust" | "Python" => section
                .split('.')
                .try_fold(toml(&s)?.as_item(), |x, k| x.get(k))
                .and_then(|t| t.get("version"))
                .and_then(|v| v.as_str())
                .ok_or("No literal package version.")?
                .to_owned(),
            "Node.js" => json(&s)?["version"]
                .as_str()
                .ok_or("Missing package version.")?
                .to_owned(),
            _ => s[version_range(&s, field, section)?].to_owned(),
        };
        Ok(Self {
            name: name.into(),
            file: file.into(),
            field: field.into(),
            section: section.into(),
            version: Version::parse(&value).map_err(err)?,
        })
    }
    fn edit(&self, root: &Path, v: &str) -> R<Vec<Edit>> {
        let file = &self.file;
        let old = read(root, file)?.ok_or("Version file disappeared.")?;
        let mut edits = vec![];
        let prev = self.version.to_string();
        let next = match self.name.as_str() {
            "Rust" | "Python" => {
                let mut doc = toml(&old)?;
                let table = self
                    .section
                    .split('.')
                    .try_fold(doc.as_item_mut(), |x, k| x.get_mut(k))
                    .ok_or("Version section changed.")?;
                if table.get("version").and_then(|x| x.as_str()) != Some(prev.as_str()) {
                    return Err("Version changed. Reload.".into());
                }
                replace(&mut table["version"], v)?;
                if self.name == "Rust" {
                    if let Some(lock) = read(root, "Cargo.lock")? {
                        let name = table
                            .get("name")
                            .and_then(|x| x.as_str())
                            .ok_or("Missing package name.")?;
                        let mut data = toml(&lock)?;
                        let mut count = 0;
                        for package in data
                            .get_mut("package")
                            .and_then(|x| x.as_array_of_tables_mut())
                            .ok_or("Invalid Cargo.lock")?
                            .iter_mut()
                        {
                            if !package.contains_key("source")
                                && package.get("name").and_then(|x| x.as_str()) == Some(name)
                                && package.get("version").and_then(|x| x.as_str()) == Some(&prev)
                            {
                                replace(&mut package["version"], v)?;
                                count += 1;
                            }
                        }
                        if count != 1 {
                            return Err("Cargo.lock does not match this package. Refresh it before releasing.".into());
                        }
                        edits.push(edit("Cargo.lock", Some(lock), data.to_string()));
                    }
                }
                doc.to_string()
            }
            "Node.js" => {
                if let Some(lock) = read(root, "package-lock.json")? {
                    let mut data = json(&lock)?;
                    if data["version"] != prev {
                        return Err("package-lock.json is out of date.".into());
                    }
                    data["version"] = v.into();
                    if data.pointer("/packages/").is_some() {
                        if data["packages"][""]["version"] != prev {
                            return Err("Root lock entry differs.".into());
                        }
                        data["packages"][""]["version"] = v.into()
                    }
                    let next = patch_json(&lock, &prev, v, &data)?;
                    edits.push(edit("package-lock.json", Some(lock), next))
                }
                let mut data = json(&old)?;
                if data["version"] != prev {
                    return Err("Package version changed.".into());
                }
                data["version"] = v.into();
                patch_json(&old, &prev, v, &data)?
            }
            _ => {
                let range = version_range(&old, &self.field, &self.section)?;
                if old[range.clone()] != prev {
                    return Err("Version changed. Reload.".into());
                }
                let mut new = old.clone();
                new.replace_range(range, v);
                new
            }
        };
        edits.insert(0, edit(file, Some(old), next));
        Ok(edits)
    }
}
fn replace(item: &mut toml_edit::Item, v: &str) -> R<()> {
    let value = item.as_value_mut().ok_or("Expected a literal string.")?;
    let decor = value.decor().clone();
    *value = v.into();
    *value.decor_mut() = decor;
    Ok(())
}
// Borrow the exact JSON spans to preserve indentation, key order and nested dependency versions.
fn patch_json(text: &str, old: &str, new: &str, expected: &serde_json::Value) -> R<String> {
    use serde_json::value::RawValue;
    fn members(s: &str) -> R<BTreeMap<String, &RawValue>> {
        serde_json::from_str(s).map_err(err)
    }
    let top = members(text)?;
    let mut fields = vec![top.get("version").ok_or("Missing version.")?.get()];
    if expected
        .pointer("/packages//version")
        .and_then(|v| v.as_str())
        == Some(new)
    {
        let packages = members(top.get("packages").ok_or("Missing packages.")?.get())?;
        let root = members(packages.get("").ok_or("Missing root package.")?.get())?;
        fields.push(root.get("version").ok_or("Missing lock version.")?.get());
    }
    fields.sort_by_key(|s| std::cmp::Reverse(s.as_ptr() as usize));
    let mut result = text.to_owned();
    for field in fields {
        if json(field)? != old {
            return Err("Package version changed.".into());
        }
        let i = field.as_ptr() as usize - text.as_ptr() as usize;
        result.replace_range(i..i + field.len(), &format!("\"{new}\""));
    }
    if &json(&result)? != expected {
        return Err("Unexpected JSON changes.".into());
    }
    Ok(result)
}
fn edit(file: &str, before: Option<String>, mut after: String) -> Edit {
    if before.as_ref().is_some_and(|s| s.contains("\r\n")) {
        after = after.replace("\r\n", "\n").replace('\n', "\r\n")
    }
    Edit {
        file: file.into(),
        before,
        after,
    }
}
pub(super) fn detect(root: &Path) -> Vec<Project> {
    [
        ("Rust", "Cargo.toml", "", "package"),
        ("Node.js", "package.json", "", ""),
        ("Python", "pyproject.toml", "", "project"),
        ("Python", "pyproject.toml", "", "tool.poetry"),
        ("Godot", "project.godot", "config/version", "[application]"),
        (
            "Unity",
            "ProjectSettings/ProjectSettings.asset",
            "bundleVersion",
            "",
        ),
        ("Version file", "VERSION", "", ""),
    ]
    .into_iter()
    .filter_map(|(n, f, k, t)| Project::detect(root, n, f, k, t).ok())
    .collect()
}
pub(super) fn prepare(s: &State) -> R<Vec<Edit>> {
    let mut edits = vec![];
    let custom;
    let proj = if s.index == s.projects.len() + 1 {
        custom = Project::detect(&s.root, "Custom", &s.custom, &s.field, "")?;
        Some(&custom)
    } else {
        s.projects.get(s.index)
    };
    if let Some(p) = proj {
        if Version::parse(&s.version).map_err(err)? <= p.version {
            return Err("Choose a version higher than the current one.".into());
        }
        edits = p.edit(&s.root, &s.version)?;
    }
    if s.log {
        if edits
            .iter()
            .any(|e| e.file.eq_ignore_ascii_case("CHANGELOG.md"))
        {
            return Err("Choose a separate version file.".into());
        }
        let old = read(&s.root, "CHANGELOG.md")?;
        let previous = old.as_deref().unwrap_or("# Changelog\n");
        let (heading, rest) = if previous.starts_with("# ") {
            previous.split_once('\n').unwrap_or((previous, ""))
        } else {
            ("# Changelog", previous)
        };
        let next = format!(
            "{}\n\n## {} — {}\n\n{}\n\n{}",
            heading.trim_end(),
            s.tag(),
            chrono::Local::now().date_naive(),
            s.notes.trim(),
            rest.trim_start_matches(['\r', '\n'])
        );
        edits.push(edit("CHANGELOG.md", old, next));
    }
    Ok(edits)
}
pub(super) fn verify(s: &State) -> R<()> {
    for e in &s.edits {
        if read(&s.root, &e.file)? != e.before {
            return Err(format!("{} changed. Review again.", e.file));
        }
    }
    Ok(())
}
