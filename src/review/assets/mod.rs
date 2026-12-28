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
mod blend;
mod bounded;
mod certificate;
mod changeset;
pub(super) mod containers;
mod data;
mod diagram;
mod document;
mod drawing;
mod duckdb;
mod embedded;
mod engine;
mod engineering;
mod events;
mod exchange;
mod formats;
mod gltf;
mod grid;
mod hdf;
mod headers;
pub(super) mod image_info;
mod layout;
pub(super) mod lfs;
mod locale;
mod material;
mod media;
mod netcdf;
mod office;
#[cfg(feature = "audio-output")]
mod opus;
mod package;
mod parquet;
mod particles;
mod parts;
mod plot;
#[cfg(feature = "studio-preview")]
mod projects;
mod references;
mod resources;
mod rig;
mod scene;
mod schema;
mod science;
mod score;
mod seven;
mod spatial;
mod spectrum;
mod sprites;
mod sqlite;
pub(super) mod stats;
mod structured;
mod studio;
mod substance;
mod text;
pub(super) mod thumb;
mod timeline;
#[cfg(feature = "video-preview")]
mod video;
pub(super) use timeline::blob_sizes;
mod tracker;
mod typeface;
mod usdc;
mod uv;
mod xcf;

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
    source_charge: Option<std::sync::Arc<cache::Reservation<'static>>>,
    #[cfg(feature = "audio-output")]
    prepared: Option<std::sync::Arc<[u8]>>,
    capabilities: registry::Capabilities,
    changed_faces: Vec<bool>,
    distances: Vec<f32>,
    layers: BTreeMap<String, Vec<usize>>,
    parts: Option<std::sync::Arc<parts::Parts>>,
    rig: Option<std::sync::Arc<rig::Rig>>,
    material: Option<material::Library>,
    mermaid: Option<diagram::Graph>,
    blocks: Vec<layout::Block>,
    unavailable: bool,
    missing_object: Option<lfs::Object>,
    bytes: std::sync::Arc<[u8]>,
    fields: Fields,
    plot: plot::Plot,
}
fn only_present(present: [bool; 2]) -> Option<usize> {
    match present {
        [true, false] => Some(0),
        [false, true] => Some(1),
        _ => None,
    }
}
impl Asset {
    // Include the owned buffers retained alongside the original file. Skip
    // complex or dependency-backed views until their allocation costs are known.
    fn cache_size(&self) -> Option<usize> {
        use plot::Plot;
        fn allocated<T>(v: &Vec<T>) -> usize {
            v.capacity() * size_of::<T>()
        }
        if self.rig.is_some()
            || self.material.is_some()
            || self.mermaid.is_some()
            || self.missing_object.is_some()
            || !self.blocks.is_empty()
        {
            return None;
        }
        let mut bytes = size_of::<Self>()
            + self.bytes.len()
            + allocated(&self.changed_faces)
            + allocated(&self.distances);
        #[cfg(feature = "audio-output")]
        if let Some(wav) = &self.prepared {
            bytes = bytes.checked_add(wav.len())?;
        }
        if let Some(parts) = &self.parts {
            bytes = bytes.checked_add(parts.retained_bytes())?;
        }
        for (name, indices) in &self.layers {
            bytes = bytes.checked_add(name.capacity() + allocated(indices) + 144)?;
        }
        for (name, value) in &self.fields {
            bytes = bytes.checked_add(name.capacity() + value.capacity() + 144)?;
        }
        let extra = match &self.plot {
            Plot::Animation(frames) => frames.iter().try_fold(allocated(frames), |n, f| {
                n.checked_add(allocated(&f.pixels.pixels) + 128)
            })?,
            Plot::Mesh(v) => allocated(v),
            Plot::Segments(v) => allocated(v),
            Plot::Points(v) => allocated(v),
            Plot::Palette(v) => allocated(v),
            Plot::Audio(samples, img, envelope) => {
                let base = allocated(samples)
                    + img.as_ref().map_or(0, |img| allocated(&img.pixels))
                    + allocated(&envelope.bands);
                envelope
                    .bands
                    .iter()
                    .try_fold(base, |n, b| n.checked_add(allocated(b)))?
            }
            Plot::None => 0,
            _ => return None,
        };
        bytes.checked_add(extra)
    }
    fn pcm_tracks(&self) -> impl Iterator<Item = usize> + '_ {
        self.fields
            .range("AVI PCM · ".to_owned()..)
            .take_while(|(k, _)| k.starts_with("AVI PCM · "))
            .filter_map(|(k, _)| k.strip_prefix("AVI PCM · ")?.parse().ok())
    }
    fn has_sound(&self) -> bool {
        self.capabilities.audio
            || self.pcm_tracks().next().is_some()
            || (self.bytes.starts_with(b"FSB5") && matches!(self.plot, plot::Plot::Audio(..)))
    }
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
        if self.has_sound() && cfg!(feature = "audio-output") {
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
        if reference.len() > 4096
            || reference.chars().any(char::is_control)
            || reference.contains(['\\', ':', '\0'])
            || reference.starts_with('/')
        {
            return None;
        }
        for part in reference.split('/') {
            match part {
                "." => continue,
                ".." => {
                    parts.pop()?;
                }
                "" => return None,
                s if protected_component(s) || s.ends_with([' ', '.']) => return None,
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
    resolve(source.bytes(root, 32)?, root)
}
fn resolve(data: Vec<u8>, root: &Path) -> Result<(Vec<u8>, Option<String>), String> {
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
    if let Some(bytes) = lfs::cached(root, id, size) {
        return Ok((bytes, Some(id.to_owned())));
    }
    let common = if root.join(".git").is_file() {
        let out = process::collect(
            preview_git(root).args(["rev-parse", "--path-format=absolute", "--git-common-dir"]),
            65536,
            &|| false,
        )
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
// Keep source identity for Hex if a decoder unwinds. Drop all partially
// constructed geometry, tracks and fields, and never cache this result.
fn guard_parser(asset: &mut Asset, decode: impl FnOnce(&mut Asset)) -> bool {
    let fields = asset.fields.clone();
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(asset))).is_ok() {
        return true;
    }
    *asset = Asset {
        fields,
        ..Default::default()
    };
    formats::field(
        &mut asset.fields,
        "Preview issue",
        "The reader stopped unexpectedly. Open Hex to inspect this file or retry the preview.",
    );
    false
}
fn decode_asset(root: &Path, src: &Source, bytes: &[u8], kind: String, a: &mut Asset) {
    headers::inspect(bytes, &mut a.fields);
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
    if a.capabilities == registry::Capabilities::default()
        && registry::lookup(src.name()) == registry::Capabilities::default()
    {
        formats::field(
            &mut a.fields,
            "Preview support",
            "No specialized viewer recognized this file. Use Patch for text or Hex for bytes.",
        );
    }
    if kind == "mtl" {
        a.material = material::read(root, src, bytes, &mut a.fields);
    } else if kind == "sbsar" {
        a.material = material::exports(root, src, &mut a.fields);
    }
    if matches!(kind.as_str(), "glb" | "gltf" | "json" | "bvh") {
        a.rig = rig::read(root, src, bytes, &kind, &mut a.fields).map(std::sync::Arc::new);
    }
    if matches!(kind.as_str(), "md" | "markdown") && bytes.len() <= 2 * 1024 * 1024 {
        a.mermaid = std::str::from_utf8(bytes)
            .ok()
            .and_then(|t| diagram::fenced(t, &mut a.fields));
    }
    a.plot = formats::analyse_as(root, src, bytes, &mut a.fields, kind);
    #[cfg(feature = "audio-output")]
    if (a.fields.get("Codec").is_some_and(|v| v == "Opus") && bytes.starts_with(b"OggS"))
        || (bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
            && a.fields.values().any(|v| v == "A_OPUS"))
    {
        let decoded = std::panic::catch_unwind(|| {
            if bytes.starts_with(b"OggS") {
                opus::wave(bytes)
            } else {
                media::opus_track(bytes)
            }
        })
        .ok()
        .flatten();
        if let Some((wav, limited)) = decoded {
            a.fields.remove("Audio");
            a.fields.remove("Preview support");
            let mut stats = Fields::default();
            if let Some(plot) = formats::wav(&wav, &mut stats) {
                stats.remove("Codec");
                a.fields.extend(stats);
                a.fields.insert(
                    "Opus playback".into(),
                    if limited {
                        "First 60 seconds"
                    } else {
                        "48 kHz PCM"
                    }
                    .into(),
                );
                if matches!(a.plot, plot::Plot::None | plot::Plot::Audio(..)) {
                    a.plot = plot;
                }
                a.prepared = Some(wav.into());
                a.capabilities.audio = true;
            }
        } else {
            a.fields.insert(
                "Opus playback".into(),
                "Invalid or unsupported stream".into(),
            );
        }
    }
    if a.fields.contains_key("Ticks per quarter")
        && matches!(
            a.fields.get("MIDI format").map(String::as_str),
            Some("0" | "1")
        )
        && matches!(&a.plot,plot::Plot::Table(table) if !table.rows.is_empty())
    {
        a.capabilities.audio = true;
        a.fields.insert("MIDI playback".into(),"Local sine tones · first 4096 completed notes and 60 seconds · no pedals, programs or percussion samples".into());
    }
    a.blocks = match &a.plot {
        plot::Plot::Graph(g) => g.blocks.clone(),
        plot::Plot::Document(lines) => lines
            .iter()
            .filter_map(|l| l.block.clone())
            .take(256)
            .collect(),
        _ => vec![],
    };
    if matches!(a.plot, plot::Plot::Segments(_)) {
        for (key, value) in &a.fields {
            if let (Some(i), Some((layer, _))) = (
                key.strip_prefix("Route ")
                    .and_then(|s| s.parse::<usize>().ok()),
                value.split_once(" ["),
            ) {
                if !layer.is_empty() {
                    a.layers.entry(layer.to_owned()).or_default().push(i);
                }
            }
        }
    }
    embedded::metadata(bytes, &mut a.fields);
    studio::metrics(&a.plot, &mut a.fields);
    if !settings::current().skip_analysis {
        a.parts = parts::analyse(a.plot.geometry(), &mut a.fields).map(std::sync::Arc::new);
    }
}
fn inspect(root: &Path, src: &Source) -> Asset {
    let mut a = Asset::default();
    if matches!(src, Source::Absent) {
        return a;
    }
    if let Some(target) = src.link_text(root) {
        formats::field(
            &mut a.fields,
            "File type",
            "Symbolic link · target was not opened",
        );
        formats::field(&mut a.fields, "Link target", &target);
        a.bytes = target.into_bytes().into();
        return a;
    }
    let resolved = src.bytes(root, 32).and_then(|data| {
        let candidate = pointer(&data).map(|(id, size)| lfs::Object {
            id: id.into(),
            size,
            root: root.to_owned(),
        });
        let result = resolve(data, root);
        if result.is_err() {
            a.missing_object = candidate;
        }
        result
    });
    match resolved {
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
                "3ds"
                    | "pfm"
                    | "fit"
                    | "fits"
                    | "unitypackage"
                    | "fcstd"
                    | "stl"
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
            let Some(charge) = cache::source(bytes.len()) else {
                a.unavailable = true;
                a.fields.insert(
                    "Unavailable".into(),
                    "Preview source budget reached. Close other previews and retry.".into(),
                );
                return a;
            };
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
            let decoded =
                guard_parser(&mut a, |asset| decode_asset(root, src, &bytes, kind, asset));
            a.source_charge = Some(charge);
            a.bytes = bytes.into();
            if decoded && independent {
                if let Some(size) = a.cache_size() {
                    CACHE.with(|c| c.borrow_mut().put(key, &a, size));
                }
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
    #[cfg(test)]
    fn try_load(
        root: &Path,
        sources: [Source; 2],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        Self::load_reporting(root, sources, cancelled, |_, _| {})
    }
    fn load_reporting(
        root: &Path,
        sources: [Source; 2],
        cancelled: &dyn Fn() -> bool,
        mut ready: impl FnMut(usize, &Asset),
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
        ready(0, &before);
        check()?;
        let after = inspect(root, &after);
        check()?;
        ready(1, &after);
        check()?;
        let mut sides = [before, after];
        schema::compare(&mut sides);
        if !settings::current().skip_analysis {
            studio::compare(&mut sides);
        }
        check()?;
        avi::ranges(&mut sides);
        archive::compare(&mut sides);
        check()?;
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
// Each request owns a separate channel. Never publish half of a comparison
// into the final Pair or copy the decoded pixel buffers into a progress event.
struct SideSummary {
    index: usize,
    bytes: usize,
    fields: usize,
    detail: Option<String>,
}
impl SideSummary {
    fn new(index: usize, asset: &Asset) -> Self {
        Self {
            index,
            bytes: asset.bytes.len(),
            fields: asset.fields.len(),
            detail: [
                "Unavailable",
                "Dimensions",
                "Video dimensions",
                "Codec",
                "Media type",
                "File type",
            ]
            .iter()
            .find_map(|&k| asset.fields.get(k).cloned()),
        }
    }
}
struct Progress {
    rx: Receiver<SideSummary>,
    summaries: Vec<SideSummary>,
}
impl Progress {
    fn show(&mut self, ui: &mut Ui, sources: &[Source; 2]) {
        self.summaries.extend(self.rx.try_iter());
        ui.label(match self.summaries.len() {
            0 => "Reading local files…",
            1 => "Reading the second revision…",
            _ => "Comparing revisions…",
        });
        for item in &self.summaries {
            if matches!(sources[item.index], Source::Absent) {
                continue;
            }
            let label = ["Before", "After"][item.index];
            let detail = item.detail.as_deref().unwrap_or("");
            let text = format!(
                "{label} · {} B · {} fields  {detail}",
                item.bytes, item.fields
            );
            ui.add(egui::Label::new(&text).truncate())
                .on_hover_text(text);
        }
    }
}

#[derive(Default)]
pub(super) struct Inspector {
    progress: Option<Progress>,
    pair: HistoryLoad<Pair>,
    downloads: [lfs::Panel; 2],
    pub(super) invalidate_image: bool,
    pub patch: bool,
    active: Option<bool>,
    hex: bool,
    binary: binary::Controls,
    hex_position: Option<(usize, usize, bool)>,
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
    resources_only: bool,
    translation_filter: usize,
    language: String,
    tree: structured::Tree,
    slice: science::Slice,
    rig_view: rig::View,
    ignore_execution: bool,
    offset: usize,
    camera: Option<plot::Camera>,
    material_view: material::View,
    renders: [substance::Panel; 2],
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
    #[cfg(test)]
    fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        sources: &[Source; 2],
        height: f32,
        image: bool,
        binary: bool,
    ) -> bool {
        self.navigate(ui, sources, image, binary);
        chrome::workspace(ui, height, |ui, tools| {
            self.content(ui, tools, root, sources, height, image)
        })
    }
    pub(super) fn navigate(
        &mut self,
        ui: &mut Ui,
        sources: &[Source; 2],
        image: bool,
        binary: bool,
    ) {
        if sources.iter().all(|s| matches!(s, Source::Absent)) {
            return;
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
        chrome::bar(ui, |ui| {
            if image
                && ui
                    .choice(self.timeline.is_none() && !*active && !self.patch, "Image")
                    .on_hover_text("Compare rendered images and pixel differences")
                    .clicked()
            {
                self.timeline = None;
                *active = false;
                self.patch = false
            }
            if !self.historical
                && ui
                    .choice(
                        self.timeline.is_none() && !*active && (self.patch || !image),
                        "Patch",
                    )
                    .on_hover_text("Read the Git diff as text")
                    .clicked()
            {
                self.timeline = None;
                *active = false;
                self.patch = true
            }
            if ui
                .choice(self.timeline.is_none() && *active && !self.hex, "Preview")
                .on_hover_text("Compare properties and structured content")
                .clicked()
            {
                self.timeline = None;
                *active = true;
                self.hex = false
            }
            if ui
                .choice(self.timeline.is_none() && *active && self.hex, "Hex")
                .on_hover_text("Search the original bytes and jump between changed regions")
                .clicked()
            {
                self.timeline = None;
                *active = true;
                self.hex = true
            }
            if !self.historical
                && ui
                    .choice(self.timeline.is_some(), "Revisions")
                    .on_hover_text(
                        "Choose two local commits to compare, including earlier filenames",
                    )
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
                    .choice(self.references.is_some(), "References")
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
                    .button("Cancel")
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
                && ui.button(if retry { "Retry" } else { "Reload" }).clicked()
            {
                self.cancelled = false;
                self.downloads = Default::default();
                self.invalidate_image = true;
                self.diagram = Default::default();
                self.document = Default::default();
                self.type_view = Default::default();
                self.material_view = Default::default();
                self.renders = Default::default();
                self.branch.clear();
                self.translation_filter = 0;
                self.resources_only = false;
                self.language.clear();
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
                self.hex_position = None;
                self.offset = 0
            }
        });
        #[cfg(feature = "audio-output")]
        if self.timeline.is_some() || !*active || self.hex || matches!(self.pair, HistoryLoad::Idle)
        {
            self.audio.stop()
        }
        if !matches!(self.pair, HistoryLoad::Reading(..)) || self.timeline.is_some() || !*active {
            self.progress = None
        }
        if self.timeline.is_some() || !*active {
            if matches!(self.pair, HistoryLoad::Reading(..)) {
                self.pair = HistoryLoad::Idle;
            }
            self.dependency = None;
            self.downloads = Default::default();
            self.renders = Default::default();
        }
        if self.timeline.is_some() {
            self.references = None;
        }
        if self.hex || self.timeline.is_some() || !*active {
            if let Some(camera) = &mut self.camera {
                camera.suspend()
            }
            self.embedded = Default::default();
            self.playback.suspend();
        }
    }
    pub(super) fn content(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        root: &Path,
        sources: &[Source; 2],
        height: f32,
        image: bool,
    ) -> bool {
        if sources.iter().all(|s| matches!(s, Source::Absent)) {
            return false;
        }
        let active = self.active.get_or_insert(false);
        if let Some(t) = &mut self.timeline {
            let source = if matches!(sources[1], Source::Absent) {
                &sources[0]
            } else {
                &sources[1]
            };
            t.draw(ui, tools, root, source, image, height);
            return true;
        }
        if let Some(refs) = &mut self.references {
            refs.draw(ui, tools, root, sources)
        }
        if !*active {
            return false;
        }
        if self.cancelled || !matches!(self.pair, HistoryLoad::Ready(Ok(_))) {
            chrome::heading(tools, "File details");
            for (source, name) in sources.iter().zip(["Before", "After"]) {
                chrome::detail(tools, name, &source.revision());
            }
        }
        if self.cancelled {
            ui.weak("Preview cancelled. Choose Retry to load it again.");
            return true;
        }
        let request = matches!(self.pair, HistoryLoad::Idle).then(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel(2);
            self.progress = Some(Progress {
                rx,
                summaries: vec![],
            });
            (root.to_owned(), sources.clone(), tx, ui.ctx().clone())
        });
        let Some(pair) = self.pair.request(ui, false, move |cancelled| {
            let (path, src, tx, ctx) = request.ok_or("Missing preview request")?;
            Pair::load_reporting(&path, src, cancelled, |i, a| {
                if tx.try_send(SideSummary::new(i, a)).is_ok() {
                    ctx.request_repaint()
                }
            })
        }) else {
            if matches!(self.pair, HistoryLoad::Reading(..)) {
                if let Some(progress) = &mut self.progress {
                    progress.show(ui, sources)
                } else {
                    ui.label("Reading local files…");
                }
            } else {
                self.progress = None
            }
            return true;
        };
        self.progress = None;
        let file_details = |tools: &mut Ui, pair: &Pair| {
            chrome::heading(tools, "File details");
            for (i, side) in pair.sides.iter().enumerate() {
                let size = if matches!(sources[i], Source::Absent) {
                    "Absent".to_owned()
                } else if side.unavailable {
                    "Unavailable".to_owned()
                } else {
                    chrome::bytes(side.bytes.len())
                };
                chrome::detail(tools, ["Before", "After"][i], &size);
            }
        };
        if self.hex {
            file_details(tools, pair);
        }
        let mut reload = false;
        for (i, side) in pair.sides.iter().enumerate() {
            if let Some(key) = &side.missing_object {
                ui.push_id(("LFS", i), |ui| {
                    ui.strong(format!(
                        "{} · LFS · {} bytes",
                        ["Before", "After"][i],
                        key.size
                    ));
                    reload |= self.downloads[i].show(ui, key);
                });
            }
        }
        if reload {
            let historical = self.historical;
            *self = Self {
                historical,
                active: Some(true),
                invalidate_image: true,
                ..Default::default()
            };
            ui.ctx().request_repaint();
            return true;
        }
        if !self.hex && self.type_view.controls(tools, pair) {
            self.playback = Default::default();
        }
        if !self.hex {
            for (i, side) in pair.sides.iter_mut().enumerate() {
                if self.renders[i].show(tools, root, &sources[i], i, side) {
                    self.material_view = Default::default();
                    pair.keys = pair
                        .sides
                        .iter()
                        .flat_map(|s| s.fields.keys().cloned())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect();
                    break;
                }
            }
        }
        if !self.hex && self.material_view.controls(tools, &mut pair.sides) {
            self.camera = None;
        }
        let sides = &pair.sides;
        if !image && sides.iter().any(|side| side.capabilities.image) {
            ui.ctx().request_repaint();
        }
        let width = ui.available_width();
        for (label, asset) in ["Before", "After"].into_iter().zip(sides) {
            if let Some(issue) = asset
                .fields
                .get("Preview issue")
                .or_else(|| asset.fields.get("Preview support"))
                .filter(|_| !self.hex)
            {
                ui.label(format!("{label} · {issue}"));
            }
            if let Some(error) = asset
                .fields
                .get("Unavailable")
                .filter(|_| asset.unavailable)
            {
                let ink = layout::readable_ink(ui.visuals().panel_fill, ui.visuals().warn_fg_color);
                ui.colored_label(ink, format!("{label} · {error}"));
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
            let previous_offset = self.offset;
            chrome::heading(tools, "Byte navigation");
            chrome::bar(tools, |ui| {
                ui.label("Byte offset");
                ui.add(egui::DragValue::new(&mut self.offset).range(0..=len - 1));
                if let Some(n) = pair.first {
                    if ui
                        .button(format!("First · {n}"))
                        .on_hover_text("Jump to the first differing byte")
                        .clicked()
                    {
                        self.offset = n
                    }

                    for (back, label, key) in [
                        (true, "Previous", egui::Key::F7),
                        (false, "Next", egui::Key::F8),
                    ] {
                        if ui
                            .button(label)
                            .on_hover_text(format!("{label} changed region ({key:?})"))
                            .clicked()
                            || shortcut(ui, key)
                        {
                            self.offset =
                                binary::region(&pair.regions, self.offset, back).unwrap_or(n);
                        }
                    }
                    ui.end_row();
                    ui.label(format!("{} differing offsets", pair.changed_bytes));
                    if pair.regions.len() == 4096 {
                        ui.weak("Navigation limited to 4096 regions");
                    }
                } else {
                    ui.weak("Identical bytes");
                }
            });
            if previous_offset != self.offset {
                self.binary.cancel_search();
            }
            let stride = self.binary.draw(
                tools,
                pair,
                &mut self.offset,
                if width < 640. { 8 } else { 16 },
            );
            let wide = width >= stride as f32 * 68. + 280.;
            let line = ui.text_style_height(&egui::TextStyle::Monospace);
            let row_height = if wide {
                line
            } else {
                line * 2. + ui.spacing().item_spacing.y
            };
            let position = (self.offset, stride, wide);
            let mut area = ScrollArea::both().id_salt("hex").max_height(height);
            if self.hex_position.replace(position) != Some(position) {
                area = area.scroll_offset(egui::Vec2::ZERO);
            }
            area.show_rows(
                ui,
                row_height,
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
                            let label =
                                offset.map_or_else(|| "--------".into(), |n| format!("{n:08X}"));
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
                        let mut draw_line = |text: String| {
                            ui.add(egui::Label::new(RichText::new(text).monospace()).extend());
                        };
                        if wide {
                            draw_line(labels.join("    "));
                        } else {
                            for label in labels {
                                draw_line(label);
                            }
                        }
                    }
                },
            );
            return true;
        }
        if sides.iter().any(Asset::has_sound) {
            #[cfg(feature = "audio-output")]
            {
                chrome::heading(tools, "Audio playback");
                self.audio.show(tools, sides);
            }
            #[cfg(not(feature = "audio-output"))]
            ui.weak("Playback requires a build with the audio-output feature.");
        }
        let paths = pair
            .keys
            .iter()
            .filter_map(|k| k.strip_prefix("Resource · "))
            .filter(|k| k.len() < 200 && !k.contains([':', '?', '#']) && registry::lookup(k).image)
            .take(32)
            .collect::<Vec<_>>();
        if !paths.is_empty() {
            tools.menu_button("Referenced images", |ui| {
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
                close = ui.button("Close image").clicked();
            });
            ui.push_id("related image", |ui| {
                tools.push_id("related controls", |tools| {
                    view.draw_with(ui, tools, ["Before", "After"], height * 0.6)
                });
            });
            if close {
                self.dependency = None
            }
        }
        self.archive.draw(ui, tools, sides);
        self.embedded.draw(ui, tools, sides);
        spatial::profile(ui, sides);
        self.slice.draw(ui, tools, sides);
        self.rig_view.draw(ui, tools, sides);
        if sides
            .iter()
            .any(|s| s.fields.contains_key("Notebook cells"))
        {
            tools.checkbox(
                &mut self.ignore_execution,
                "Hide execution counts in properties",
            );
        }
        self.tree.draw(ui, tools, sides);
        layout::draw(ui, sides);
        let used = self.diagram.show(ui, tools, sides, height);
        let used = if used > 0. {
            used
        } else {
            self.grid.draw(ui, tools, sides, height)
        };
        let used = if used > 0. {
            used
        } else {
            self.document.show(ui, tools, sides, height)
        };
        let used = if used > 0. {
            used
        } else {
            self.playback.draw(ui, tools, sides, height, root, sources)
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
            if sides.iter().any(|s| !s.plot.geometry().is_empty()) {
                camera.studio.lighting_map(tools, root, sources);
            }
            let used = plot::show(ui, tools, sides, camera, height);
            #[cfg(feature = "audio-output")]
            self.audio.sync(camera);
            used
        };
        file_details(tools, pair);
        tools.vertical(|ui| {
            if !pair.unavailable() {
                ui.strong(format!(
                    "{} changed bytes · {} fields",
                    pair.changed_bytes,
                    pair.keys.len()
                ))
                .on_hover_text(
                    "Bytes at differing offsets, including any extra bytes on either side",
                );
            }
            ui.menu_button("Details",|ui|{
                ui.set_max_width(265.);
                ui.checkbox(&mut self.collapsed,"Hide property table");
                ui.label("Tab moves between controls. Enter or Space activates the focused control.");
                ui.label("In Hex, use F7 and F8 to jump between changes.");
                ui.separator();
                for (index,asset) in sides.iter().enumerate() {
                    ui.strong(["Before","After"][index]);
                    ui.label(sources[index].revision());
                    if !matches!(sources[index],Source::Absent) {
                        ui.label(asset.describe());
                    }
                }
                ui.separator();
                if ui.button("Copy property comparison as JSON").on_hover_text("Includes all displayed metadata and values, which may contain sensitive information").clicked() {
                    if let Ok(json)=serde_json::to_string_pretty(&[&sides[0].fields,&sides[1].fields]) {
                        ui.ctx().copy_text(json);
                    }
                    ui.close_menu();
                }
            });
        });
        if used > 0. {
            ui.separator();
            if ui
                .choice(
                    !self.collapsed,
                    format!("Properties · {} fields", pair.keys.len()),
                )
                .clicked()
            {
                self.collapsed = !self.collapsed;
            }
            if self.collapsed {
                return true;
            }
        } else {
            chrome::heading(ui, "Properties");
        }
        chrome::bar(ui, |ui| {
            let search = ui
                .add(
                    chrome::field(&mut self.query)
                        .id_salt("property-search")
                        .desired_width(ui.available_width().min(145.))
                        .hint_text("Find property"),
                )
                .named("Find property or value")
                .on_hover_text("Filter property names and values");
            if !self.query.is_empty() && ui.button("Clear search").clicked() {
                self.query.clear();
                search.request_focus();
            }
            ui.checkbox(&mut self.changed, "Changes only");
            if pair.keys.iter().any(|k| k.starts_with("Resource · ")) {
                ui.switch(&mut self.resources_only, "Unavailable resources")
                    .on_hover_text(
                        "Show missing, blocked and oversized dependencies on either side",
                    );
            }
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
                if pair.keys.iter().any(|k| k.starts_with("Language · ")) {
                    chrome::combo(ui, "catalog language")
                        .selected_text(if self.language.is_empty() {
                            "All languages"
                        } else {
                            &self.language
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.language, String::new(), "All languages");
                            for lang in pair
                                .keys
                                .iter()
                                .filter_map(|k| k.strip_prefix("Language · "))
                            {
                                ui.selectable_value(&mut self.language, lang.to_owned(), lang);
                            }
                        });
                }
                let choices = [
                    "All properties",
                    "Translations",
                    "Missing",
                    "Duplicate",
                    "Tokens",
                    "Untranslated",
                    "Source",
                ];
                chrome::combo(ui, "translation filter")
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
                chrome::combo(ui, "tree path")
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
                (!self.resources_only
                    || k.starts_with("Resource · ")
                        && sides.iter().any(|s| {
                            s.fields.get(*k).is_some_and(|v| {
                                v.starts_with("Missing") || v.starts_with("Blocked")
                            })
                        }))
                    && (self.language.is_empty()
                        || k.split_once(" · ")
                            .and_then(|(_, s)| s.split_once('/'))
                            .is_some_and(|(lang, _)| lang == self.language))
                    && !(self.ignore_execution && k.ends_with("/execution_count"))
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
                "No matching properties."
            });
            if self.changed
                || self.resources_only
                || !self.query.is_empty()
                || !self.language.is_empty()
                || self.translation_filter != 0
                || !self.branch.is_empty()
                || self.ignore_execution
            {
                if ui.button("Reset property filters").clicked() {
                    self.query.clear();
                    self.branch.clear();
                    self.language.clear();
                    self.translation_filter = 0;
                    self.ignore_execution = false;
                    self.resources_only = false;
                    self.changed = false;
                }
            } else {
                ui.weak("Try Hex to inspect the original data.");
            }
            return true;
        }
        let narrow = ui.available_width() < 460.;
        if !narrow {
            ui.columns(3, |cols| {
                for (col, title) in cols.iter_mut().zip(["Property", "Before", "After"]) {
                    col.strong(title);
                }
            });
        }
        let cell_height = ui
            .text_style_height(&egui::TextStyle::Button)
            .ceil()
            .max(ui.spacing().interact_size.y)
            + 2.;
        let row_height = if narrow {
            3. * cell_height + 2. * ui.spacing().item_spacing.y
        } else {
            cell_height
        };
        let gap = ui.spacing().item_spacing.y;
        let rows = ((height - used - 40.) / (row_height + gap))
            .floor()
            .max(if narrow { 2. } else { 3. });
        ScrollArea::vertical()
            .id_salt(("properties", narrow))
            .max_height(rows * (row_height + gap) - gap)
            .show_rows(ui, row_height, keys.len(), |ui, range| {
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
                    let title = format!("{mark}{key}");
                    let draw = |col: &mut Ui, i: usize| {
                        let v = [title.as_str(), a.unwrap_or("—"), b.unwrap_or("—")][i];
                        let label = if narrow && i != 0 {
                            format!("{}  {v}", ["", "Before", "After"][i])
                        } else {
                            v.to_owned()
                        };
                        let copy = if i == 0 { key.as_str() } else { v };
                        let text = if i == 0 {
                            RichText::new(&label).strong()
                        } else {
                            RichText::new(&label)
                        };
                        let surface = col.visuals().panel_fill;
                        let tone = if i == 2 && a != b {
                            interface::accent(col)
                        } else {
                            col.visuals().text_color()
                        };
                        let intensity = if i == 0 || (i == 2 && a != b) {
                            0.12
                        } else {
                            0.04
                        };
                        let response = col
                            .add(
                                egui::Button::new(text)
                                    .truncate()
                                    .frame(true)
                                    .fill(surface.lerp_to_gamma(tone, intensity))
                                    .stroke(egui::Stroke::new(
                                        1.0_f32,
                                        surface.lerp_to_gamma(tone, 0.2),
                                    ))
                                    .min_size(egui::vec2(col.available_width(), cell_height)),
                            )
                            .on_hover_text(
                                if i > 0 && key.starts_with("$/") && [a, b][i - 1].is_some() {
                                    format!("{} · {v}\nClick to copy", json_kind(v))
                                } else {
                                    format!("{v}\nClick to copy")
                                },
                            );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                format!("Copy {} {key} {v}", ["property", "before", "after"][i]),
                            )
                        });
                        if response.has_focus() || response.hovered() {
                            col.painter().rect_stroke(
                                response.rect,
                                2.,
                                (1., interface::accent(col)),
                                egui::StrokeKind::Inside,
                            );
                        }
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
                    };
                    ui.push_id(key, |ui| {
                        if narrow {
                            for i in 0..3 {
                                draw(ui, i)
                            }
                        } else {
                            ui.columns(3, |cols| {
                                for (i, col) in cols.iter_mut().enumerate() {
                                    draw(col, i)
                                }
                            })
                        }
                    });
                }
            });
        true
    }
}
#[cfg(test)]
mod tests;
