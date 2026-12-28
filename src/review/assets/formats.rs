use super::*;
use plot::Plot;
use serde_json::Value;

pub(super) fn field(fields: &mut Fields, key: &str, value: &str) {
    if fields.len() < 4096 {
        fields.insert(
            key.chars().take(256).collect(),
            value.chars().take(512).collect(),
        );
    }
}
fn tree(value: &Value, path: &str, fields: &mut Fields, refs: &mut Vec<String>) {
    if fields.len() >= 4096 || path.len() > 256 {
        return;
    }
    match value {
        Value::Array(items) if !items.is_empty() => {
            for (i, v) in items.iter().take(4096).enumerate() {
                tree(v, &format!("{path}/{i}"), fields, refs);
                if fields.len() >= 4096 {
                    break;
                }
            }
        }
        Value::Object(map) if !map.is_empty() => {
            for (key, v) in map.iter().take(4096) {
                if matches!(key.as_str(), "uri" | "image" | "source" | "template")
                    && refs.len() < 12
                {
                    if let Some(s) = v.as_str().filter(|s| s.len() < 512) {
                        refs.push(s.to_owned())
                    }
                }
                if key.len() <= 128 {
                    tree(
                        v,
                        &format!("{path}/{}", key.replace('~', "~0").replace('/', "~1")),
                        fields,
                        refs,
                    );
                }
                if fields.len() >= 4096 {
                    break;
                }
            }
        }
        _ => field(fields, path, &value.to_string()),
    }
}
pub(super) fn wav(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let mut rest = data.get(12..)?;
    let mut fmt = None;
    let mut pcm = None;
    while rest.len() >= 8 {
        let n = u32::from_le_bytes(rest[4..8].try_into().ok()?) as usize;
        let buf = rest.get(8..8 + n)?;
        match &rest[..4] {
            b"fmt " => fmt = Some(buf),
            b"data" => pcm = Some(buf),
            _ => {}
        }
        rest = rest.get(8 + n + (n % 2)..).unwrap_or_default();
    }
    let f = fmt?.get(..16)?;
    let channels = u16::from_le_bytes([f[2], f[3]]) as usize;
    let rate = u32::from_le_bytes(f[4..8].try_into().ok()?);
    if channels == 0 || rate == 0 || channels > 64 {
        return None;
    }
    field(fields, "Sample rate", &format!("{rate} Hz"));
    field(fields, "Channels", &channels.to_string());
    let kind = u16::from_le_bytes([f[0], f[1]]);
    let bits = u16::from_le_bytes([f[14], f[15]]);
    field(fields, "Bit depth", &bits.to_string());
    field(
        fields,
        "Codec",
        match kind {
            1 => "PCM",
            3 => "IEEE float",
            2 => "Microsoft ADPCM",
            17 => "IMA ADPCM",
            _ => "Unsupported",
        },
    );
    #[cfg(feature = "audio-output")]
    if matches!(kind, 2 | 17) {
        return compressed(data, fields);
    }
    if !matches!((kind, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64)) {
        return None;
    }
    let width = usize::from(bits / 8);
    let pcm = pcm?;
    let total = pcm.len() / (channels * width);
    field(
        fields,
        "Bitrate",
        &format!("{} bps", rate as u64 * channels as u64 * bits as u64),
    );
    let converted;
    let samples = if bits == 16 {
        pcm
    } else {
        converted = pcm
            .chunks_exact(width)
            .take(8_388_608)
            .flat_map(|v| {
                let n = match (kind, bits) {
                    (1, 8) => (i16::from(v[0]) - 128) * 256,
                    (1, _) => i16::from_le_bytes([v[width - 2], v[width - 1]]),
                    (3, 32) => (f32::from_le_bytes(v.try_into().unwrap()) * 32768.) as i16,
                    (3, 64) => (f64::from_le_bytes(v.try_into().unwrap()) * 32768.) as i16,
                    _ => 0,
                };
                n.to_le_bytes()
            })
            .collect::<Vec<_>>();
        converted.as_slice()
    };
    let frames = samples.len() / (channels * 2);
    if frames < total {
        field(
            fields,
            "Analyzed prefix",
            &format!("{:.3} s", frames as f64 / rate as f64),
        )
    }
    field(
        fields,
        "Seconds",
        &format!("{:.4}", total as f64 / rate as f64),
    );
    levels(samples, fields);
    loudness(samples, channels, rate, fields);
    silence(samples, channels, rate, fields);
    let peaks = samples
        .chunks(frames.div_ceil(512).max(1) * channels * 2)
        .map(|c| {
            c.chunks_exact(2)
                .map(|x| i16::from_le_bytes([x[0], x[1]]).unsigned_abs())
                .max()
                .unwrap_or(0) as f32
                / 32768.
        })
        .collect();
    Some(Plot::Audio(
        peaks,
        spectrum::analyse(samples, channels),
        envelopes(samples, channels, rate),
    ))
}
fn deps(root: &Path, src: &Source, refs: Vec<String>, fields: &mut Fields) {
    for r in refs.into_iter().take(12) {
        if r.contains("://") || r.contains(['?', '#']) {
            field(
                fields,
                "External resource",
                "Blocked · remote or parameterized path",
            );
            continue;
        }
        let status = if r.starts_with("data:") {
            "Embedded".into()
        } else if let Some(other) = src.related(&r) {
            match other.bytes(root, 2) {
                Ok(data) => format!("{} B · {:x}", data.len(), Sha256::digest(data)),
                Err(_) => "Missing or over 2 MiB".into(),
            }
        } else {
            "Blocked reference".into()
        };
        field(fields, &format!("Resource · {r}"), &status);
    }
}
#[cfg(test)]
pub(super) fn analyse(root: &Path, src: &Source, data: &[u8], fields: &mut Fields) -> Plot {
    analyse_as(root, src, data, fields, registry::detect(src.name(), data))
}
// Reserve space for semantic fields before adding a potentially huge JSON tree.
// Only actual glTF buffer/image URIs can request reads from the checkout.
fn model(root: &Path, src: &Source, doc: &Value, bin: Option<&[u8]>, fields: &mut Fields) -> Plot {
    let mut refs = Vec::new();
    for group in ["buffers", "images"] {
        for item in doc[group].as_array().into_iter().flatten().take(64) {
            let Some(uri) = item["uri"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 512)
            else {
                continue;
            };
            if !refs.iter().any(|v| v == uri) {
                refs.push(uri.to_owned())
            }
            if refs.len() >= 12 {
                break;
            }
        }
    }
    deps(root, src, refs, fields);
    let plot = gltf::mesh(root, src, doc, bin, fields).unwrap_or_else(|| {
        field(fields, "Geometry", "Missing or unsupported triangle data");
        Plot::None
    });
    tree(doc, "$", fields, &mut Vec::new());
    plot
}
pub(super) fn analyse_as(
    root: &Path,
    src: &Source,
    data: &[u8],
    fields: &mut Fields,
    ext: String,
) -> Plot {
    if registry::camera(&ext) {
        image_info::directory(data, fields);
        if let Some(jpeg) = image_info::camera_preview(data) {
            field(fields, "Embedded JPEG bytes", &jpeg.len().to_string());
            field(
                fields,
                "Preview support",
                "Image displays the embedded JPEG. RAW sensor values are not developed.",
            );
        } else {
            field(
                fields,
                "Preview issue",
                "No supported embedded JPEG found in the camera file.",
            );
        }
        return Plot::None;
    }
    if ext == "binvox" {
        return science::binvox(data, fields).unwrap_or_else(|| {
            field(
                fields,
                "Preview issue",
                "Expected BINVOX 1 with complete run lengths.",
            );
            Plot::None
        });
    }
    if containers::supports(&ext) {
        return containers::inspect(data, &ext, fields);
    }
    #[cfg(feature = "pdf-preview")]
    if ext == "pdf" && data.starts_with(b"%PDF-") {
        if let Ok(doc) = hayro::hayro_syntax::Pdf::new(data.to_vec()) {
            field(fields, "PDF pages", &doc.pages().len().to_string());
        }
        return Plot::None;
    }
    if matches!(ext.as_str(), "nc" | "cdf") {
        return netcdf::tables(data, fields).unwrap_or_else(|| {
            field(
                fields,
                "NetCDF",
                "Expected Classic or 64-bit offset with fixed-size variables",
            );
            Plot::None
        });
    }
    if ext == "pex" {
        return particles::emit(root, src, data, fields).unwrap_or_else(|| {
            field(
                fields,
                "Particle preview",
                "Expected a gravity-mode Particle Designer XML emitter with finite values",
            );
            Plot::None
        });
    }
    if matches!(ext.as_str(), "au" | "snd" | "aiff" | "aif") {
        field(
            fields,
            "Container",
            if data.starts_with(b".snd") {
                "AU"
            } else {
                "AIFF"
            },
        );
        return aiff::wave(data)
            .and_then(|v| wav(&v, fields))
            .unwrap_or_else(|| {
                field(
                    fields,
                    "Audio",
                    "Invalid AIFF/AU or unsupported non-integer PCM, rate or bit depth",
                );
                Plot::None
            });
    }
    if matches!(ext.as_str(), "fbx" | "dae" | "usd" | "usda" | "usdz") {
        return exchange::model(data,&ext,fields).unwrap_or_else(||{
            field(fields,"Interchange","Expected ASCII FBX polygons, USDA meshes or COLLADA triangles within limits. Binary scenes are unsupported.");
            Plot::None
        });
    }
    if matches!(ext.as_str(), "abc" | "musicxml") {
        return score::parse(data, &ext, fields).unwrap_or_else(|| {
            field(fields, "Score", "Malformed or unsupported notation");
            Plot::None
        });
    }
    if matches!(ext.as_str(), "xm" | "it" | "mod" | "s3m")
        && !src
            .name()
            .rsplit('/')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case("go.mod")
    {
        return tracker::parse(data, &ext, fields).unwrap_or_else(|| {
            field(
                fields,
                "Tracker",
                "Unknown format or invalid pattern directory",
            );
            Plot::None
        });
    }
    let mut refs = vec![];
    if matches!(ext.as_str(), "mp4" | "mov" | "m4v" | "m4a") {
        if media::mp4(data, fields).is_none() {
            field(fields, "Container", "Malformed or unsupported box layout")
        }
        #[cfg(feature = "audio-output")]
        if ext == "m4a" {
            if let Some(audio) = compressed(data, fields) {
                return audio;
            }
            field(fields, "Audio", "Unsupported or corrupt M4A stream");
        }
        if ext != "m4a" {
            if let Some(frames) = media::video(data, fields) {
                return frames;
            }
        }
        field(fields, "Playback", "Metadata only");
        return Plot::None;
    }
    if matches!(ext.as_str(), "mid" | "midi") {
        return media::midi(data, fields).unwrap_or_else(|| {
            field(fields, "MIDI", "Invalid stream or event budget exceeded");
            Plot::None
        });
    }
    if matches!(ext.as_str(), "crt" | "der" | "pem" | "cer") {
        if certificate::inspect(data, fields).is_none() {
            field(
                fields,
                "Certificate",
                "Unsupported or malformed public certificate",
            )
        };
        return Plot::None;
    }
    if data.starts_with(b"ASEF") {
        return swatches(data, fields).unwrap_or_default();
    }
    if ext == "act" && matches!(data.len(), 768 | 772) {
        let count = if data.len() == 772 {
            usize::from(u16::from_be_bytes([data[768], data[769]])).min(256)
        } else {
            256
        };
        let mut colors = vec![];
        for (i, c) in data[..768]
            .chunks_exact(3)
            .take(if count == 0 { 256 } else { count })
            .enumerate()
        {
            colors.push(Color32::from_rgb(c[0], c[1], c[2]));
            field(
                fields,
                &format!("Color {i:03}"),
                &format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]),
            );
        }
        return Plot::Palette(colors);
    }
    if matches!(ext.as_str(), "tar" | "tgz" | "gz") {
        if package::archive(data, fields).is_none() {
            field(
                fields,
                "Archive",
                "Invalid, incomplete or over listing limits",
            )
        }
        return Plot::None;
    }
    if ext == "mo" {
        if locale::mo(data, fields).is_none() {
            field(fields, "Translations", "Malformed or unsupported MO")
        }
        return Plot::None;
    }
    if data.starts_with(b"VOX ") {
        return science::vox(data, fields).unwrap_or_default();
    }
    if data.starts_with(b"\x93NUMPY") {
        return science::numpy(data, fields).unwrap_or_default();
    }
    if matches!(ext.as_str(), "las" | "laz") {
        return spatial::las(data, fields).unwrap_or_else(|| {
            if !fields.contains_key("LAZ preview") {
                field(
                    fields,
                    "Preview issue",
                    "Malformed or unsupported LAS point records",
                );
            }
            Plot::None
        });
    }
    if ext == "shp" {
        return spatial::shp(data, fields).unwrap_or_default();
    }
    if ext == "onnx" {
        return science::onnx(data, fields).unwrap_or_else(|| {
            field(fields, "ONNX", "Unsupported or malformed model");
            Plot::None
        });
    }
    if ext == "safetensors" {
        if science::tensors(data, fields).is_none() {
            field(fields, "Tensor data", "Invalid offsets or header limit")
        }
        return Plot::None;
    }
    if matches!(ext.as_str(), "ase" | "aseprite") && data.get(4..6) == Some(&[0xe0, 0xa5]) {
        return ase::decode(data, fields).unwrap_or_else(|| {
            field(
                fields,
                "Aseprite",
                "Invalid, unsupported chunks or over frame budget",
            );
            Plot::None
        });
    }
    if data.starts_with(b"glTF") {
        if let Some((json, bin)) = gltf::container(data) {
            return model(root, src, &json, Some(bin), fields);
        }
        field(fields, "Geometry", "Missing or invalid GLB chunks");
        return Plot::None;
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"AVI ") {
        return avi::decode(data, fields).unwrap_or_else(|| {
            field(
                fields,
                "Video",
                "Only bounded JPEG frames on AVI stream 00 are supported",
            );
            Plot::None
        });
    }
    if matches!(ext.as_str(), "mka" | "mkv" | "webm") {
        if media::tracks(data, fields).is_none() {
            field(
                fields,
                "Preview issue",
                "Missing or unsupported Matroska track directory",
            );
        } else if let Some(plot) = media::matroska(data, fields) {
            return plot;
        } else {
            field(
                fields,
                "Video playback",
                "Track metadata only. Compressed video frames are unavailable.",
            );
        }
    }
    #[cfg(feature = "audio-output")]
    if matches!(
        ext.as_str(),
        "ogg" | "flac" | "mp3" | "aac" | "mka" | "mkv" | "webm"
    ) {
        return compressed(data, fields).unwrap_or_else(|| {
            field(fields, "Audio", "Unsupported or malformed stream");
            Plot::None
        });
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") {
        field(fields, "Format", "WAVE");
        return wav(data, fields).unwrap_or_default();
    }
    if let Some((w, h)) = super::image_info::inspect(data, fields) {
        field(fields, "Dimensions", &format!("{w} × {h}"));
        if w.max(h) <= 2048 {
            return animation::decode(data, fields).unwrap_or_default();
        }
        return Plot::None;
    }
    if ext == "fnt" {
        return typeface::bitmap(root, src, data, fields).unwrap_or_default();
    }
    if matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "woff") {
        let Some(font) = typeface::unpack(data) else {
            field(fields, "Font error", "Invalid WOFF table or size limit");
            return Plot::None;
        };
        field(
            fields,
            "Faces",
            &ttf_parser::fonts_in_collection(&font)
                .unwrap_or(1)
                .to_string(),
        );
        if let Ok(face) = ttf_parser::Face::parse(&font, 0) {
            field(fields, "Glyphs", &face.number_of_glyphs().to_string());
            field(fields, "Units per em", &face.units_per_em().to_string());
            for c in ' '..='~' {
                if let Some(id) = face.glyph_index(c) {
                    field(
                        fields,
                        &format!("Glyph {c}"),
                        &format!("ID {} · advance {:?}", id.0, face.glyph_hor_advance(id)),
                    );
                }
            }
            return drawing::font(&face, fields);
        }
    }
    if data.starts_with(b"SQLite format 3\0") && data.len() >= 100 {
        let database = sqlite::inspect(data, fields);
        if database.is_none() {
            field(fields, "Schema", "Unsupported or malformed SQLite pages")
        }
        for (key, i) in [
            ("Pages", 28),
            ("Schema cookie", 40),
            ("User version", 60),
            ("Application ID", 68),
        ] {
            field(
                fields,
                key,
                &u32::from_be_bytes(data[i..i + 4].try_into().unwrap()).to_string(),
            );
        }
        return database.map(Plot::Database).unwrap_or_default();
    }
    if data.starts_with(b"PK\x03\x04") {
        zip_entries(data, fields);
        if ext == "mxl" {
            let score = fields
                .keys()
                .filter_map(|s| s.strip_prefix("Entry · "))
                .find(|s| {
                    !s.starts_with("META-INF/")
                        && (s.ends_with(".xml") || s.ends_with(".musicxml"))
                        && archive::safe(s)
                })
                .map(str::to_owned);
            return score
                .and_then(|path| composite::member(data, path.as_bytes(), 2 * 1024 * 1024))
                .and_then(|xml| score::parse(&xml, "musicxml", fields))
                .unwrap_or_else(|| {
                    field(
                        fields,
                        "Preview issue",
                        "No readable MusicXML score within the 2 MiB member limit.",
                    );
                    Plot::None
                });
        }
        if ext == "epub" {
            return document::book(data, fields)
                .map(Plot::Document)
                .unwrap_or_else(|| {
                    field(
                        fields,
                        "EPUB",
                        "Unsupported package, chapter path or chapter limit",
                    );
                    Plot::None
                });
        }
        if matches!(ext.as_str(), "ora" | "kra") {
            return artwork::inspect(data, ext == "kra", fields).unwrap_or_default();
        }
        if ext == "npz" {
            return science::npz(data, fields).unwrap_or_default();
        }
        if ext == "3mf" {
            return engineering::mesh(data, fields).unwrap_or_default();
        }
        if matches!(ext.as_str(), "jar" | "vsix" | "nupkg" | "apk" | "zip") {
            for path in [
                "META-INF/MANIFEST.MF",
                "extension.vsixmanifest",
                "extension/package.json",
                "AndroidManifest.xml",
                "[Content_Types].xml",
            ] {
                if let Some(bytes) = composite::member(data, path.as_bytes(), 128 * 1024) {
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        for (i, line) in text.lines().take(128).enumerate() {
                            field(fields, &format!("{path} · {i:03}"), line)
                        }
                    }
                }
            }
        }
        office::inspect(data, &ext, fields);
        if matches!(ext.as_str(), "docx" | "odt" | "odp" | "pptx") {
            return Plot::Document(document::office(fields));
        }
        if ext == "ods" {
            if let Some(tables) = office::ods(data, fields) {
                return Plot::Database(tables);
            }
        }
        if ext == "xlsx" {
            let sheets = office::sheets(fields);
            if !sheets.is_empty() {
                return Plot::Sheets(sheets);
            }
        }
        return Plot::None;
    }
    if ext == "stl" && data.len() >= 84 {
        let count = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
        if count == (data.len() - 84) / 50 && (data.len() - 84) % 50 == 0 {
            field(fields, "Triangles", &count.to_string());
            return Plot::Mesh(
                data[84..]
                    .chunks_exact(50)
                    .take(4000)
                    .map(|t| {
                        std::array::from_fn(|i| {
                            std::array::from_fn(|j| {
                                let k = 12 + i * 12 + j * 4;
                                f32::from_le_bytes(t[k..k + 4].try_into().unwrap())
                            })
                        })
                    })
                    .collect(),
            );
        }
    }
    if data.len() > 2 * 1024 * 1024 {
        return Plot::None;
    }
    if ext == "rtf" {
        return document::rtf(data, fields)
            .map(Plot::Document)
            .unwrap_or_else(|| {
                field(fields, "RTF", "Unsupported or malformed text");
                Plot::None
            });
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return Plot::None;
    };
    if matches!(ext.as_str(), "srt" | "vtt" | "ass" | "ssa") {
        return events::subtitles(text, fields).unwrap_or_default();
    }
    if matches!(ext.as_str(), "log" | "jsonl" | "ndjson") {
        super::text::developer(text, &ext, fields);
        return events::log(text, &ext);
    }
    if matches!(ext.as_str(), "htm" | "html" | "xhtml") {
        return Plot::Document(document::html(text, fields));
    }
    if ext == "pcd" {
        return spatial::pcd(text, fields).unwrap_or_default();
    }
    let filename = src
        .name()
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "graphql" | "graphqls" | "gql")
        || matches!(
            filename.as_str(),
            "yarn.lock" | "requirements.txt" | "go.mod"
        )
    {
        schema::declarations(text, &ext, fields);
        return Plot::None;
    }
    match ext.as_str() {
        "amf" => return engineering::amf(text, fields).unwrap_or_default(),
        "off" | "coff" => {
            return engineering::off(text, fields).unwrap_or_else(|| {
                field(
                    fields,
                    "Preview issue",
                    "Expected OFF or COFF faces within the 4000 triangle limit.",
                );
                Plot::None
            })
        }
        "graphml" => return diagram::graphml(text, fields).unwrap_or_default(),
        "psv" => {
            return data::table(data, b'|', fields)
                .map(Plot::Table)
                .unwrap_or_default()
        }
        "sql" => return schema::sql(text, fields).unwrap_or_default(),
        "dot" | "gv" | "mmd" | "mermaid" | "puml" | "plantuml" | "drawio" | "excalidraw" => {
            return diagram::parse(text, &ext, fields).unwrap_or_else(|| {
                field(
                    fields,
                    "Diagram",
                    "Unsupported graph syntax or compressed data",
                );
                Plot::None
            })
        }
        "po" | "pot" => {
            locale::po(text, fields);
            return Plot::None;
        }
        "meta" => return super::text::developer(text, "unity", fields).unwrap_or_default(),
        "step" | "stp" => return engineering::step(text, fields).unwrap_or_default(),
        "iges" | "igs" => return engineering::iges(text, fields).unwrap_or_default(),
        "gbr" | "gtl" | "gbl" | "drl" => {
            return engineering::board(text, ext == "drl", fields).unwrap_or_default()
        }
        "dxf" => return engineering::dxf(text, fields).unwrap_or_default(),
        "gcode" | "gco" => return engineering::gcode(text, fields).unwrap_or_default(),
        "kicad_pcb" | "kicad_sch" | "kicad_mod" | "kicad_sym" => {
            return engineering::kicad(text, fields).unwrap_or_default()
        }
        _ => {}
    }
    if matches!(ext.as_str(), "unity" | "prefab" | "mat" | "tscn" | "tres") {
        if let Some(graph) = engine::hierarchy(text, &ext, fields) {
            return graph;
        }
    }
    if matches!(
        ext.as_str(),
        "glsl"
            | "hlsl"
            | "wgsl"
            | "shader"
            | "gdshader"
            | "vert"
            | "frag"
            | "metal"
            | "comp"
            | "geom"
            | "tesc"
            | "tese"
            | "glslinc"
            | "hlsli"
            | "cginc"
            | "compute"
    ) {
        super::text::developer(text, &ext, fields);
        return Plot::Document(document::shader(text, fields));
    }
    if ext == "tex" || ext == "latex" {
        return Plot::Document(document::latex(text, fields));
    }
    if matches!(ext.as_str(), "md" | "markdown" | "adoc" | "asciidoc") {
        return Plot::Document(document::markdown(text, fields));
    }
    if matches!(
        ext.as_str(),
        "proto"
            | "glsl"
            | "vert"
            | "frag"
            | "hlsl"
            | "shader"
            | "wgsl"
            | "gdshader"
            | "tscn"
            | "tres"
            | "ini"
            | "cfg"
            | "qml"
            | "css"
            | "unity"
            | "prefab"
            | "mat"
            | "log"
            | "jsonl"
            | "ndjson"
            | "ply"
            | "stl"
            | "srt"
            | "vtt"
    ) {
        return super::text::developer(text, &ext, fields).unwrap_or_default();
    }
    if ext == "strings" {
        locale::apple(text, fields);
        return Plot::None;
    }
    if matches!(ext.as_str(), "resx" | "xlf" | "xliff") || filename == "strings.xml" {
        if locale::xml(text, fields).is_none() {
            field(
                fields,
                "Localization reader",
                "Malformed XML or resource limits exceeded",
            );
        }
    }
    let parsed = match ext.as_str() {
        "csv" | "tsv" => {
            return match data::table(data, if ext == "tsv" { b'\t' } else { b',' }, fields) {
                Ok(table) => Plot::Table(table),
                Err(msg) => {
                    field(fields, "Reader", msg);
                    Plot::None
                }
            }
        }
        "xml" | "mtlx" | "xliff" | "resx" | "xlf" | "xaml" | "ui" | "fxml" | "axaml" | "uxml"
        | "xib" | "storyboard" | "x3d" | "scml" | "tmx" | "tsx" | "musicxml" | "csproj"
        | "nuspec" | "xsd" | "gpx" | "kml"
            if text.trim_start().starts_with('<') =>
        {
            Some(data::xml(text, fields))
        }
        "toml" | "lock" => Some(data::toml(text, fields)),
        "yaml" | "yml" => Some(
            bounded::yaml(text)
                .map(|v| {
                    schema::json(&v, fields);
                    tree(&v, "$", fields, &mut refs)
                })
                .map_err(|_| "Invalid or unsupported YAML"),
        ),
        _ => None,
    };
    if let Some(result) = parsed {
        if let Err(msg) = result {
            field(fields, "Reader", msg)
        }
        if result.is_ok()
            && (matches!(
                ext.as_str(),
                "xaml"
                    | "ui"
                    | "fxml"
                    | "axaml"
                    | "uxml"
                    | "xib"
                    | "storyboard"
                    | "x3d"
                    | "scml"
                    | "mtlx"
            ) || ext == "xml"
                && src
                    .name()
                    .split('/')
                    .any(|p| p == "layout" || p.starts_with("layout-")))
        {
            return diagram::layout(text, fields).unwrap_or_default();
        }
        if matches!(ext.as_str(), "gpx" | "kml") && result.is_ok() {
            return spatial::route(text, fields).unwrap_or_default();
        }
        if ext == "tmx" {
            return drawing::tmx(text, fields).unwrap_or_default();
        }
        return Plot::None;
    }
    if matches!(
        ext.as_str(),
        "json"
            | "arb"
            | "ldtk"
            | "ldtkl"
            | "ipynb"
            | "gltf"
            | "geojson"
            | "tmj"
            | "tsj"
            | "har"
            | "jsonc"
    ) || text.trim_start().starts_with(['{', '['])
    {
        if let Some(value) = bounded::json(text.as_bytes()) {
            if ext == "json" && value["ogmoVersion"].is_string() {
                if let Some(plot) = drawing::ogmo(&value, fields) {
                    return plot;
                }
            }
            if ext == "xcstrings" {
                if locale::xcstrings(&value, fields).is_none() {
                    field(fields, "Preview issue", "Invalid Apple string catalog");
                }
                return Plot::None;
            }
            if matches!(ext.as_str(), "tmj" | "tsj")
                || matches!(value["type"].as_str(), Some("tileset" | "map"))
            {
                engine::tiled(&value, fields);
            }
            if matches!(ext.as_str(), "ldtk" | "ldtkl") {
                let plot = drawing::ldtk(&value, fields);
                tree(&value, "$", fields, &mut refs);
                return plot.unwrap_or_default();
            }
            if ext == "har" {
                return events::har(&value, fields).unwrap_or_default();
            }
            if ext == "json"
                && value["meta"]["image"].is_string()
                && (value["frames"].is_object() || value["frames"].is_array())
            {
                return sprites::atlas(root,src,&value,fields).unwrap_or_else(||{
                    field(fields,"Sprite atlas","Missing or unsupported local image, rotated region, invalid coordinates or frame budget exceeded");
                    Plot::None
                });
            }
            if ext == "arb"
                || (ext == "json"
                    && (src
                        .name()
                        .split('/')
                        .any(|s| matches!(s, "locales" | "i18n" | "translations" | "lang"))
                        || filename.ends_with(".i18n.json")))
            {
                locale::json(&value, fields);
            }
            if ext == "gltf" {
                return model(root, src, &value, None, fields);
            }
            schema::json(&value, fields);
            if ext == "ipynb" {
                document::cell_ids(&value, fields);
            }
            tree(&value, "$", fields, &mut refs);
            if matches!(ext.as_str(), "tmj" | "tsj")
                || matches!(value["type"].as_str(), Some("map" | "tileset"))
            {
                deps(root, src, refs, fields)
            }
            if ext == "ipynb" {
                return document::notebook(&value)
                    .map(Plot::Document)
                    .unwrap_or_default();
            }
            if filename == "package-lock.json" {
                return diagram::packages(&value, fields).unwrap_or_default();
            }
            if ext == "geojson"
                || matches!(
                    value["type"].as_str(),
                    Some(
                        "FeatureCollection"
                            | "Feature"
                            | "LineString"
                            | "Polygon"
                            | "Point"
                            | "MultiPolygon"
                    )
                )
            {
                return drawing::geo(&value, fields).unwrap_or_default();
            }
            if ext == "tmj" || value["type"] == "map" {
                let ids = drawing::tiled(&value, fields);
                return drawing::render_map(root, src, &value, fields)
                    .or(ids)
                    .unwrap_or_default();
            }
            return Plot::None;
        }
    }
    let mut material = String::new();
    let mut materials = BTreeMap::new();
    let mut face_colors = vec![];
    let mut mapping = uv::Mapping::default();
    let mut coords = vec![];
    let mut textures_left = 12;
    let mut vertices = Vec::<[f32; 3]>::new();
    let mut triangles = vec![];
    let mut points = vec![];
    let mut colors = vec![];
    for (i, line) in text.lines().take(60000).enumerate() {
        let line = line.trim();
        if line.len() > 4096 {
            continue;
        }
        let mut words = line.split_whitespace();
        let tag = words.next().unwrap_or("");
        match ext.as_str() {
            "obj" | "mtl" => match tag {
                "v" => {
                    if let Some(v) = xyz(words) {
                        vertices.push(v)
                    }
                }
                "vt" => {
                    let point = (|| {
                        let u = words.next()?.parse::<f32>().ok()?;
                        let v = words.next()?.parse::<f32>().ok()?;
                        (u.abs() <= 1024. && v.abs() <= 1024.).then_some(egui::pos2(u, 1. - v))
                    })();
                    if coords.len() < 1024 {
                        field(fields, &format!("UV {:04}", coords.len()), line)
                    }
                    coords.push(point);
                }
                "f" if triangles.len() < 4000 => {
                    let uv = words
                        .clone()
                        .take_while(|w| !w.starts_with('#'))
                        .take(64)
                        .map(|w| uv::coordinate(w, &coords))
                        .collect::<Vec<_>>();
                    let ids = words
                        .take_while(|w| !w.starts_with('#'))
                        .take(64)
                        .map(|w| {
                            w.split('/')
                                .next()?
                                .parse::<isize>()
                                .ok()
                                .and_then(|i| {
                                    if i < 0 {
                                        vertices.len().checked_add_signed(i)
                                    } else {
                                        (i as usize).checked_sub(1)
                                    }
                                })
                                .and_then(|i| vertices.get(i))
                                .copied()
                        })
                        .collect::<Option<Vec<_>>>();
                    if let Some(ids) = ids {
                        let mat = mapping.material(&material);
                        for (j, edge) in ids.get(1..).unwrap_or_default().windows(2).enumerate() {
                            if triangles.len() >= 4000 {
                                break;
                            }
                            triangles.push([ids[0], edge[0], edge[1]]);
                            mapping
                                .coords
                                .push((|| Some([uv[0]?, uv[j + 1]?, uv[j + 2]?]))());
                            mapping.materials.push(mat);
                            face_colors.push(materials.get(&material).copied())
                        }
                    }
                }
                "mtllib" | "map_Kd" | "map_Ks" | "map_Bump" if refs.len() < 12 => {
                    let path = line[tag.len()..].trim();
                    if tag == "mtllib" && ext == "obj" {
                        if let Some(mtl) = src.related(path) {
                            if let Ok(bytes) = mtl.bytes(root, 2) {
                                if let Ok(text) = std::str::from_utf8(&bytes) {
                                    let mut name = "";
                                    let mut maps = vec![];
                                    for row in
                                        text.lines().take(32000).filter(|row| row.len() < 1024)
                                    {
                                        let row = row.trim();
                                        let mut parts = row.split_whitespace();
                                        let key = parts.next().unwrap_or("");
                                        match key {
                                            "newmtl" => name = row[key.len()..].trim(),
                                            "Kd" if materials.len() < 1024 => {
                                                if let Some(rgb) = xyz(parts) {
                                                    materials.insert(
                                                        name.to_owned(),
                                                        scene::linear(rgb),
                                                    );
                                                    field(
                                                        fields,
                                                        &format!("Diffuse · {name}"),
                                                        &format!("{rgb:?}"),
                                                    )
                                                }
                                            }
                                            "map_Kd" | "map_Ks" | "map_Bump" | "bump"
                                                if textures_left > 0 =>
                                            {
                                                if key == "map_Kd" {
                                                    mapping.texture(
                                                        root,
                                                        &mtl,
                                                        row[key.len()..].trim(),
                                                        name,
                                                        fields,
                                                    );
                                                }
                                                maps.push(row[key.len()..].trim().to_owned());
                                                textures_left -= 1;
                                            }
                                            _ => {}
                                        }
                                    }
                                    deps(root, &mtl, maps, fields)
                                }
                            }
                        }
                    }
                    refs.push(path.to_owned())
                }
                "usemtl" => {
                    material = line[tag.len()..].trim().to_owned();
                    field(fields, &format!("usemtl {i}"), &material)
                }
                "Kd" if colors.len() < 512 => {
                    if let Some(rgb) = xyz(words) {
                        colors.push(scene::linear(rgb));
                    }
                    field(fields, &format!("Kd {i}"), line)
                }
                "newmtl" | "Kd" | "Ka" | "Ks" | "Ns" | "o" | "g" => {
                    field(fields, &format!("{tag} {i}"), line)
                }
                _ => {}
            },
            "xyz" if points.len() < 8192 => {
                if let Some(v) = xyz(line.split_whitespace()) {
                    points.push(v)
                }
            }
            "hex" if colors.len() < 512 => {
                let token = line.trim_start_matches('#');
                if token.len() == 6 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
                    if let Ok(n) = u32::from_str_radix(token, 16) {
                        colors.push(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8));
                        field(fields, &format!("Color {i:03}"), token);
                    }
                }
            }
            "gpl" | "pal" if colors.len() < 512 => {
                let rgb = line
                    .split_whitespace()
                    .take(3)
                    .map(str::parse::<u8>)
                    .collect::<Result<Vec<_>, _>>();
                if let Ok(c) = rgb {
                    if c.len() == 3 {
                        colors.push(Color32::from_rgb(c[0], c[1], c[2]));
                        field(fields, &format!("Color {i}"), line)
                    }
                }
            }
            "properties" | "env" | "ftl" => {
                if let Some((key, v)) = line.split_once('=') {
                    field(fields, &format!("Key · {}", key.trim()), v.trim())
                }
            }
            _ => {}
        }
    }
    deps(root, src, refs, fields);
    if !vertices.is_empty() {
        field(fields, "Vertices", &vertices.len().to_string());
        field(fields, "Displayed triangles", &triangles.len().to_string());
        if !triangles.is_empty() {
            field(fields, "Materials", &materials.len().to_string());
            if mapping.coords.iter().any(Option::is_some) {
                field(fields, "UV coordinates", &coords.len().to_string());
                return Plot::Mapped(triangles, face_colors, mapping);
            }
            return Plot::painted(triangles, face_colors);
        }
        return Plot::Points(vertices);
    }
    if !points.is_empty() {
        return Plot::Points(points);
    }
    if !colors.is_empty() {
        return Plot::Palette(colors);
    }
    Plot::None
}
fn xyz<'a>(mut it: impl Iterator<Item = &'a str>) -> Option<[f32; 3]> {
    Some([
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ])
}
pub(super) fn zip_entries(data: &[u8], fields: &mut Fields) {
    let Some(end) = data.windows(4).rposition(|w| w == b"PK\x05\x06") else {
        return;
    };
    let Some(header) = data.get(end..end + 22) else {
        return;
    };
    let mut pos = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
    let mut largest = (0, String::new());
    let mut expanded = 0u64;
    let mut suspicious = 0;
    if u16::from_le_bytes([header[10], header[11]]) > 4096 {
        field(
            fields,
            "Archive limit",
            "Over 4096 entries · member previews disabled",
        );
    }
    for _ in 0..u16::from_le_bytes([header[10], header[11]]).min(4096) {
        let Some(h) = data.get(pos..pos + 46) else {
            break;
        };
        if !h.starts_with(b"PK\x01\x02") {
            break;
        }
        let len = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]) as usize;
        let Some(name) = data.get(pos + 46..pos + 46 + len(28)) else {
            break;
        };
        let val = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        field(
            fields,
            &format!("Entry · {}", String::from_utf8_lossy(name)),
            &format!(
                "{} B · packed {} B ({:.1}%) · method {} · CRC {:08x}{}",
                val(24),
                val(20),
                100. * val(20) as f64 / val(24).max(1) as f64,
                len(10),
                val(16),
                if len(8) & 1 == 1 { " · encrypted" } else { "" }
            ),
        );
        expanded += u64::from(val(24));
        if val(24) > val(20).saturating_mul(1024).max(65536) || val(24) > 32 * 1024 * 1024 {
            suspicious += 1;
        }
        if val(24) > largest.0 {
            largest = (val(24), String::from_utf8_lossy(name).into_owned())
        }
        pos += 46 + len(28) + len(30) + len(32);
    }
    field(
        fields,
        "Declared bytes · sampled entries",
        &expanded.to_string(),
    );
    if suspicious > 0 {
        field(
            fields,
            "Archive warning",
            &format!("{suspicious} entries exceed size or expansion limits and cannot be opened"),
        );
    }
    if largest.0 > 0 {
        field(fields, "Largest entry", &largest.1)
    }
}

fn silence(samples: &[u8], channels: usize, rate: u32, fields: &mut Fields) {
    field(
        fields,
        "Channel layout",
        match channels {
            1 => "Mono",
            2 => "Stereo",
            _ => "Multichannel",
        },
    );
    let mut start = None;
    let mut end = 0;
    let mut quiet = 0;
    let frames = samples.len() / (channels * 2);
    for (i, frame) in samples.chunks_exact(channels * 2).enumerate() {
        if frame
            .chunks_exact(2)
            .any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 32)
        {
            start.get_or_insert(i);
            end = i + 1;
        } else {
            quiet += 1;
        }
    }
    for (label, n) in [
        ("Leading silence", start.unwrap_or(frames)),
        ("Trailing silence", frames - end),
        ("Quiet frames", quiet),
    ] {
        field(
            fields,
            label,
            &format!("{:.3} s · {n} frames", n as f64 / rate as f64),
        );
    }
    field(
        fields,
        "Silence threshold",
        "All channels at or below 32/32768 (about −60 dBFS) in analyzed audio",
    );
}

#[test]
fn stereo_silence() {
    let mut fields = Fields::new();
    silence(
        &[0, 0, 0, 0, 0, 0, 33, 0, 0, 0, 0, 0, 32, 0, 0, 0],
        2,
        4,
        &mut fields,
    );
    assert_eq!(fields["Channel layout"], "Stereo");
    assert!(fields["Leading silence"].starts_with("0.250 s"));
    assert!(fields["Trailing silence"].starts_with("0.500 s"));
}
fn levels(samples: &[u8], fields: &mut Fields) {
    let mut peak = 0u16;
    let mut sum = 0f64;
    let mut clipped = 0;
    for pair in samples.chunks_exact(2) {
        let n = i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs();
        peak = peak.max(n);
        sum += f64::from(n).powi(2);
        if n >= 32767 {
            clipped += 1;
        }
    }
    let db = |v: f64| {
        if v == 0. {
            "Silence".to_owned()
        } else {
            format!("{:.2} dBFS", 20. * (v / 32768.).log10())
        }
    };
    field(fields, "Peak", &db(f64::from(peak)));
    field(
        fields,
        "RMS",
        &db((sum / ((samples.len() / 2).max(1) as f64)).sqrt()),
    );
    field(fields, "Full-scale samples", &clipped.to_string());
}
#[cfg(feature = "audio-output")]
fn compressed(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    use rodio::Source as _;
    let decoder = rodio::Decoder::try_from(std::io::Cursor::new(data.to_vec())).ok()?;
    let channels = usize::from(decoder.channels().get());
    let rate = decoder.sample_rate().get();
    if channels > 32 {
        return None;
    }
    field(fields, "Sample rate", &format!("{rate} Hz"));
    field(fields, "Channels", &channels.to_string());
    if let Some(duration) = decoder.total_duration() {
        field(fields, "Seconds", &format!("{:.4}", duration.as_secs_f64()));
        if !duration.is_zero() {
            field(
                fields,
                "Estimated encoded bitrate",
                &format!("{:.0} bps", data.len() as f64 * 8. / duration.as_secs_f64()),
            );
        }
    }
    let mut pcm = Vec::new();
    for v in decoder.take(4_194_304) {
        let sample = (v.clamp(-1., 1.) * 32768.) as i16;
        pcm.extend_from_slice(&sample.to_le_bytes());
    }
    if pcm.is_empty() {
        return None;
    }
    field(
        fields,
        "Analyzed prefix",
        &format!(
            "{:.3} s",
            pcm.len() as f64 / (2. * channels as f64 * rate as f64)
        ),
    );
    levels(&pcm, fields);
    loudness(&pcm, channels, rate, fields);
    silence(&pcm, channels, rate, fields);
    let peaks = pcm
        .chunks((pcm.len() / 2).div_ceil(512) * 2)
        .map(|chunk| {
            chunk
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
                .max()
                .unwrap_or(0) as f32
                / 32768.
        })
        .collect();
    Some(Plot::Audio(
        peaks,
        spectrum::analyse(&pcm, channels),
        envelopes(&pcm, channels, rate),
    ))
}
#[test]
fn measured_levels() {
    let mut f = Fields::new();
    levels(&[0, 0, 0, 128], &mut f);
    assert_eq!(f["Peak"], "0.00 dBFS");
    assert_eq!(f["RMS"], "-3.01 dBFS");
    assert_eq!(f["Full-scale samples"], "1");
}

fn envelopes(pcm: &[u8], channels: usize, rate: u32) -> plot::Envelope {
    let frames = pcm.len() / 2 / channels;
    let step = frames.div_ceil(2048).max(1);
    let mut bands = vec![vec![0f32; frames.div_ceil(step)]; channels.min(8) + 1];
    for (i, row) in pcm.chunks_exact(channels * 2).enumerate() {
        for (j, b) in row.chunks_exact(2).enumerate() {
            let y = i16::from_le_bytes([b[0], b[1]]).unsigned_abs() as f32 / 32768.;
            bands[0][i / step] = bands[0][i / step].max(y);
            if j < 8 {
                bands[1 + j][i / step] = bands[1 + j][i / step].max(y)
            }
        }
    }
    plot::Envelope {
        bands,
        seconds: frames as f32 / rate as f32,
    }
}
#[test]
fn channel_envelopes() {
    let e = envelopes(&[0, 128, 0, 0, 0, 0, 0, 64], 2, 2);
    assert_eq!(e.seconds, 1.);
    assert_eq!(e.bands[0], [1., 0.5]);
    assert_eq!(e.bands[1], [1., 0.]);
    assert_eq!(e.bands[2], [0., 0.5]);
}

fn swatches(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let mut rest = data.get(12..)?;
    let count = u32::from_be_bytes(data.get(8..12)?.try_into().ok()?);
    let mut colors = vec![];
    for _ in 0..count.min(1024) {
        let kind = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?);
        let len = u32::from_be_bytes(rest.get(2..6)?.try_into().ok()?) as usize;
        rest = rest.get(6..)?;
        let (part, next) = rest.split_at_checked(len)?;
        rest = next;
        if kind != 1 {
            continue;
        }
        let n = u16::from_be_bytes(part.get(..2)?.try_into().ok()?) as usize;
        let name = String::from_utf16_lossy(
            &part
                .get(2..2 + n * 2)?
                .chunks_exact(2)
                .take(128)
                .map(|p| u16::from_be_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        );
        let desc = part.get(2 + n * 2..)?;
        let value = |idx: usize| {
            Some(
                f32::from_be_bytes(desc.get(4 + idx * 4..8 + idx * 4)?.try_into().ok()?)
                    .clamp(0., 1.),
            )
        };
        let rgb = match desc.get(..4)? {
            b"RGB " => [value(0)?, value(1)?, value(2)?],
            b"Gray" => [value(0)?; 3],
            b"CMYK" => {
                let k = 1. - value(3)?;
                [
                    (1. - value(0)?) * k,
                    (1. - value(1)?) * k,
                    (1. - value(2)?) * k,
                ]
            }
            _ => continue,
        };
        let [r, g, b] = rgb.map(|c| (c * 255.).round() as u8);
        field(
            fields,
            &format!("Swatch {:03}", colors.len()),
            &format!("{} · #{r:02X}{g:02X}{b:02X}", name.trim_end_matches('\0')),
        );
        colors.push(Color32::from_rgb(r, g, b));
    }
    (!colors.is_empty()).then_some(Plot::Palette(colors))
}

// K-weighted 400 ms windows at 100 ms intervals, using 48 kHz coefficients.
// Restrict this estimate to mono/stereo, where channel weights are both 1.
fn loudness(pcm: &[u8], channels: usize, rate: u32, f: &mut Fields) {
    if rate != 48000 || !matches!(channels, 1 | 2) {
        return;
    }
    fn filter(x: f64, state: &mut [f64; 2], b: [f64; 3], a: [f64; 2]) -> f64 {
        let y = b[0] * x + state[0];
        state[0] = b[1] * x - a[0] * y + state[1];
        state[1] = b[2] * x - a[1] * y;
        y
    }
    let mut shelf = [[0.; 2]; 2];
    let mut high = [[0.; 2]; 2];
    let mut energy = Vec::new();
    for block in pcm.chunks_exact(4800 * 2 * channels) {
        let mut sum = 0.;
        for (i, pair) in block.chunks_exact(2).enumerate() {
            let ch = i % channels;
            let raw = f64::from(i16::from_le_bytes([pair[0], pair[1]])) / 32768.;
            let x = filter(
                raw,
                &mut shelf[ch],
                [1.53512485958697, -2.69169618940638, 1.19839281085285],
                [-1.69065929318241, 0.73248077421585],
            );
            let y = filter(
                x,
                &mut high[ch],
                [1., -2., 1.],
                [-1.99004745483398, 0.99007225036621],
            );
            sum += y * y;
        }
        energy.push(sum / 4800.);
    }
    if energy.len() < 4 {
        return;
    }
    let db = |x: f64| -0.691 + 10. * x.log10();
    let gated = |limit: f64| {
        let mut sum = 0.;
        let mut count = 0;
        for frame in energy.windows(4) {
            let mean = frame.iter().sum::<f64>() / 4.;
            if db(mean) > limit {
                sum += mean;
                count += 1;
            }
        }
        (count > 0).then(|| db(sum / f64::from(count)))
    };
    let level = gated(-70.).and_then(|n| gated((n - 10.).max(-70.)));
    field(
        f,
        "Integrated loudness estimate",
        &level
            .map(|v| format!("{v:.2} LUFS"))
            .unwrap_or_else(|| "Below gate".into()),
    );
}
#[test]
fn gated_loudness_tracks_gain_and_ignores_silence() {
    let mut f = Fields::new();
    loudness(&vec![0; 48000], 1, 48000, &mut f);
    assert_eq!(f["Integrated loudness estimate"], "Below gate");
    let level = |n: i16| {
        let samples = (0..48000)
            .flat_map(|i| {
                if i % 48 < 24 {
                    n.to_le_bytes()
                } else {
                    (-n).to_le_bytes()
                }
            })
            .collect::<Vec<_>>();
        let mut f = Fields::new();
        loudness(&samples, 1, 48000, &mut f);
        f["Integrated loudness estimate"]
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!((level(2000) - level(1000) - 6.02).abs() < 0.02);
}
