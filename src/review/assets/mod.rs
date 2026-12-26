use super::*;
use sha2::{Digest, Sha256};
mod aiff;
mod animation;
mod archive;
mod artwork;
mod ase;
#[cfg(feature = "audio-output")]
mod audio;
mod avi;
mod binary;
mod certificate;
mod changeset;
mod data;
mod diagram;
mod document;
mod drawing;
mod embedded;
mod engine;
mod engineering;
mod events;
mod exchange;
mod formats;
mod gltf;
mod grid;
mod headers;
mod image_info;
mod locale;
mod material;
mod media;
mod netcdf;
mod office;
mod package;
mod particles;
mod parts;
mod plot;
mod references;
mod rig;
mod scene;
mod schema;
mod science;
mod score;
mod spatial;
mod spectrum;
mod sprites;
mod sqlite;
pub(super) mod stats;
mod structured;
mod studio;
mod text;
pub(super) mod thumb;
mod timeline;
mod tracker;
mod typeface;
mod uv;

fn json_kind(value: &str) -> &'static str {
    match value.as_bytes().first() {
        Some(b'"') => "string",
        Some(b'{') => "object",
        Some(b'[') => "array",
        Some(b't' | b'f') => "boolean",
        Some(b'n') => "null",
        _ => "number",
    }
}
type Fields = BTreeMap<String, String>;
#[derive(Default, Clone)]
struct Asset {
    capabilities: registry::Capabilities,
    changed_faces: Vec<bool>,
    parts: Option<std::sync::Arc<parts::Parts>>,
    rig: Option<std::sync::Arc<rig::Rig>>,
    material: Option<material::Library>,
    unavailable: bool,
    bytes: std::sync::Arc<[u8]>,
    fields: Fields,
    plot: plot::Plot,
}
impl Asset {
    fn describe(&self) -> String {
        use plot::Plot;
        if self.unavailable {
            return "Unavailable".into();
        }
        let mut features = vec!["Properties", "Hex"];
        if self.capabilities.image {
            features.push("Image · fit, zoom, pan, split, overlay, wipe, blink and difference when both versions load")
        }
        if self.capabilities.thumbnail {
            features.push("Thumbnail candidate")
        }
        if self.capabilities.audio && cfg!(feature = "audio-output") {
            features.push("Audio controls")
        }
        if self.fields.keys().any(|key| key.starts_with("Resource · ")) {
            features.push("Dependencies")
        }
        match &self.plot {
            Plot::Animation(frames) if frames.len() > 1 => {
                features.push("Playback · Space, Left, Right")
            }
            Plot::Animation(_) => features.push("Frame"),
            Plot::Table(_) | Plot::Sheets(_) | Plot::Database(_) => features.push("Table"),
            Plot::Graph(_) => features.push("Diagram"),
            Plot::Document(_) => features.push("Document"),
            Plot::Audio(..) => features.push("Waveform"),
            Plot::Palette(_) => features.push("Swatches"),
            Plot::None => (),
            _ => features.push("Geometry · linked cameras"),
        }
        features.join(" · ")
    }
}
impl Source {
    fn revision(&self) -> String {
        match self {
            Self::Absent => "No file".into(),
            Self::Disk(_) => "Working tree".into(),
            Self::Blob(spec) if spec.starts_with(":0:") => "Index".into(),
            Self::Blob(spec) if spec.starts_with(":2:") => "Conflict stage 2".into(),
            Self::Blob(spec) => spec
                .split(':')
                .next()
                .unwrap_or_default()
                .chars()
                .take(12)
                .collect(),
        }
    }
    pub(super) fn name(&self) -> &str {
        match self {
            Self::Absent => "",
            Self::Disk(s) => s,
            Self::Blob(s) => s
                .strip_prefix(":0:")
                .or_else(|| s.strip_prefix(":2:"))
                .or_else(|| s.split_once(':').map(|(_, v)| v))
                .unwrap_or(""),
        }
    }
    fn related(&self, reference: &str) -> Option<Self> {
        let mut parts: Vec<_> = self.name().split('/').collect();
        parts.pop()?;
        if reference.contains(['\\', ':', '\0']) || reference.starts_with('/') {
            return None;
        }
        for part in reference.split('/') {
            match part {
                "." => continue,
                ".." => {
                    parts.pop()?;
                }
                "" => return None,
                s if s.trim_end_matches([' ', '.']).eq_ignore_ascii_case(".git")
                    || s.ends_with([' ', '.']) =>
                {
                    return None
                }
                s => parts.push(s),
            }
        }
        let path = parts.join("/");
        match self {
            Self::Disk(_) => Some(Self::Disk(path)),
            Self::Blob(spec) => Some(Self::Blob(format!(
                "{}{path}",
                spec.strip_suffix(self.name())?
            ))),
            _ => None,
        }
    }
}
pub(super) fn pointer(data: &[u8]) -> Option<(&str, u64)> {
    if data.len() > 1024 {
        return None;
    }
    let mut lines = std::str::from_utf8(data).ok()?.lines();
    if lines.next()? != "version https://git-lfs.github.com/spec/v1" {
        return None;
    }
    let id = lines.next()?.strip_prefix("oid sha256:")?;
    let size = lines.next()?.strip_prefix("size ")?.parse().ok()?;
    (lines.next().is_none() && id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()))
        .then_some((id, size))
}
pub(super) fn content(source: &Source, root: &Path) -> Result<(Vec<u8>, Option<String>), String> {
    let data = source.bytes(root, 32)?;
    let Some((id, size)) = pointer(&data) else {
        return Ok((data, None));
    };
    let prefs = settings::current();
    if prefs.pointer_only {
        return Ok((data, None));
    }
    let limit = prefs.input_limit();
    let unavailable =
        format!("Git LFS · {size} bytes · {id} · object unavailable locally or over {limit} MiB");
    if size > limit * 1024 * 1024 {
        return Err(unavailable);
    }
    let common = if root.join(".git").is_file() {
        let out = git(root)
            .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .output()
            .map_err(|_| unavailable.clone())?;
        if !out.status.success() {
            return Err(unavailable);
        }
        PathBuf::from(
            std::str::from_utf8(&out.stdout)
                .map_err(|_| unavailable.clone())?
                .trim_end_matches(['\n', '\r']),
        )
    } else {
        root.join(".git")
    };
    if !common.is_dir() || common.is_symlink() {
        return Err(unavailable);
    }
    let path = format!("lfs/objects/{}/{}/{id}", &id[..2], &id[2..4]);
    let bytes = Source::Disk(path)
        .bytes(&common, 32)
        .map_err(|_| unavailable)?;
    if bytes.len() as u64 != size || format!("{:x}", Sha256::digest(&bytes)) != id {
        return Err("Local LFS object failed verification.".into());
    }
    Ok((bytes, Some(id.to_owned())))
}
fn inspect(root: &Path, src: &Source) -> Asset {
    let mut a = Asset::default();
    if matches!(src, Source::Absent) {
        return a;
    }
    match content(src, root) {
        Err(e) => {
            a.unavailable = true;
            a.fields.insert("Unavailable".into(), e);
        }
        Ok((bytes, lfs)) => {
            thread_local! {
             static CACHE:std::cell::RefCell<cache::Cache<Asset>>=std::cell::RefCell::new(cache::Cache::new(24*1024*1024));
            }
            let key = cache::Key::new(&bytes, src.name(), usize::from(lfs.is_some()));
            let kind = registry::detect(src.name(), &bytes);
            let independent = matches!(
                kind.as_str(),
                "stl"
                    | "ply"
                    | "gcode"
                    | "gco"
                    | "dxf"
                    | "3mf"
                    | "xyz"
                    | "vox"
                    | "pcd"
                    | "las"
                    | "shp"
                    | "wav"
                    | "mp3"
                    | "flac"
                    | "ogg"
                    | "gif"
                    | "avi"
                    | "webp"
                    | "apng"
                    | "ase"
                    | "aseprite"
                    | "npy"
                    | "npz"
                    | "safetensors"
                    | "onnx"
                    | "ttf"
                    | "otf"
                    | "ttc"
                    | "gpl"
                    | "pal"
                    | "act"
                    | "hex"
                    | "kml"
                    | "gpx"
                    | "geojson"
            );
            if independent {
                if let Some(hit) = CACHE.with(|cache| cache.borrow_mut().get(&key)) {
                    return hit;
                }
            }
            if let Some((id, size)) = pointer(&bytes) {
                a.fields.insert(
                    "Git LFS pointer".into(),
                    format!("{id} · {size} bytes · local lookup disabled"),
                );
            }
            if let Some(id) = lfs {
                a.fields.insert("LFS SHA-256".into(), id);
            }
            a.fields.insert("Bytes".into(), bytes.len().to_string());
            a.fields.insert("SHA-256".into(), key.digest());
            headers::inspect(&bytes, &mut a.fields);
            if bytes.contains(&0) && !bytes.is_empty() {
                let mut bins = [0usize; 16];
                for b in bytes.iter() {
                    bins[usize::from(*b >> 4)] += 1
                }
                a.fields
                    .insert("Byte counts · high nibble 0–F".into(), format!("{bins:?}"));
            }
            if let Some(mime) = registry::mime(&kind) {
                a.fields.insert("Media type".into(), mime.into());
            }
            a.capabilities = registry::registered(&kind);
            if kind == "mtl" {
                a.material = material::read(root, src, &bytes, &mut a.fields);
            }
            if matches!(kind.as_str(), "glb" | "gltf" | "json") {
                a.rig = rig::read(root, src, &bytes, &kind, &mut a.fields).map(std::sync::Arc::new);
            }
            a.plot = formats::analyse_as(root, src, &bytes, &mut a.fields, kind);
            embedded::metadata(&bytes, &mut a.fields);
            studio::metrics(&a.plot, &mut a.fields);
            a.parts = parts::analyse(a.plot.geometry(), &mut a.fields).map(std::sync::Arc::new);
            a.bytes = bytes.into();
            if independent {
                use plot::Plot;
                let extra = match &a.plot {
                    Plot::Animation(frames) => frames
                        .iter()
                        .map(|f| f.pixels.pixels.len() * 4 + 128)
                        .sum::<usize>(),
                    Plot::Mesh(t) => t.capacity() * 128,
                    Plot::Segments(s) => s.capacity() * 32,
                    Plot::Points(p) => p.capacity() * 12,
                    Plot::Audio(v, s, e) => {
                        v.capacity() * 4
                            + s.as_ref().map_or(0, |img| img.pixels.len() * 4)
                            + e.bands.iter().map(|v| v.capacity() * 4).sum::<usize>()
                    }
                    Plot::Palette(c) => c.capacity() * 4,
                    Plot::None => 0,
                    _ => usize::MAX,
                };
                let size = a.bytes.len()
                    + a.fields
                        .iter()
                        .map(|(k, v)| k.len() + v.len() + 144)
                        .sum::<usize>();
                CACHE.with(|c| c.borrow_mut().put(key, &a, size.saturating_add(extra)));
            }
        }
    }
    a
}
struct Pair {
    sides: [Asset; 2],
    keys: Vec<String>,
    first: Option<usize>,
    shift: Option<String>,
    regions: Vec<usize>,
    changed_bytes: usize,
}
impl Pair {
    fn unavailable(&self) -> bool {
        self.sides.iter().any(|s| s.unavailable)
    }
    #[cfg(test)]
    fn load(root: &Path, sources: [Source; 2]) -> Self {
        Self::try_load(root, sources, &|| false).unwrap()
    }
    fn try_load(
        root: &Path,
        sources: [Source; 2],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let check = || {
            if cancelled() {
                Err("Preview cancelled".to_owned())
            } else {
                Ok(())
            }
        };
        let [before, after] = sources;
        check()?;
        let before = inspect(root, &before);
        check()?;
        let after = inspect(root, &after);
        check()?;
        let mut sides = [before, after];
        schema::compare(&mut sides);
        studio::compare(&mut sides);
        avi::ranges(&mut sides);
        archive::compare(&mut sides);
        changeset::compare(&mut sides);
        let keys = sides
            .iter()
            .flat_map(|s| s.fields.keys().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let [a, b] = &sides;

        let mut changed_bytes = 0;
        let mut regions = Vec::new();
        let mut inside = false;
        for i in 0..a.bytes.len().max(b.bytes.len()) {
            if i % 65536 == 0 {
                check()?;
            }
            let different = a.bytes.get(i) != b.bytes.get(i);
            if different {
                changed_bytes += 1;
                if !inside && regions.len() < 4096 {
                    regions.push(i);
                }
            }
            inside = different;
        }
        let first = regions.first().copied();
        let shift = first.and_then(|at| binary::shift(&a.bytes, &b.bytes, at));
        Ok(Self {
            sides,
            keys,
            first,
            shift,
            regions,
            changed_bytes,
        })
    }
}
#[derive(Default)]
pub(super) struct Inspector {
    pair: HistoryLoad<Pair>,
    pub patch: bool,
    active: Option<bool>,
    hex: bool,
    binary: binary::Controls,
    query: String,
    initialized: bool,
    collapsed: bool,
    cancelled: bool,
    changed: bool,
    diagram: diagram::View,
    document: document::View,
    branch: String,
    archive: archive::Browser,
    embedded: embedded::View,
    translation_filter: usize,
    tree: structured::Tree,
    slice: science::Slice,
    rig_view: rig::View,
    ignore_execution: bool,
    offset: usize,
    camera: Option<plot::Camera>,
    material_view: material::View,
    type_view: typeface::View,
    playback: animation::Playback,
    grid: grid::Grid,
    #[cfg(feature = "audio-output")]
    audio: audio::Audio,
    timeline: Option<timeline::Timeline>,
    historical: bool,
    references: Option<references::References>,
    dependency: Option<(String, images::Images)>,
}
impl Inspector {
    pub(super) fn for_sources(sources: &[Source; 2]) -> Self {
        let name = sources
            .iter()
            .rev()
            .map(Source::name)
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let preview = registry::lookup(name).inspect;
        Self {
            active: preview.then_some(true),
            ..Default::default()
        }
    }
    pub(super) fn discovered_image(&self) -> bool {
        matches!(&self.pair, HistoryLoad::Ready(Ok(pair)) if pair.sides.iter().any(|side| side.capabilities.image))
    }
    pub(super) fn showing_asset(&self) -> bool {
        self.timeline.is_some() || self.active == Some(true)
    }
    pub(super) fn open_animation(&mut self) {
        self.active = Some(true);
        self.hex = false;
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        sources: &[Source; 2],
        height: f32,
        image: bool,
        binary: bool,
    ) -> bool {
        if sources.iter().all(|s| matches!(s, Source::Absent)) {
            return false;
        }
        if !self.initialized {
            self.initialized = true;
            let prefs = options(ui.ctx());
            self.changed = prefs.changes_only;
            self.collapsed = prefs.compact;
            #[cfg(feature = "audio-output")]
            self.audio.set_default_volume(prefs.volume);
        }
        let active = self.active.get_or_insert(binary && !image);
        ui.horizontal_wrapped(|ui| {
            if image
                && ui
                    .selectable_label(self.timeline.is_none() && !*active && !self.patch, "Image")
                    .clicked()
            {
                self.timeline = None;
                *active = false;
                self.patch = false
            }
            if !self.historical
                && ui
                    .selectable_label(
                        self.timeline.is_none() && !*active && (self.patch || !image),
                        "Patch",
                    )
                    .clicked()
            {
                self.timeline = None;
                *active = false;
                self.patch = true
            }
            if ui
                .selectable_label(self.timeline.is_none() && *active && !self.hex, "Preview")
                .on_hover_text("Compare properties and structured content")
                .clicked()
            {
                self.timeline = None;
                *active = true;
                self.hex = false
            }
            if ui
                .selectable_label(self.timeline.is_none() && *active && self.hex, "Hex")
                .clicked()
            {
                self.timeline = None;
                *active = true;
                self.hex = true
            }
            if !self.historical
                && ui
                    .selectable_label(self.timeline.is_some(), "Revisions")
                    .clicked()
            {
                self.timeline = if self.timeline.is_some() {
                    None
                } else {
                    Some(Default::default())
                };
            }
            if self.timeline.is_none()
                && ui
                    .selectable_label(self.references.is_some(), "References")
                    .on_hover_text("Search tracked files for this filename")
                    .clicked()
            {
                self.references = if self.references.is_some() {
                    None
                } else {
                    Some(Default::default())
                };
            }
            if self.timeline.is_none()
                && *active
                && matches!(self.pair, HistoryLoad::Reading(..))
                && ui
                    .small_button("Cancel")
                    .on_hover_text("Stop waiting and skip remaining preview work")
                    .clicked()
            {
                self.pair = HistoryLoad::Idle;
                self.cancelled = true;
            }
            let retry = self.cancelled
                || matches!(self.pair, HistoryLoad::Ready(Err(_)))
                || matches!(&self.pair,HistoryLoad::Ready(Ok(pair)) if pair.unavailable());
            if self.timeline.is_none()
                && *active
                && !matches!(self.pair, HistoryLoad::Reading(..))
                && ui
                    .small_button(if retry { "Retry" } else { "Reload" })
                    .clicked()
            {
                self.cancelled = false;
                self.diagram = Default::default();
                self.document = Default::default();
                self.type_view = Default::default();
                self.material_view = Default::default();
                self.branch.clear();
                self.translation_filter = 0;
                self.tree = Default::default();
                self.slice = Default::default();
                self.rig_view = Default::default();
                self.ignore_execution = false;
                self.archive = Default::default();
                self.embedded = Default::default();
                self.references = None;
                self.dependency = None;
                self.playback = Default::default();
                self.grid = Default::default();
                self.camera = None;
                self.pair = HistoryLoad::Idle;
                self.binary = Default::default();
                self.offset = 0
            }
        });
        #[cfg(feature = "audio-output")]
        if self.timeline.is_some() || !*active || self.hex || matches!(self.pair, HistoryLoad::Idle)
        {
            self.audio.stop()
        }
        if let Some(t) = &mut self.timeline {
            let source = if matches!(sources[1], Source::Absent) {
                &sources[0]
            } else {
                &sources[1]
            };
            t.draw(ui, root, source, image, height);
            return true;
        }
        if let Some(refs) = &mut self.references {
            refs.draw(ui, root, sources)
        }
        if !*active {
            return false;
        }
        if self.cancelled {
            ui.weak("Preview cancelled. Choose Retry to load it again.");
            return true;
        }
        let path = root.to_owned();
        let src = sources.clone();
        let Some(pair) = self.pair.request(ui, false, move |cancelled| {
            Pair::try_load(&path, src, cancelled)
        }) else {
            return true;
        };
        if !self.hex && self.type_view.controls(ui, pair) {
            self.playback = Default::default();
        }
        if !self.hex && self.material_view.controls(ui, &mut pair.sides) {
            self.camera = None;
        }
        let sides = &pair.sides;
        if !image && sides.iter().any(|side| side.capabilities.image) {
            ui.ctx().request_repaint();
        }
        let width = ui.available_width();
        for (label, asset) in ["Before", "After"].into_iter().zip(sides) {
            if let Some(error) = asset
                .fields
                .get("Unavailable")
                .filter(|_| asset.unavailable)
            {
                ui.colored_label(ui.visuals().warn_fg_color, format!("{label} · {error}"));
            }
        }
        if self.hex && pair.unavailable() {
            ui.weak("Byte comparison requires every requested version. Retry or inspect the available properties.");
            return true;
        }
        if self.hex {
            let len = sides.iter().map(|s| s.bytes.len()).max().unwrap();
            if len == 0 {
                ui.label("No bytes available. See Preview for details.");
                return true;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Byte offset");
                ui.add(egui::DragValue::new(&mut self.offset).range(0..=len - 1));
                if let Some(n) = pair.first {
                    if ui.small_button(format!("First difference · {n}")).clicked() {
                        self.offset = n
                    }
                    ui.weak(format!("{} differing offsets", pair.changed_bytes));
                    if ui.small_button("Previous").clicked() {
                        self.offset = pair
                            .regions
                            .iter()
                            .rev()
                            .copied()
                            .find(|&v| v < self.offset)
                            .unwrap_or(n);
                    }
                    if ui.small_button("Next").clicked() {
                        self.offset = pair
                            .regions
                            .iter()
                            .copied()
                            .find(|&v| v > self.offset)
                            .unwrap_or(n);
                    }
                    if pair.regions.len() == 4096 {
                        ui.weak("Navigation limited to 4096 regions");
                    }
                } else {
                    ui.weak("Identical bytes");
                }
            });
            let stride = self.binary.draw(
                ui,
                pair,
                &mut self.offset,
                if width < 640. { 8 } else { 16 },
            );
            ScrollArea::both()
                .id_salt(("hex", self.offset, stride))
                .max_height(height)
                .show_rows(
                    ui,
                    if width >= stride as f32 * 68. + 280. {
                        22.
                    } else {
                        42.
                    },
                    (len - self.offset).div_ceil(stride),
                    |ui, range| {
                        for row in range {
                            let start = self.offset + row * stride;
                            let maps = [self.binary.mapping(pair, 0), self.binary.mapping(pair, 1)];
                            let byte = |side: usize, pos: usize| {
                                maps[side]
                                    .real(pos)
                                    .and_then(|n| sides[side].bytes.get(n))
                                    .copied()
                            };
                            let mut labels = vec![];
                            for (i, sign) in ["−", "+"].iter().enumerate() {
                                let end = (start + stride).min(len);
                                let offset = (start..end).find_map(|n| {
                                    maps[i].real(n).filter(|pos| *pos < sides[i].bytes.len())
                                });
                                let label = offset
                                    .map_or_else(|| "--------".into(), |n| format!("{n:08X}"));
                                let mut text = format!("{sign} {label}  ");
                                for pos in start..end {
                                    match byte(i, pos) {
                                        Some(b) => {
                                            text += &format!(
                                                "{b:02X}{}",
                                                if byte(1 - i, pos) == Some(b) {
                                                    " "
                                                } else {
                                                    "*"
                                                }
                                            )
                                        }
                                        None => text += "-- ",
                                    }
                                }
                                text += "  ";
                                text.extend((start..end).map(|pos| match byte(i, pos) {
                                    Some(b) if b.is_ascii_graphic() => b as char,
                                    Some(_) => '.',
                                    None => ' ',
                                }));
                                labels.push(text);
                            }
                            if width >= stride as f32 * 68. + 280. {
                                ui.monospace(labels.join("    "));
                            } else {
                                for label in labels {
                                    ui.monospace(label);
                                }
                            }
                        }
                    },
                );
            return true;
        }
        if sides.iter().any(|side| side.capabilities.audio) {
            #[cfg(feature = "audio-output")]
            self.audio.show(ui, sides);
            #[cfg(not(feature = "audio-output"))]
            ui.weak("Playback requires a build with the audio-output feature.");
        }
        ui.horizontal_wrapped(|ui|{
            if !pair.unavailable(){
                ui.weak(format!("{} changed bytes · {} fields",pair.changed_bytes,pair.keys.len()))
                    .on_hover_text("Bytes at differing offsets, including any extra bytes on either side");
            }
            ui.menu_button("Details",|ui|{
                ui.set_max_width(265.);
                for (index,asset) in sides.iter().enumerate() {
                    ui.strong(["Before","After"][index]);
                    ui.label(sources[index].revision());
                    if !matches!(sources[index],Source::Absent) {
                        ui.label(asset.describe());
                    }
                }
                ui.separator();
                ui.checkbox(&mut self.collapsed,"Hide property table");
                if ui.button("Copy property comparison as JSON").on_hover_text("Includes all displayed metadata and values, which may contain sensitive information").clicked() {
                    if let Ok(json)=serde_json::to_string_pretty(&[&sides[0].fields,&sides[1].fields]) {
                        ui.ctx().copy_text(json);
                    }
                    ui.close_menu();
                }
            });
        });
        let paths = pair
            .keys
            .iter()
            .filter_map(|k| k.strip_prefix("Resource · "))
            .filter(|k| k.len() < 200 && !k.contains([':', '?', '#']) && registry::lookup(k).image)
            .take(32)
            .collect::<Vec<_>>();
        if !paths.is_empty() {
            ui.menu_button("Referenced images", |ui| {
                for path in paths {
                    if ui.button(path).clicked() {
                        let pair = sources
                            .each_ref()
                            .map(|s| s.related(path).unwrap_or(Source::Absent));
                        self.dependency =
                            Some((path.to_owned(), images::Images::load(root, &pair, ui.ctx())));
                        ui.close_menu();
                    }
                }
            });
        }
        if let Some((name, view)) = &mut self.dependency {
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(name.as_str());
                close = ui.small_button("Close image").clicked();
            });
            ui.push_id("related image", |ui| {
                view.draw(ui, ["Before", "After"], height * 0.6)
            });
            if close {
                self.dependency = None
            }
        }
        self.archive.draw(ui, sides);
        self.embedded.draw(ui, sides);
        spatial::profile(ui, sides);
        self.slice.draw(ui, sides);
        self.rig_view.draw(ui, sides);
        if sides
            .iter()
            .any(|s| s.fields.contains_key("Notebook cells"))
        {
            ui.checkbox(
                &mut self.ignore_execution,
                "Hide execution counts in properties",
            );
        }
        self.tree.draw(ui, sides);
        let used = self.diagram.show(ui, sides, height);
        let used = if used > 0. {
            used
        } else {
            self.grid.draw(ui, sides, height)
        };
        let used = if used > 0. {
            used
        } else {
            self.document.show(ui, sides, height)
        };
        let used = if used > 0. {
            used
        } else {
            self.playback.draw(ui, sides, height, root, sources)
        };
        let used = if used > 0. {
            used
        } else {
            let camera = self.camera.get_or_insert_with(|| {
                let mut camera = plot::Camera::default();
                let (_, wire, perspective, grid, _) = defaults(ui.ctx());
                camera.apply(options(ui.ctx()));
                camera.wire = wire;
                camera.studio.perspective = perspective;
                camera.studio.grid = grid;
                camera
            });
            #[cfg(feature = "audio-output")]
            self.audio.sync(camera);
            let used = plot::show(ui, sides, camera, height);
            #[cfg(feature = "audio-output")]
            self.audio.sync(camera);
            used
        };
        if self.collapsed && used > 0. {
            return true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width(125.)
                    .hint_text("Find property"),
            );
            ui.checkbox(&mut self.changed, "Changes only");
            if pair.keys.iter().any(|s| s.starts_with("Endpoint · ")) {
                ui.menu_button("Endpoints", |ui| {
                    ScrollArea::vertical().max_height(200.).show(ui, |ui| {
                        for key in &pair.keys {
                            if let Some(endpoint) = key.strip_prefix("Endpoint · ") {
                                if ui.button(endpoint).clicked() {
                                    self.query = endpoint.to_owned();
                                    self.branch.clear();
                                    ui.close_menu();
                                }
                            }
                        }
                    });
                });
            }
            if pair.keys.iter().any(|s| s.starts_with("Translation · ")) {
                let choices = [
                    "All properties",
                    "Translations",
                    "Missing",
                    "Duplicate",
                    "Tokens",
                    "Untranslated",
                    "Source",
                ];
                egui::ComboBox::from_id_salt("translation filter")
                    .selected_text(choices[self.translation_filter])
                    .show_ui(ui, |ui| {
                        for (i, name) in choices.iter().enumerate() {
                            ui.selectable_value(&mut self.translation_filter, i, *name);
                        }
                    });
            }
            let branches = pair
                .keys
                .iter()
                .filter(|k| k.starts_with("$/") || k.starts_with('/'))
                .filter_map(|k| {
                    if self.changed && sides[0].fields.get(k) == sides[1].fields.get(k) {
                        return None;
                    }
                    let rest = k.strip_prefix(&self.branch)?;
                    let rest = rest.strip_prefix('/').unwrap_or(rest);
                    let (name, _) = rest.split_once('/')?;
                    Some(if self.branch.is_empty() && k.starts_with('/') {
                        format!("/{name}")
                    } else if self.branch.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{}/{name}", self.branch)
                    })
                })
                .collect::<BTreeSet<_>>();
            if !self.branch.is_empty() || !branches.is_empty() {
                egui::ComboBox::from_id_salt("tree path")
                    .selected_text(if self.branch.is_empty() {
                        "All paths"
                    } else {
                        &self.branch
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.branch, String::new(), "All paths");
                        if let Some((parent, _)) = self.branch.rsplit_once('/') {
                            let parent = parent.to_owned();
                            ui.selectable_value(&mut self.branch, parent, "↑ Parent");
                        }
                        for child in branches {
                            ui.selectable_value(&mut self.branch, child.clone(), child);
                        }
                    });
            }
        });
        let keys = pair
            .keys
            .iter()
            .filter(|k| {
                !(self.ignore_execution && k.ends_with("/execution_count"))
                    && k.starts_with(
                        [
                            "",
                            "Translation · ",
                            "Missing · ",
                            "Duplicate · ",
                            "Tokens · ",
                            "Untranslated · ",
                            "Source · ",
                        ][self.translation_filter],
                    )
                    && (self.branch.is_empty()
                        || k.strip_prefix(&self.branch)
                            .is_some_and(|p| p.starts_with('/')))
                    && (!self.changed || sides[0].fields.get(*k) != sides[1].fields.get(*k))
                    && (k.contains(&self.query)
                        || sides
                            .iter()
                            .any(|s| s.fields.get(*k).is_some_and(|v| v.contains(&self.query))))
            })
            .collect::<Vec<_>>();
        if keys.is_empty() {
            ui.weak(if self.changed {
                "No matching property changes."
            } else {
                "No matching properties. Clear the filter or try Hex."
            });
            return true;
        }
        ui.columns(3, |cols| {
            for (col, title) in cols.iter_mut().zip(["Property", "Before", "After"]) {
                col.strong(title);
            }
        });
        ScrollArea::vertical()
            .id_salt("properties")
            .max_height((height - used - 40.).max(60.))
            .show_rows(ui, 20., keys.len(), |ui, range| {
                for row in range {
                    let key = keys[row];
                    let [a, b] = sides
                        .each_ref()
                        .map(|s| s.fields.get(key).map(String::as_str));
                    let mark = match (a, b) {
                        (None, _) => "+ ",
                        (_, None) => "− ",
                        (Some(l), Some(r))
                            if key.starts_with("$/") && json_kind(l) != json_kind(r) =>
                        {
                            "Type Δ "
                        }
                        _ if a != b => "≠ ",
                        _ => "",
                    };
                    ui.columns(3, |cols| {
                        let title = format!("{mark}{key}");
                        for (i, (col, v)) in cols
                            .iter_mut()
                            .zip([title.as_str(), a.unwrap_or("—"), b.unwrap_or("—")])
                            .enumerate()
                        {
                            let copy = if i == 0 { key.as_str() } else { v };
                            let response = col
                                .add(egui::Label::new(v).truncate().sense(egui::Sense::click()))
                                .on_hover_text(
                                    if i > 0 && key.starts_with("$/") && [a, b][i - 1].is_some() {
                                        format!("{} · {v}\nClick to copy", json_kind(v))
                                    } else {
                                        format!("{v}\nClick to copy")
                                    },
                                );
                            if response.clicked() {
                                col.ctx().copy_text(copy.to_owned())
                            }
                            if i == 0 {
                                response.context_menu(|ui| {
                                    if ui.button("Copy key").clicked() {
                                        ui.ctx().copy_text(
                                            key.rsplit('/').next().unwrap_or(key).to_owned(),
                                        );
                                        ui.close_menu();
                                    }
                                    if ui.button("Copy path").clicked() {
                                        ui.ctx().copy_text(key.clone());
                                        ui.close_menu();
                                    }
                                });
                            }
                        }
                    });
                }
            });
        true
    }
}
#[cfg(test)]
mod tests;
