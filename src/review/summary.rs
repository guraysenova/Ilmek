use super::*;
#[derive(Default)]
pub(crate) struct Summary {
    open: bool,
    load: HistoryLoad<String>,
}
impl Summary {
    pub fn toggle(&mut self, ui: &mut Ui) {
        if ui.switch(&mut self.open, "Asset summary").clicked() {
            self.load = Default::default()
        }
    }
    pub fn show(&mut self, ui: &mut Ui, root: &Path, collect: impl FnOnce() -> Vec<[Source; 2]>) {
        if !self.open {
            return;
        }
        if matches!(self.load, HistoryLoad::Idle) {
            let inputs = collect();
            let path = root.to_owned();
            self.load.request(ui, false, move |cancelled| {
                analyse(&path, inputs, cancelled)
            });
        } else if let Some(summary) = self.load.get(ui, || unreachable!()) {
            ScrollArea::vertical()
                .id_salt("asset measures")
                .max_height(116.)
                .show(ui, |ui| {
                    ui.label(summary.as_str());
                });
        }
    }
}
#[cfg(test)]
fn describe(root: &Path, pairs: Vec<[Source; 2]>) -> String {
    analyse(root, pairs, &|| false).unwrap()
}
fn analyse(
    root: &Path,
    pairs: Vec<[Source; 2]>,
    cancelled: &dyn Fn() -> bool,
) -> Result<String, String> {
    let all = stored_sizes(root, pairs.iter().flatten(), cancelled)?;
    let mut totals = [0u64; 2];
    let mut missing = 0;
    for (i, size) in all.into_iter().enumerate() {
        if let Some(n) = size {
            totals[i % 2] = totals[i % 2].saturating_add(n)
        } else {
            missing += 1
        }
    }
    let stored = format!(
        "Stored bytes · {} → {} · {missing} unavailable",
        totals[0], totals[1]
    );
    let mut metrics = BTreeMap::<&str, [u64; 2]>::new();
    let mut lfs = 0;
    let mut unsupported = 0;
    let mut counts = BTreeMap::new();
    let mut change = [0; 3];
    let mut sizes = [0i64; 2];
    let mut sampled = 0;
    let mut unavailable = 0;
    let mut seen = 0;
    let mut budget = 64i64 * 1024 * 1024;
    for pair in &pairs {
        let src = if matches!(pair[1], Source::Absent) {
            &pair[0]
        } else {
            &pair[1]
        };
        let caps = registry::lookup(src.name());
        if !caps.inspect && !caps.image {
            unsupported += 1;
            continue;
        }
        let ext = src
            .name()
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        *counts.entry(ext).or_insert(0) += 1;
        change[if matches!(pair[0], Source::Absent) {
            0
        } else if matches!(pair[1], Source::Absent) {
            2
        } else {
            1
        }] += 1;
        seen += 1;
        if seen > 16 || budget <= 0 {
            continue;
        }
        let mut bytes = [0i64; 2];
        let mut sample = [BTreeMap::new(), BTreeMap::new()];
        let mut ok = true;
        for (i, s) in pair.iter().enumerate() {
            if matches!(s, Source::Absent) {
                continue;
            }
            if cancelled() {
                return Err("Summary cancelled".into());
            }
            if budget <= 0 {
                ok = false;
                break;
            }
            match assets::stats::measure(root, s) {
                Ok((size, values)) => {
                    bytes[i] = size;
                    sample[i] = values;
                    budget = budget.saturating_sub(size)
                }
                Err(error) => {
                    lfs += usize::from(error.starts_with("Git LFS"));
                    unavailable += 1;
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            for (i, values) in sample.into_iter().enumerate() {
                for (key, value) in values {
                    let total = metrics.entry(key).or_default();
                    total[i] = if key.starts_with("max ") {
                        total[i].max(value)
                    } else {
                        total[i].saturating_add(value)
                    };
                }
            }
            sampled += 1;
            sizes[0] += bytes[0];
            sizes[1] += bytes[1]
        }
    }
    if seen == 0 {
        return Ok(format!(
            "{stored}\nNo registered previews · {unsupported} other paths."
        ));
    }
    let names = counts
        .iter()
        .map(|(k, v)| format!("{v} {k}"))
        .collect::<Vec<_>>()
        .join(" · ");
    let mut text=format!("{stored}\n{names}\n{} added · {} modified or renamed · {} deleted\n{} → {} bytes ({:+} bytes) · {sampled}/{seen} measured · {unavailable} unavailable",change[0],change[1],change[2],sizes[0],sizes[1],sizes[1]-sizes[0]);
    text += &format!(" · {lfs} unavailable LFS · {unsupported} other paths");
    if !metrics.is_empty() {
        text += "\nSampled totals · Before → After (reported values only)";
    }
    for (key, [a, b]) in metrics {
        text += &format!("\n{key}  {a} → {b}");
    }
    Ok(text)
}
#[test]
fn added_file_size() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.xyz"), b"0 1 2").unwrap();
    let result = describe(
        dir.path(),
        vec![[Source::Absent, Source::Disk("a.xyz".into())]],
    );
    assert!(result.contains("+5 bytes"));
}

#[test]
fn reports_structured_samples_and_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("rows.csv"), "id,name\n1,A\n2,B").unwrap();
    let pairs = vec![[Source::Absent, Source::Disk("rows.csv".into())]];
    assert!(analyse(dir.path(), pairs.clone(), &|| true).is_err());
    assert!(describe(dir.path(), pairs).contains("table rows  0 → 2"));
}

// Query stored object sizes without decoding or resolving LFS pointers.
pub(super) fn stored_sizes<'a>(
    root: &Path,
    sources: impl Iterator<Item = &'a Source>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Option<u64>>, String> {
    let mut sizes = vec![];
    let mut specs = vec![];
    let mut indexes = vec![];
    let mut bytes = 0;
    let flush =
        |specs: &mut Vec<String>, indexes: &mut Vec<usize>, sizes: &mut Vec<Option<u64>>| {
            if !specs.is_empty() {
                if let Ok(results) = assets::blob_sizes(root, specs, cancelled) {
                    for (i, n) in indexes.iter().zip(results) {
                        sizes[*i] = n;
                    }
                }
                specs.clear();
                indexes.clear();
            }
        };
    for source in sources {
        if cancelled() {
            return Err("Size lookup cancelled".into());
        }
        let size = match source {
            Source::Absent => Some(0),
            Source::Disk(file) => Source::open_regular(root, file)
                .ok()
                .and_then(|f| f.metadata().ok())
                .map(|m| m.len()),
            Source::Blob(spec) => {
                if !spec.contains(['\r', '\n', '\0']) && spec.len() <= 4096 {
                    if bytes + spec.len() + 1 > 8192 || specs.len() == 128 {
                        flush(&mut specs, &mut indexes, &mut sizes);
                        bytes = 0;
                    }
                    indexes.push(sizes.len());
                    specs.push(spec.clone());
                    bytes += spec.len() + 1;
                }
                None
            }
        };
        sizes.push(size);
    }
    flush(&mut specs, &mut indexes, &mut sizes);
    if cancelled() {
        return Err("Size lookup cancelled".into());
    }
    Ok(sizes)
}
#[test]
fn totals_include_unsampled_and_unknown_files() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("sample.unknown"), "abc").unwrap();
    let pairs = vec![[Source::Absent, Source::Disk("sample.unknown".into())]; 19];
    assert!(describe(dir.path(), pairs).contains("Stored bytes · 0 → 57"));
}
