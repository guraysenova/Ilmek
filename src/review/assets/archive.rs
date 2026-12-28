use super::*;

pub(super) fn safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.contains(['\\', ':', '\0'])
        && name.split('/').count() <= 32
        && name.split('/').all(|part| !matches!(part, "" | "." | ".."))
}
fn preview(data: &[u8], name: &str) -> Result<Vec<String>, String> {
    if !safe(name) {
        return Err("Invalid member name".into());
    }
    let bytes = if data.starts_with(b"7z") {
        seven::entries(data)
            .and_then(|items| items.into_iter().find(|(n, _)| n == name))
            .filter(|(_, b)| b.len() <= 256 * 1024)
            .map(|(_, b)| b.to_vec())
    } else {
        composite::member(data, name.as_bytes(), 256 * 1024)
    }
    .ok_or("Missing, encrypted, unsupported, invalid or over 256 KiB")?;
    if bytes.starts_with(b"PK\x03\x04") {
        let mut entries = Fields::new();
        formats::zip_entries(&bytes, &mut entries);
        return Ok(entries
            .into_iter()
            .take(256)
            .map(|(k, v)| format!("{k} {v}"))
            .collect());
    }
    if let Some(text) = std::str::from_utf8(&bytes)
        .ok()
        .filter(|t| !t.contains('\0'))
    {
        Ok(text
            .lines()
            .take(256)
            .map(|s| s.chars().take(240).collect())
            .collect())
    } else {
        Ok(bytes
            .chunks(16)
            .take(256)
            .map(|b| format!("{b:02x?}"))
            .collect())
    }
}
#[derive(Default)]
pub(super) struct Browser {
    prefix: String,
    selected: String,
    result: HistoryLoad<[Result<Vec<String>, String>; 2]>,
}
impl Browser {
    pub(super) fn draw(&mut self, ui: &mut Ui, tools: &mut Ui, sides: &[Asset; 2]) {
        if !sides.iter().any(|s| {
            s.bytes.starts_with(b"PK\x03\x04") || s.bytes.starts_with(b"7z\xbc\xaf\x27\x1c")
        }) {
            return;
        }
        ui.collapsing("Archive contents", |ui| {
            chrome::heading(tools, "Archive path");
            tools.horizontal_wrapped(|ui| {
                if ui.button("Root").clicked() {
                    self.prefix.clear();
                    self.selected.clear();
                }
                let path = self.prefix.clone();
                let mut prefix = String::new();
                for name in path.split('/').filter(|s| !s.is_empty()) {
                    prefix.push_str(name);
                    prefix.push('/');
                    if ui.button(name).clicked() {
                        self.prefix = prefix.clone();
                        self.selected.clear();
                    }
                }
            });
            let mut children = BTreeSet::new();
            for name in sides
                .iter()
                .flat_map(|s| s.fields.keys())
                .filter_map(|k| k.strip_prefix("Entry · "))
                .filter(|n| safe(n))
            {
                if let Some(rest) = name.strip_prefix(&self.prefix) {
                    children.insert(
                        rest.split_once('/')
                            .map_or_else(|| rest.to_owned(), |(dir, _)| format!("{dir}/")),
                    );
                }
            }
            ScrollArea::vertical()
                .id_salt("archive paths")
                .max_height(120.)
                .show(ui, |ui| {
                    for child in children {
                        let path = format!("{}{child}", self.prefix);
                        let label = if child.ends_with('/') {
                            child.clone()
                        } else {
                            let ext = registry::extension(&child);
                            let key = format!("Entry · {path}");
                            let mark = match sides.each_ref().map(|s| s.fields.get(&key)) {
                                [None, Some(_)] => "+ ",
                                [Some(_), None] => "− ",
                                [a, b] if a != b => "≠ ",
                                _ => "",
                            };
                            format!("{mark}{child}  {ext}")
                        };
                        if ui.choice(self.selected == path, label).clicked() {
                            self.result = Default::default();
                            if child.ends_with('/') {
                                self.prefix = path;
                                self.selected.clear()
                            } else {
                                self.selected = path
                            }
                        }
                    }
                });
            if self.selected.is_empty() {
                self.result = Default::default();
                return;
            }
            ui.weak(
                "First 256 lines or hex rows · 256 KiB per member · nested ZIP lists one level",
            );
            let name = self.selected.clone();
            let inputs = sides.each_ref().map(|s| s.bytes.clone());
            let Some(result) = self
                .result
                .get(ui, move || Ok(inputs.map(|data| preview(&data, &name))))
            else {
                return;
            };
            ScrollArea::both()
                .id_salt("archive comparison")
                .max_height(150.)
                .show(ui, |ui| {
                    for (i, rows) in result.iter().enumerate() {
                        if let Err(err) = rows {
                            ui.weak(format!("{} · {err}", ["Before", "After"][i]));
                        }
                    }
                    let [left, right] = result
                        .each_ref()
                        .map(|v| v.as_ref().map(Vec::as_slice).unwrap_or_default());
                    for i in 0..left.len().max(right.len()) {
                        if left.get(i) == right.get(i) {
                            ui.monospace(format!("  {}", left[i]));
                        } else {
                            if let Some(s) = left.get(i) {
                                ui.monospace(format!("− {s}"));
                            }
                            if let Some(s) = right.get(i) {
                                ui.monospace(format!("+ {s}"));
                            }
                        }
                    }
                });
        });
    }
}
#[test]
fn names_are_never_extracted() {
    for name in [
        "/root",
        "../data",
        "a/../data",
        "C:/file",
        "dir\\file",
        "a//file",
    ] {
        assert!(!safe(name))
    }
    assert!(safe("doc/readme.txt"));
    assert!(preview(b"PK", "doc/readme.txt").is_err());
}

fn inventory(bytes: &[u8]) -> Option<BTreeMap<String, String>> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return None;
    }
    let end = bytes.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let header = bytes.get(end..)?.get(..22)?;
    let count = u16::from_le_bytes(header[10..12].try_into().ok()?) as usize;
    if count > 64 {
        return None;
    }
    let mut offset = u32::from_le_bytes(header[16..20].try_into().ok()?) as usize;
    let mut out = BTreeMap::new();
    let mut budget = 4 * 1024 * 1024usize;
    for _ in 0..count {
        let dir = bytes.get(offset..)?.get(..46)?;
        if !dir.starts_with(b"PK\x01\x02") {
            return None;
        }
        let n = |i: usize| u16::from_le_bytes([dir[i], dir[i + 1]]) as usize;
        let key = std::str::from_utf8(bytes.get(offset + 46..offset + 46 + n(28))?).ok()?;
        if !safe(key.trim_end_matches('/')) || out.contains_key(key) {
            return None;
        }
        let data = composite::member(bytes, key.as_bytes(), budget)?;
        budget = budget.checked_sub(data.len())?;
        out.insert(key.into(), format!("{:x}", Sha256::digest(&data)));
        offset += 46 + n(28) + n(30) + n(32);
    }
    (offset == end).then_some(out)
}
fn differences(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>, f: &mut Fields) {
    if a == b {
        formats::field(
            f,
            "ZIP comparison",
            "Identical member names and contents · archive packaging differs",
        );
        return;
    }
    let dirs = |m: &BTreeMap<String, String>| {
        m.keys()
            .flat_map(|k| k.match_indices('/').map(move |(i, _)| k[..i].to_string()))
            .collect::<BTreeSet<_>>()
    };
    let old = dirs(a);
    let new = dirs(b);
    for path in old.symmetric_difference(&new) {
        formats::field(
            f,
            &format!("Directory · {path}"),
            if old.contains(path) {
                "Removed"
            } else {
                "Added"
            },
        );
    }
    for (k, v) in a {
        if b.contains_key(k) || a.values().filter(|h| *h == v).count() != 1 {
            continue;
        }
        let mut candidates = b.iter().filter(|(_, h)| *h == v);
        if let Some((name, _)) = candidates.next() {
            if candidates.next().is_none() && !a.contains_key(name) {
                formats::field(f, &format!("Renamed entry · {k}"), name)
            }
        }
    }
}
pub(super) fn compare(sides: &mut [Asset; 2]) {
    let [a, b] = sides;
    if !a.bytes.starts_with(b"PK\x03\x04")
        || !b.bytes.starts_with(b"PK\x03\x04")
        || a.bytes == b.bytes
    {
        return;
    }
    if let (Some(left), Some(right)) = (inventory(&a.bytes), inventory(&b.bytes)) {
        differences(&left, &right, &mut b.fields)
    }
}
#[test]
fn unique_renames_only() {
    let a = BTreeMap::from([("old/f".into(), "hash".into())]);
    let mut b = BTreeMap::from([("new/f".into(), "hash".into())]);
    let mut f = Fields::new();
    differences(&a, &b, &mut f);
    assert_eq!(f["Renamed entry · old/f"], "new/f");
    assert_eq!(f["Directory · old"], "Removed");
    b.insert("duplicate".into(), "hash".into());
    f.clear();
    differences(&a, &b, &mut f);
    assert!(!f.contains_key("Renamed entry · old/f"));
}
