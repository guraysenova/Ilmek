use super::*;
use plot::Plot;
pub(in crate::review) fn measure(
    root: &Path,
    src: &Source,
) -> Result<(i64, BTreeMap<&'static str, u64>), String> {
    let asset = inspect(root, src);
    let f = &asset.fields;
    if let Some(err) = f.get("Unavailable").filter(|_| asset.unavailable) {
        return Err(err.clone());
    }
    let mut values = BTreeMap::new();
    for (key, name) in [
        ("Vertices", "vertices"),
        ("Referenced vertices", "referenced vertices"),
        (
            "Estimated GPU bytes · positions, UVs and RGBA8 maps",
            "model GPU bytes (estimate)",
        ),
        ("Mesh count", "meshes"),
        ("Materials", "materials"),
        ("Count · materials", "glTF materials"),
        ("Count · animations", "glTF animation clips"),
        ("Count · textures", "glTF texture declarations"),
        ("PDF pages", "PDF pages"),
    ] {
        if let Some(value) = f.get(key).and_then(|n| n.parse::<u64>().ok()) {
            values.insert(name, value);
        }
    }
    let mut dependencies = 0;
    let mut missing = 0;
    let mut translations = 0;
    let mut translated = 0;
    for (k, v) in f {
        if k.starts_with("Resource · ") {
            dependencies += 1;
            if v.starts_with("Missing") || v.starts_with("Blocked") {
                missing += 1;
            }
        }
        if k.starts_with("Translation · ") {
            translations += 1;
            translated += u64::from(!v.is_empty());
        }
    }
    if dependencies > 0 {
        values.insert("references", dependencies);
        values.insert("missing or blocked", missing);
    }
    if translations > 0 {
        values.insert("translation keys", translations);
        values.insert("translated", translated);
    }
    if f.contains_key("LFS SHA-256") {
        values.insert("local LFS files", 1);
    }
    if let Some((w, h)) = f.get("Dimensions").and_then(|s| s.split_once(" × ")) {
        if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
            let n = u64::from(w) * u64::from(h);
            values.insert("image pixels", n);
            values.insert("max texture width", w as u64);
            values.insert("max texture height", h as u64);
            values.insert("RGBA8 bytes (estimate)", n.saturating_mul(4));
        }
    }
    match &asset.plot {
        Plot::Mesh(t) | Plot::Painted(t, _) | Plot::Mapped(t, _, _) => {
            values.insert("displayed triangles", t.len() as u64);
            if let Plot::Mapped(_, _, maps) = &asset.plot {
                values.insert("loaded texture maps", maps.maps.len() as u64);
                values.insert("mapped materials", maps.names.len() as u64);
                values.insert(
                    "map pixels",
                    maps.maps.values().map(|p| p.pixels.len() as u64).sum(),
                );
            }
        }
        Plot::Audio(_, _, e) => {
            values.insert("decoded audio ms", (e.seconds * 1000.).round() as u64);
        }
        Plot::Animation(frames) if frames.len() > 1 => {
            values.insert("animated files", 1);
            values.insert("decoded frames", frames.len() as u64);
            let ms = frames.iter().map(|f| f.ms).sum::<f64>().round() as u64;
            values.insert(
                if f.contains_key("Video dimensions") {
                    "decoded video ms"
                } else {
                    "animation ms"
                },
                ms,
            );
        }
        Plot::Table(t) => {
            values.insert("table rows", t.rows.len() as u64);
        }
        Plot::Database(t) if asset.bytes.starts_with(b"PK") => {
            values.insert("sheet rows", t.values().map(|v| v.rows.len() as u64).sum());
        }
        Plot::Sheets(t) => {
            values.insert("sheet rows", t.values().map(|t| t.rows.len() as u64).sum());
        }
        _ => (),
    }
    Ok((asset.bytes.len() as i64, values))
}
