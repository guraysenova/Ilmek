//! Static viewer registration. Path lookup never opens the checkout.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct Capabilities {
    pub image: bool,
    pub inspect: bool,
    pub thumbnail: bool,
    pub audio: bool,
}

pub(super) fn extension(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(super) fn lookup(path: &str) -> Capabilities {
    let file = path.rsplit(['/', '\\']).next().unwrap_or_default();
    if matches!(
        file.to_ascii_lowercase().as_str(),
        "cargo.lock" | "go.mod" | "requirements.txt" | "yarn.lock" | "poetry.lock"
    ) {
        return Capabilities {
            inspect: true,
            ..Default::default()
        };
    }
    registered(&extension(file))
}

pub(super) fn camera(ext: &str) -> bool {
    matches!(ext, "dng" | "nef" | "arw" | "cr2" | "pef" | "nrw")
}
pub(super) fn registered(ext: &str) -> Capabilities {
    if camera(ext) {
        return Capabilities {
            image: true,
            inspect: true,
            thumbnail: true,
            audio: false,
        };
    }
    #[cfg(target_os = "macos")]
    if matches!(ext, "avif" | "heic" | "heif") {
        return Capabilities {
            image: true,
            inspect: true,
            thumbnail: true,
            audio: false,
        };
    }
    if ext == "laz" {
        return Capabilities {
            inspect: true,
            thumbnail: cfg!(feature = "laz-preview"),
            ..Default::default()
        };
    }
    if let Some(thumbnail) = super::assets::containers::thumbnail(ext) {
        return Capabilities {
            inspect: true,
            thumbnail,
            ..Default::default()
        };
    }
    match ext {
        "amf" | "binvox" | "off" | "coff" | "zip" | "jar" | "apk" | "vsix" | "nupkg" | "pex"
        | "fbx" | "dae" | "usd" | "usda" | "usdz" | "mtl" | "3mf" | "act" | "ase" | "aseprite"
        | "avi" | "drl" | "dxf" | "gbl" | "gbr" | "gco" | "gcode" | "geojson" | "glb" | "gltf"
        | "gpl" | "gpx" | "gtl" | "hex" | "iges" | "igs" | "kicad_pcb" | "kml" | "las" | "ldtk"
        | "ldtkl" | "npy" | "npz" | "obj" | "woff" | "otf" | "pal" | "pcd" | "ply" | "shp"
        | "step" | "stl" | "stp" | "tmj" | "tmx" | "ttc" | "ttf" | "vox" | "xyz" => Capabilities {
            image: false,
            inspect: true,
            thumbnail: true,
            audio: false,
        },
        "xcstrings" | "graphml" | "psv" | "mxl" | "metal" | "comp" | "geom" | "tesc" | "tese"
        | "glslinc" | "hlsli" | "cginc" | "compute" | "fxml" | "axaml" | "uxml" | "xib"
        | "storyboard" | "x3d" | "scml" | "bvh" | "nc" | "cdf" | "abc" | "epub" | "rtf" | "xm"
        | "it" | "s3m" | "mod" | "fnt" | "tsx" | "mtlx" | "strings" | "tex" | "latex" | "adoc"
        | "arb" | "asciidoc" | "ass" | "avsc" | "cer" | "cfg" | "crt" | "csproj" | "css"
        | "csv" | "db" | "der" | "dll" | "docx" | "dot" | "drawio" | "dylib" | "elf"
        | "excalidraw" | "exe" | "frag" | "ftl" | "gdshader" | "glsl" | "gql" | "graphql"
        | "graphqls" | "gv" | "gz" | "har" | "hlsl" | "htm" | "html" | "ini" | "ipynb" | "json"
        | "jsonl" | "kicad_mod" | "kicad_sch" | "kicad_sym" | "log" | "m4v" | "markdown"
        | "mat" | "md" | "mermaid" | "meta" | "mid" | "midi" | "mmd" | "mo" | "mov" | "mp4"
        | "musicxml" | "ndjson" | "nuspec" | "odp" | "ods" | "odt" | "onnx" | "pem"
        | "plantuml" | "po" | "pot" | "pptx" | "prefab" | "properties" | "proto" | "puml"
        | "qml" | "resx" | "safetensors" | "shader" | "so" | "sql" | "sqlite" | "sqlite3"
        | "srt" | "ssa" | "tar" | "tgz" | "toml" | "tres" | "tscn" | "tsj" | "tsv" | "ui"
        | "unity" | "vert" | "vtt" | "wgsl" | "xaml" | "xhtml" | "xlf" | "xliff" | "xlsx"
        | "xml" | "xsd" | "yaml" | "yml" => Capabilities {
            image: false,
            inspect: true,
            thumbnail: matches!(
                ext,
                "docx"
                    | "odt"
                    | "md"
                    | "markdown"
                    | "rtf"
                    | "epub"
                    | "ipynb"
                    | "html"
                    | "htm"
                    | "pptx"
                    | "adoc"
                    | "asciidoc"
            ),
            audio: false,
        },
        "apng" | "gif" => Capabilities {
            image: true,
            inspect: true,
            thumbnail: true,
            audio: false,
        },
        "exr" | "bmp" | "dds" | "hdr" | "icns" | "ico" | "jpeg" | "jpg" | "kra" | "ktx"
        | "ktx2" | "ora" | "pam" | "pbm" | "pdf" | "pgm" | "png" | "pnm" | "ppm" | "psb"
        | "psd" | "qoi" | "svg" | "svgz" | "tga" | "tif" | "tiff" | "webp" => Capabilities {
            image: true,
            inspect: false,
            thumbnail: true,
            audio: false,
        },
        "aac" | "m4a" | "mka" | "mkv" | "webm" | "flac" | "mp3" | "ogg" => Capabilities {
            image: false,
            inspect: true,
            thumbnail: matches!(ext, "mkv" | "webm"),
            audio: true,
        },
        "au" | "snd" | "aif" | "aiff" | "wav" => Capabilities {
            image: false,
            inspect: true,
            thumbnail: true,
            audio: true,
        },
        _ => Capabilities::default(),
    }
}

// Inspect only a fixed prefix and the bounded ZIP directory. Never inflate a
// member, follow a reference or modify the source path during detection.
pub(super) fn detect(path: &str, data: &[u8]) -> String {
    let ext = extension(path);
    let head = &data[..data.len().min(4096)];
    if let Some(kind) = super::assets::containers::detect(head) {
        return kind.into();
    }
    if matches!(ext.as_str(), "blend" | "unitypackage") && head.starts_with(&[31, 139]) {
        return ext;
    }
    if head.starts_with(b"\0\0\x01\xb3") {
        return "m2v".into();
    }
    if head.get(8..12) == Some(b"DUCK") && data.len() >= 4096 {
        return "duckdb".into();
    }
    if head.starts_with(b"LASF") && head.len() >= 227 {
        return if head[104] & 128 != 0 { "laz" } else { "las" }.into();
    }
    if head.starts_with(b"OggS") {
        if let Some(n) = head.get(26) {
            let packet = head.get(27 + usize::from(*n)..).unwrap_or_default();
            if packet.starts_with(b"OpusHead") {
                return "opus".into();
            }
            if packet.starts_with(b"\x80theora") {
                return "ogv".into();
            }
        }
    }
    if head.get(4..8) == Some(b"ftyp") {
        match head.get(8..12) {
            Some(b"avif" | b"avis") => return "avif".into(),
            Some(b"heic" | b"heix") => return "heic".into(),
            Some(b"mif1" | b"msf1") => return "heif".into(),
            _ => (),
        }
    }
    if head.starts_with(b"PK\x03\x04") {
        if let Some(kind) = package(data) {
            return kind.into();
        }
        return match ext.as_str() {
            "fcstd" | "mxl" | "docx" | "pptx" | "xlsx" | "ods" | "odt" | "odp" | "ora" | "kra"
            | "npz" | "3mf" | "jar" | "vsix" | "nupkg" | "apk" | "epub" | "usdz" => ext,
            _ => "zip".into(),
        };
    }
    if head.starts_with(b".snd") {
        return "au".into();
    }
    if head.starts_with(b"FORM") && head.get(8..12) == Some(b"AIFF") {
        return "aiff".into();
    }
    if head.starts_with(b"RIFF") {
        match head.get(8..12) {
            Some(b"WAVE") => return "wav".into(),
            Some(b"AVI ") => return "avi".into(),
            Some(b"WEBP") => return "webp".into(),
            _ => (),
        }
    }
    for (prefix, kind) in [
        (b"%PDF-".as_slice(), "pdf"),
        (b"8BPS", "psd"),
        (b"icns", "icns"),
        (b"\xabKTX 11\xbb\r\n\x1a\n", "ktx"),
        (b"\xabKTX 20\xbb\r\n\x1a\n", "ktx2"),
        (b"glTF\x02\0\0\0", "glb"),
        (b"SQLite format 3\0", "sqlite"),
        (b"\x93NUMPY", "npy"),
        (b"fLaC", "flac"),
        (b"OggS", "ogg"),
        (b"MThd\0\0\0\x06", "mid"),
        (b"wOFF", "woff"),
        (b"CDF\x01", "nc"),
        (b"CDF\x02", "nc"),
        (b"VOX ", "vox"),
    ] {
        if head.starts_with(prefix) {
            return kind.into();
        }
    }
    if camera(&ext) && (head.starts_with(b"II*\0") || head.starts_with(b"MM\0*")) {
        return ext;
    }
    if let Ok(fmt) = image::guess_format(head) {
        if let Some(e) = fmt.extensions_str().iter().find(|e| registered(e).image) {
            return e.to_string();
        }
    }
    if head.len() >= 128
        && head[4..6] == [0xe0, 0xa5]
        && u32::from_le_bytes(head[..4].try_into().unwrap()) as usize == data.len()
    {
        return "aseprite".into();
    }
    if let Ok(text) = std::str::from_utf8(head) {
        let text = text.trim_start_matches('\u{feff}').trim_start();
        let text = if text.starts_with("<?xml") {
            text.split_once("?>").map_or(text, |(_, s)| s.trim_start())
        } else {
            text
        };
        if text
            .strip_prefix("<svg")
            .is_some_and(|s| s.starts_with([' ', '\n', '\r', '\t', '>', '/']))
        {
            return "svg".into();
        }
    }
    ext
}

fn package(data: &[u8]) -> Option<&'static str> {
    let tail = &data[data.len().saturating_sub(65557)..];
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let h = tail.get(end..end + 22)?;
    let count = u16::from_le_bytes([h[10], h[11]]);
    let offset = u32::from_le_bytes(h[16..20].try_into().ok()?) as usize;
    let mut dir = data.get(offset..data.len() - tail.len() + end)?;
    let mut numpy = count > 0 && count <= 512;
    for _ in 0..count.min(512) {
        let h = dir.get(..46)?;
        if !h.starts_with(b"PK\x01\x02") {
            return None;
        }
        let size = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]) as usize;
        let name = dir.get(46..46 + size(28))?;
        dir = dir.get(46 + size(28) + size(30) + size(32)..)?;
        match name {
            b"word/document.xml" => return Some("docx"),
            b"xl/workbook.xml" => return Some("xlsx"),
            b"ppt/presentation.xml" => return Some("pptx"),
            b"3D/3dmodel.model" => return Some("3mf"),
            b"maindoc.xml" => return Some("kra"),
            b"stack.xml" => return Some("ora"),
            _ => numpy &= name.ends_with(b".npy"),
        }
    }
    numpy.then_some("npz")
}

pub(super) fn mime(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" | "apng" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" | "svgz" => "image/svg+xml",
        "pdf" => "application/pdf",
        "au" | "snd" => "audio/basic",
        "aif" | "aiff" => "audio/aiff",
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "aac" => "audio/aac",
        "m4a" => "audio/mp4",
        "exr" => "image/x-exr",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        "json" => "application/json",
        "zip" => "application/zip",
        "csv" => "text/csv",
        "sqlite" | "sqlite3" => "application/vnd.sqlite3",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_and_roles() {
        assert!(lookup("folder.obj/CARGO.LOCK").inspect);
        assert!(!lookup("folder.obj/README").inspect);
        assert!(lookup("models/Ship.Glb").thumbnail);
        assert!(lookup("a.GIF").image && lookup("a.GIF").inspect);
        assert!(lookup("a.WaV").audio);
        assert!(!lookup("a.wav.txt").audio);
    }
    #[test]
    fn header_dispatch() {
        assert_eq!(detect("a.tga", b"\x89PNG\r\n\x1a\n"), "png");
        assert_eq!(detect("x", b"<?xml version='1.0'?>\n<svg/>"), "svg");
        assert_eq!(detect("x", b"<svgscript>"), "");
        assert_eq!(mime(&detect("x.mp3", b"RIFF1234WAVE")), Some("audio/wav"));
        assert_eq!(detect("x.PSD", b"8BP"), "psd");
    }
    #[test]
    fn bounded_directory() {
        let mut v = b"PK\x03\x04PK\x01\x02".to_vec();
        v.resize(50, 0);
        v[4 + 28] = 15;
        v.extend(b"xl/workbook.xml");
        let end = v.len();
        v.extend(b"PK\x05\x06");
        v.resize(end + 22, 0);
        v[end + 10] = 1;
        v[end + 16] = 4;
        assert_eq!(detect("s.bin", &v), "xlsx");
        for n in 4..v.len() {
            assert_eq!(detect("s.bin", &v[..n]), "zip")
        }
        v[end + 16..end + 20].fill(255);
        assert_eq!(detect("s.bin", &v), "zip");
    }
}
