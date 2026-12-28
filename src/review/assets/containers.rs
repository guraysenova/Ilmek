//! Bounded directory and header readers. Never instantiate a runtime from a file.
use super::*;
use formats::field;
use plot::Plot;

// One registration covers filename dispatch, required magic and gallery availability.
// Complex container sniffing stays in registry::detect and never opens a path.
struct Format {
    extensions: &'static [&'static str],
    magic: &'static [u8],
    thumbnail: bool,
}
const fn format(
    extensions: &'static [&'static str],
    magic: &'static [u8],
    thumbnail: bool,
) -> Format {
    Format {
        extensions,
        magic,
        thumbnail,
    }
}
const FORMATS: &[Format] = &[
    format(&["blend"], b"BLENDER", true),
    format(&["pdn"], b"PDN3", true),
    format(&["usdc"], b"PXR-USDC", true),
    format(&["woff2"], b"wOF2", true),
    format(&["7z"], b"7z\xbc\xaf\x27\x1c", false),
    format(&["gguf"], b"GGUF", false),
    format(&["parquet"], b"PAR1", false),
    format(&["h5", "hdf5", "hdf"], b"\x89HDF\r\n\x1a\n", false),
    format(&["xcf"], b"gimp xcf ", true),
    format(&["uasset", "umap"], b"\xc1\x83\x2a\x9e", false),
    format(&["fsb"], b"FSB5", true),
    format(&["ar", "deb", "a"], b"!<arch>\n", false),
    format(&["sbs", "sbsar"], b"", false),
    format(&["duckdb", "dbf"], b"", false),
    format(
        &["fit", "fits", "fcstd", "pfm", "3ds", "unitypackage"],
        b"",
        cfg!(feature = "studio-preview"),
    ),
    format(&["avif", "heic", "heif"], b"", cfg!(target_os = "macos")),
    format(&["opus"], b"", cfg!(feature = "audio-output")),
    format(
        &["m2v", "mpeg", "mpg", "ogv"],
        b"",
        cfg!(feature = "video-preview"),
    ),
];
fn lookup(ext: &str) -> Option<&'static Format> {
    FORMATS.iter().find(|f| f.extensions.contains(&ext))
}
pub(in crate::review) fn thumbnail(ext: &str) -> Option<bool> {
    Some(lookup(ext)?.thumbnail)
}
pub(in crate::review) fn detect(head: &[u8]) -> Option<&'static str> {
    FORMATS
        .iter()
        .find(|f| !f.magic.is_empty() && head.starts_with(f.magic))
        .map(|f| f.extensions[0])
}
pub(super) fn supports(ext: &str) -> bool {
    lookup(ext).is_some()
}
pub(super) fn inspect(bytes: &[u8], ext: &str, f: &mut Fields) -> Plot {
    match read(bytes, ext, f) {
        Some(Some(plot)) => plot,
        Some(None) => {
            if matches!(ext, "m2v" | "mpeg" | "mpg" | "ogv") {
                field(
                    f,
                    "Video playback",
                    if cfg!(feature = "video-preview") {
                        "Unsupported stream or video preview limit exceeded"
                    } else {
                        "Requires a build with video-preview"
                    },
                );
            }
            field(
                f,
                "Preview support",
                "Container metadata only. Use Hex to inspect the stored bytes.",
            );
            Plot::None
        }
        None => {
            field(f,"Preview issue","Invalid header, unsupported version or directory outside preview limits. Inspect Hex for the original bytes.");
            Plot::None
        }
    }
}
fn read(d: &[u8], ext: &str, f: &mut Fields) -> Option<Option<Plot>> {
    let le = |p: usize| Some(u32::from_le_bytes(d.get(p..)?.get(..4)?.try_into().ok()?));
    let wide = |p: usize| Some(u64::from_le_bytes(d.get(p..)?.get(..8)?.try_into().ok()?));
    let be = |p: usize| Some(u32::from_be_bytes(d.get(p..)?.get(..4)?.try_into().ok()?));
    let word = |p: usize| Some(u16::from_be_bytes(d.get(p..)?.get(..2)?.try_into().ok()?));
    let block = |p: u64, n: u64| {
        d.get(usize::try_from(p).ok()?..)?
            .get(..usize::try_from(n).ok()?)
    };
    if ext == "blend" && d.starts_with(&[31, 139]) {
        use std::io::Read;
        let mut inflated = Vec::new();
        let cap = settings::current().input_limit() * 1024 * 1024;
        flate2::read::GzDecoder::new(d)
            .take(cap + 1)
            .read_to_end(&mut inflated)
            .ok()?;
        if inflated.len() as u64 > cap || !inflated.starts_with(b"BLENDER") {
            return None;
        }
        field(f, "Compression", "gzip");
        return read(&inflated, ext, f);
    }
    if !d.starts_with(lookup(ext)?.magic) {
        return None;
    }
    match ext {
        "fcstd" | "pfm" | "3ds" | "unitypackage" => {
            #[cfg(feature = "studio-preview")]
            return projects::read(d, ext, f);
            #[cfg(not(feature = "studio-preview"))]
            field(f, "Optional viewer", "Requires a build with studio-preview");
        }
        "sbs" => return Some(Some(material::substance(d, f)?)),
        "sbsar" => {
            if f.contains_key("Material source") {
                return Some(Some(Plot::None));
            }
            field(f,"Preview issue","Compiled Substance material. Open the .sbs authoring file for graph inspection or place <name>_BaseColor.png beside the archive to preview exported maps.");
            return Some(Some(Plot::None));
        }
        "pdn" => return Some(Some(artwork::paint_net(d, f)?)),
        "blend" => {
            let ptr = match d.get(7)? {
                b'_' => 4,
                b'-' => 8,
                _ => return None,
            };
            let big = match d.get(8)? {
                b'v' => false,
                b'V' => true,
                _ => return None,
            };
            let version = std::str::from_utf8(d.get(9..12)?).ok()?;
            if !version.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            field(f, "Blender version", version);
            field(f, "Pointer bits", &(ptr * 8).to_string());
            let mut p = 12;
            let mut counts = BTreeMap::new();
            let mut preview = None;
            let mut ended = false;
            let mut dna = None;
            let mut blocks = Vec::new();
            for _ in 0..16384 {
                let header = d.get(p..)?.get(..16 + ptr)?;
                let code = std::str::from_utf8(&header[..4])
                    .ok()?
                    .trim_end_matches('\0');
                let size = if big { be(p + 4)? } else { le(p + 4)? } as usize;
                let number = |offset| if big { be(offset) } else { le(offset) };
                let ty = number(p + 8 + ptr)? as usize;
                let count = number(p + 12 + ptr)? as usize;
                p += header.len();
                let body = d.get(p..)?.get(..size)?;
                if code == "DNA1" {
                    dna = Some(body)
                }
                if code == "DATA" {
                    blocks.push((ty, count, body))
                }
                if code == "ENDB" {
                    ended = true;
                    break;
                }
                *counts.entry(code).or_insert(0usize) += 1;
                if preview.is_none() && code == "TEST" && size >= 8 {
                    let w = if big { be(p)? } else { le(p)? } as usize;
                    let h = if big { be(p + 4)? } else { le(p + 4)? } as usize;
                    if w.min(h) > 0 && w.max(h) <= 1024 && size == 8 + w * h * 4 {
                        let pixels = body[8..]
                            .chunks_exact(w * 4)
                            .rev()
                            .flatten()
                            .copied()
                            .collect::<Vec<_>>();
                        let frame = animation::Frame {
                            pixels: std::sync::Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                                [w, h],
                                &pixels,
                            )),
                            ms: 100.,
                        };
                        field(f, "Blender preview", "Saved thumbnail only");
                        preview = Some(Plot::Animation(vec![frame]));
                    }
                }
                p += size;
            }
            if !ended {
                field(
                    f,
                    "Preview issue",
                    "Block count exceeds the inspection limit",
                );
            }
            for (code, n) in counts {
                field(f, &format!("Blender blocks · {code}"), &n.to_string());
            }
            if let Some(points) = dna.and_then(|d| blend::vertices(d, big, &blocks)) {
                field(
                    f,
                    "Blender preview",
                    &format!("{} legacy MVert points · local coordinates", points.len()),
                );
                return Some(Some(Plot::Points(points)));
            }
            return Some(preview);
        }
        "usdc" => {
            let version = d.get(8..11)?;
            field(
                f,
                "USD crate version",
                &format!("{}.{}.{}", version[0], version[1], version[2]),
            );
            let pos = usize::try_from(wide(16)?).ok()?;
            let n = wide(pos)?;
            if n > 64 {
                return None;
            }
            let mut sections = BTreeMap::new();
            for i in 0..n as usize {
                let p = pos + 8 + i * 32;
                let name = std::str::from_utf8(d.get(p..)?.get(..16)?)
                    .ok()?
                    .trim_end_matches('\0');
                let data = block(wide(p + 16)?, wide(p + 24)?)?;
                if sections.insert(name, data).is_some() {
                    return None;
                }
                field(
                    f,
                    &format!("Section · {name}"),
                    &format!("{} bytes", data.len()),
                );
            }
            if version[0] == 0 && (7..=14).contains(&version[1]) {
                if let Some(points) = usdc::positions(d, &sections, f) {
                    return Some(Some(Plot::Points(points)));
                }
            }
        }
        "woff2" => {
            if be(8)? as usize != d.len()
                || d.len() < 48
                || word(12)? == 0
                || be(20)? as usize > d.len() - 48
            {
                return None;
            }
            field(f, "Font tables", &word(12)?.to_string());
            field(f, "Original SFNT bytes", &be(16)?.to_string());
            field(f, "Compressed bytes", &be(20)?.to_string());
            field(f, "Font revision", &format!("{}.{}", word(24)?, word(26)?));
            if let Some(font) = typeface::unpack(d) {
                if let Ok(face) = ttf_parser::Face::parse(&font, 0) {
                    field(f, "Glyphs", &face.number_of_glyphs().to_string());
                    field(f, "Units per em", &face.units_per_em().to_string());
                    return Some(Some(drawing::font(&face, f)));
                }
            }
            field(
                f,
                "Font limitation",
                "Requires untransformed WOFF2 tables up to 16 MiB",
            );
        }
        "7z" => {
            let header = block(32u64.checked_add(wide(12)?)?, wide(20)?)?;
            field(f, "7-Zip version", &format!("{}.{}", d[6], d[7]));
            field(
                f,
                "Next header",
                &format!(
                    "{} bytes · {}",
                    header.len(),
                    match header.first() {
                        Some(1) => "plain",
                        Some(23) => "encoded",
                        _ => "unknown",
                    }
                ),
            );
            field(f, "Next header CRC (declared)", &format!("{:08X}", le(28)?));
            if let Some(entries) = seven::entries(d) {
                for (name, bytes) in entries {
                    field(
                        f,
                        &format!("Entry · {name}"),
                        &format!("{} B · stored · {:x}", bytes.len(), Sha256::digest(bytes)),
                    );
                }
                field(f, "Preview support", "7-Zip independent uncompressed files");
                return Some(Some(Plot::None));
            }
        }
        "gguf" => {
            let version = le(4)?;
            if !matches!(version, 2 | 3) {
                return None;
            }
            field(f, "GGUF version", &version.to_string());
            field(f, "Tensors", &wide(8)?.to_string());
            field(f, "Metadata pairs", &wide(16)?.to_string());
        }
        "parquet" => {
            if d.len() < 12 || !d.ends_with(b"PAR1") {
                return None;
            }
            let n = le(d.len() - 8)? as usize;
            if n == 0 || n > d.len() - 12 {
                return None;
            }
            field(f, "Parquet footer bytes", &n.to_string());
            field(f, "Encoded body bytes", &(d.len() - 12 - n).to_string());
            field(
                f,
                "Footer SHA-256",
                &format!("{:x}", Sha256::digest(&d[d.len() - 8 - n..d.len() - 8])),
            );
            let end = d.len() - 8;
            return Some(parquet::preview(&d[..end - n], &d[end - n..end], f));
        }
        "hdf5" | "hdf" | "h5" => {
            if !d.starts_with(b"\x89HDF\r\n\x1a\n") {
                return None;
            }
            let v = *d.get(8)?;
            let p = match v {
                0 | 1 => 13,
                2 | 3 => 9,
                _ => return None,
            };
            field(f, "HDF5 superblock version", &v.to_string());
            field(f, "Offset bytes", &d.get(p)?.to_string());
            field(f, "Length bytes", &d.get(p + 1)?.to_string());
            return Some(hdf::datasets(d, f));
        }
        "duckdb" => {
            if d.get(8..12)? != b"DUCK" {
                return None;
            }
            let plot = duckdb::storage(d, f);
            if !f.contains_key("DuckDB preview") {
                return None;
            }
            return Some(plot);
        }
        "xcf" => {
            let v = std::str::from_utf8(d.get(9..13)?).ok()?;
            if d.get(13) != Some(&0) || !(v == "file" || v.starts_with('v')) {
                return None;
            }
            field(f, "XCF version", v);
            field(f, "Canvas", &format!("{} × {}", be(14)?, be(18)?));
            field(
                f,
                "Color model",
                match be(22)? {
                    0 => "RGB",
                    1 => "Grayscale",
                    2 => "Indexed",
                    _ => return None,
                },
            );
            if let Some(frames) = xcf::render(d, f, None) {
                return Some(Some(Plot::Animation(frames)));
            }
        }
        "uasset" | "umap" => {
            if le(0)? != 0x9e2a83c1 {
                return None;
            }
            let v = le(4)? as i32;
            field(f, "Unreal legacy version", &v.to_string());
            if (-8..=-4).contains(&v) {
                field(f, "UE4 package version", &le(12)?.to_string());
                if v == -8 {
                    field(f, "UE5 package version", &le(16)?.to_string());
                }
            }
        }
        "fsb" => {
            field(f, "FMOD bank version", &le(4)?.to_string());
            field(f, "Samples", &le(8)?.to_string());
            field(f, "Audio bytes", &le(20)?.to_string());
            field(f, "Codec ID", &le(24)?.to_string());
            if let Some(wav) = aiff::bank(d) {
                field(f, "Container", "FSB5 · single PCM16 sample");
                return Some(formats::wav(&wav, f));
            }
        }
        "ar" | "deb" | "a" => {
            let mut rest = d.strip_prefix(b"!<arch>\n")?;
            if rest.is_empty() {
                return None;
            }
            for i in 0..512 {
                if rest.is_empty() {
                    break;
                }
                let h = rest.get(..60)?;
                if &h[58..] != b"`\n" {
                    return None;
                }
                let name = std::str::from_utf8(&h[..16]).ok()?.trim();
                let n = std::str::from_utf8(&h[48..58])
                    .ok()?
                    .trim()
                    .parse::<usize>()
                    .ok()?;
                let payload = rest.get(60..)?.get(..n)?;
                field(
                    f,
                    &format!("Member {i:03} · {name}"),
                    &format!("{} B · {:x}", n, Sha256::digest(payload)),
                );
                rest = rest.get(60 + n + n % 2..)?;
            }
        }
        "fits" | "fit" => {
            if !d.starts_with(b"SIMPLE  =") {
                return None;
            }
            for (i, card) in d.chunks_exact(80).take(2048).enumerate() {
                let name = std::str::from_utf8(&card[..8]).ok()?.trim();
                if name == "END" {
                    #[cfg(feature = "studio-preview")]
                    return Some(projects::fits(d, i + 1, f));
                    #[cfg(not(feature = "studio-preview"))]
                    {
                        field(f, "Image plane", "Requires a build with studio-preview");
                        return Some(None);
                    }
                }
                let value = std::str::from_utf8(&card[8..]).ok()?.trim();
                field(f, &format!("FITS {i:04} · {name}"), value);
            }
            return None;
        }
        "avif" | "heif" | "heic" => {
            if d.get(4..8)? != b"ftyp" {
                return None;
            }
            let len = be(0)? as usize;
            let brands = d
                .get(16..len)?
                .chunks_exact(4)
                .take(32)
                .map(|b| String::from_utf8_lossy(b))
                .collect::<Vec<_>>()
                .join(", ");
            field(f, "Primary brand", std::str::from_utf8(d.get(8..12)?).ok()?);
            field(f, "Compatible brands", &brands);
        }
        "mpeg" | "mpg" | "m2v" => {
            let p = d.windows(4).position(|v| v == b"\0\0\x01\xb3")?;
            let dims = be(p + 4)?;
            field(
                f,
                "MPEG sequence",
                &format!("{} × {}", dims >> 20, (dims >> 8) & 4095),
            );
            field(f, "Frame rate code", &(dims & 15).to_string());
            #[cfg(feature = "video-preview")]
            return Some(video::decode(&d[p..], false, f));
        }
        "opus" | "ogv" => {
            if !d.starts_with(b"OggS") {
                return None;
            }
            let p = 27 + usize::from(*d.get(26)?);
            if d.get(p..)?.starts_with(b"OpusHead") {
                field(f, "Codec", "Opus");
                field(f, "Channels", &d.get(p + 9)?.to_string());
                field(f, "Original sample rate", &le(p + 12)?.to_string());
            } else if d.get(p..)?.starts_with(b"\x80theora") {
                field(f, "Codec", "Theora");
                field(
                    f,
                    "Picture",
                    &format!("{} × {}", be(p + 14)? >> 8, be(p + 17)? >> 8),
                );
                #[cfg(feature = "video-preview")]
                return Some(video::decode(d, true, f));
            } else {
                return None;
            }
        }
        "dbf" => return Some(Some(dbf(d, f)?)),
        _ => return None,
    }
    Some(None)
}
fn dbf(d: &[u8], f: &mut Fields) -> Option<Plot> {
    let n = u32::from_le_bytes(d.get(4..8)?.try_into().ok()?) as usize;
    let header = u16::from_le_bytes(d.get(8..10)?.try_into().ok()?) as usize;
    let stride = u16::from_le_bytes(d.get(10..12)?.try_into().ok()?) as usize;
    let descriptors = d.get(32..header)?.strip_suffix(&[13])?;
    if descriptors.is_empty()
        || descriptors.len() % 32 != 0
        || descriptors.len() > 128 * 32
        || stride == 0
    {
        return None;
    }
    let mut headers = csv::StringRecord::new();
    let mut widths = vec![];
    for col in descriptors.chunks_exact(32) {
        headers.push_field(std::str::from_utf8(&col[..11]).ok()?.trim_end_matches('\0'));
        widths.push(usize::from(col[16]));
    }
    if 1 + widths.iter().sum::<usize>() != stride {
        return None;
    }
    let mut rows = vec![];
    for record in d.get(header..)?.chunks_exact(stride).take(n.min(100)) {
        if record[0] == b'*' {
            continue;
        }
        let mut row = csv::StringRecord::new();
        let mut pos = 1;
        for &width in &widths {
            row.push_field(String::from_utf8_lossy(&record[pos..pos + width]).trim());
            pos += width;
        }
        rows.push(row);
    }
    field(f, "Declared records", &n.to_string());
    Some(Plot::Table(grid::Table {
        headers,
        rows,
        keyed: false,
    }))
}

#[test]
fn checked_directories_and_truncated_signatures() {
    let mut names = BTreeSet::new();
    for format in FORMATS {
        for ext in format.extensions {
            assert!(names.insert(ext), "duplicate extension {ext}");
            assert_eq!(registry::registered(ext).thumbnail, format.thumbnail);
        }
        let magic = format.magic;
        if magic.is_empty() {
            continue;
        }
        let kind = format.extensions[0];
        assert_eq!(registry::detect("no.extension", magic), kind);
        assert!(registry::registered(kind).inspect);
        let mut f = Fields::new();
        inspect(magic, kind, &mut f);
        assert!(f.contains_key("Preview issue"));
    }
    let mut malicious = b"7z\xbc\xaf\x27\x1c".to_vec();
    malicious.resize(32, 255);
    assert!(read(&malicious, "7z", &mut Fields::new()).is_none());
    let mut f = Fields::new();
    read(b"PAR1bodyabc\x03\0\0\0PAR1", "parquet", &mut f).unwrap();
    assert_eq!(f["Encoded body bytes"], "4");
}
#[test]
fn dbf_skips_deleted_records() {
    let mut bytes = vec![0; 65];
    bytes[4] = 2;
    bytes[8] = 65;
    bytes[10] = 4;
    bytes[32] = b'X';
    bytes[48] = 3;
    bytes[64] = 13;
    bytes.extend(b"*old new");
    let Plot::Table(t) = dbf(&bytes, &mut Fields::new()).unwrap() else {
        panic!()
    };
    assert_eq!(t.rows.len(), 1);
    assert_eq!(&t.rows[0][0], "new");
}

#[test]
fn gzip_blender_directory_survives_thumbnail() {
    use std::io::Write;
    let mut data = b"BLENDER-v300".to_vec();
    for (id, body) in [
        (b"TEST", b"\x01\0\0\0\x01\0\0\0\x01\x02\x03\xff".as_slice()),
        (b"ME\0\0", &[]),
        (b"ENDB", &[]),
    ] {
        data.extend(id);
        data.extend((body.len() as u32).to_le_bytes());
        data.extend([0; 16]);
        data.extend(body);
    }
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(&data).unwrap();
    let packed = enc.finish().unwrap();
    assert_eq!(registry::detect("scene.blend", &packed), "blend");
    let mut f = Fields::default();
    assert!(matches!(
        inspect(&packed, "blend", &mut f),
        Plot::Animation(_)
    ));
    assert_eq!(f["Blender blocks · ME"], "1");
    assert!(read(&packed[..packed.len() - 5], "blend", &mut f).is_none());
}

#[test]
#[cfg(not(feature = "studio-preview"))]
fn optional_project_viewers_remain_discoverable() {
    for ext in ["pfm", "3ds", "fcstd", "unitypackage"] {
        let mut f = Fields::new();
        inspect(&[], ext, &mut f);
        assert!(f["Optional viewer"].contains("studio-preview"));
        assert_eq!(thumbnail(ext), Some(false));
    }
}
