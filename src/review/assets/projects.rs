//! Optional local project readers. Coordinates and saved pixels only.
use super::*;
use formats::field;
use plot::Plot;

pub(super) fn read(data: &[u8], ext: &str, f: &mut Fields) -> Option<Option<Plot>> {
    match ext {
        "pfm" => Some(Some(pfm(data, f)?)),
        "fcstd" => freecad(data, f),
        "3ds" => Some(Some(studio_mesh(data, f)?)),
        "unitypackage" => unity(data, f),
        _ => None,
    }
}

fn size(w: usize, h: usize, f: &mut Fields) -> Option<usize> {
    let n = w.checked_mul(h)?;
    if n == 0 || w.max(h) > 8192 || n > settings::current().frame_limit() / 4 {
        return None;
    }
    field(f, "Dimensions", &format!("{w} × {h}"));
    Some(n)
}

fn image(w: usize, h: usize, sample: impl Fn(usize) -> Color32) -> Plot {
    let mut pixels = egui::ColorImage::new([w, h], Color32::TRANSPARENT);
    for (i, p) in pixels.pixels.iter_mut().enumerate() {
        *p = sample((h - 1 - i / w) * w + i % w);
    }
    Plot::Animation(vec![animation::Frame {
        pixels: std::sync::Arc::new(pixels),
        ms: 0.,
    }])
}

fn pfm(mut data: &[u8], f: &mut Fields) -> Option<Plot> {
    fn line<'a>(data: &mut &'a [u8]) -> Option<&'a str> {
        let n = data.iter().take(128).position(|b| *b == b'\n')?;
        let line = std::str::from_utf8(&data[..n]).ok()?.trim();
        *data = &data[n + 1..];
        Some(line)
    }
    let channels = match line(&mut data)? {
        "PF" => 3,
        "Pf" => 1,
        _ => return None,
    };
    let mut dim = line(&mut data)?.split_ascii_whitespace();
    let w = dim.next()?.parse().ok()?;
    let h = dim.next()?.parse().ok()?;
    if dim.next().is_some() {
        return None;
    }
    let scale: f32 = line(&mut data)?.parse().ok()?;
    if !scale.is_finite() || scale == 0. || data.len() != size(w, h, f)? * channels * 4 {
        return None;
    }
    field(f, "PFM scale", &scale.to_string());
    field(
        f,
        "Display",
        "Linear light clamped to 0–1, converted to sRGB",
    );
    Some(image(w, h, |i| {
        let mut rgb = [0; 3];
        for (c, v) in rgb.iter_mut().enumerate() {
            let p = 4 * (i * channels + c.min(channels - 1));
            let b = data[p..p + 4].try_into().unwrap();
            let x = if scale < 0. {
                f32::from_le_bytes(b)
            } else {
                f32::from_be_bytes(b)
            } * scale.abs();
            if !x.is_finite() {
                return Color32::TRANSPARENT;
            }
            *v = egui::ecolor::gamma_u8_from_linear_f32(x.clamp(0., 1.));
        }
        Color32::from_rgb(rgb[0], rgb[1], rgb[2])
    }))
}

// The primary array alone is displayed. No extension HDUs or compressed tiles.
pub(super) fn fits(d: &[u8], cards: usize, f: &mut Fields) -> Option<Plot> {
    let mut header = BTreeMap::new();
    for card in d.get(..cards.checked_mul(80)?)?.chunks_exact(80) {
        if card[8] != b'=' {
            continue;
        }
        let k = std::str::from_utf8(&card[..8]).ok()?.trim();
        let v = std::str::from_utf8(&card[10..])
            .ok()?
            .split('/')
            .next()?
            .trim();
        if header.insert(k, v).is_some() {
            return None;
        }
    }
    if header.get("SIMPLE") != Some(&"T") || header.get("NAXIS") != Some(&"2") {
        return None;
    }
    let w = header.get("NAXIS1")?.parse().ok()?;
    let h = header.get("NAXIS2")?.parse().ok()?;
    let n = size(w, h, f)?;
    let bits: i32 = header.get("BITPIX")?.parse().ok()?;
    let stride = match bits {
        8 => 1,
        16 => 2,
        32 | -32 => 4,
        -64 => 8,
        _ => return None,
    };
    let bytes = d
        .get((cards * 80).div_ceil(2880) * 2880..)?
        .get(..n * stride)?;
    let scalar = |name: &str, default: f64| -> Option<f64> {
        match header.get(name) {
            None => Some(default),
            Some(v) => v.replace('D', "E").parse().ok(),
        }
    };
    let scale = scalar("BSCALE", 1.)?;
    let zero = scalar("BZERO", 0.)?;
    let blank = scalar("BLANK", f64::NAN)?;
    let value = |i: usize| {
        let b = &bytes[i * stride..(i + 1) * stride];
        let raw = match bits {
            8 => f64::from(b[0]),
            16 => f64::from(i16::from_be_bytes(b.try_into().unwrap())),
            32 => f64::from(i32::from_be_bytes(b.try_into().unwrap())),
            -32 => f64::from(f32::from_be_bytes(b.try_into().unwrap())),
            _ => f64::from_be_bytes(b.try_into().unwrap()),
        };
        if bits > 0 && raw == blank {
            f64::NAN
        } else {
            raw * scale + zero
        }
    };
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for x in (0..n).map(value).filter(|x| x.is_finite()) {
        lo = lo.min(x);
        hi = hi.max(x)
    }
    if !(hi - lo).is_finite() {
        return None;
    }
    field(f, "Primary plane range", &format!("{lo} … {hi}"));
    Some(image(w, h, |i| {
        let x = value(i);
        if !x.is_finite() {
            Color32::TRANSPARENT
        } else if lo == hi {
            Color32::GRAY
        } else {
            Color32::from_gray(((x - lo) / (hi - lo) * 255.).round() as u8)
        }
    }))
}

fn poster(data: &[u8]) -> Option<Plot> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if w.max(h) > 1024 {
        return None;
    }
    let (pixels, _) = images::decode_format(data.to_vec(), false).ok()?;
    Some(Plot::Animation(vec![animation::Frame {
        pixels: std::sync::Arc::new(pixels),
        ms: 0.,
    }]))
}
fn freecad(data: &[u8], f: &mut Fields) -> Option<Option<Plot>> {
    let xml = composite::member(data, b"Document.xml", 4 * 1024 * 1024)?;
    cad_objects(&xml, f)?;
    formats::zip_entries(data, f);
    Some(
        composite::member(data, b"thumbnails/Thumbnail.png", 2 * 1024 * 1024)
            .as_deref()
            .and_then(poster),
    )
}
fn cad_objects(xml: &[u8], f: &mut Fields) -> Option<()> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_reader(xml);
    let mut depth = 0usize;
    let mut count = 0;
    let mut objects = false;
    let mut document = false;
    for _ in 0..100_000 {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                match (depth, e.name().as_ref()) {
                    (0, b"Document") if !document => document = true,
                    (0, _) => return None,
                    (1, b"Objects") => objects = matches!(event, Event::Start(_)),
                    (2, b"Object") if objects => {
                        let mut name = None;
                        let mut kind = None;
                        for a in e.attributes().take(32) {
                            let a = a.ok()?;
                            let value = std::str::from_utf8(&a.value)
                                .ok()?
                                .chars()
                                .take(128)
                                .collect::<String>();
                            match a.key.as_ref() {
                                b"name" => name = Some(value),
                                b"type" => kind = Some(value),
                                _ => (),
                            }
                        }
                        count += 1;
                        if count > 2048 {
                            return None;
                        }
                        field(f, &format!("Object · {}", name?), &kind?);
                    }
                    _ => (),
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                    if depth > 64 {
                        return None;
                    }
                }
            }
            Event::End(_) => {
                depth = depth.checked_sub(1)?;
                if depth < 2 {
                    objects = false
                }
            }
            Event::DocType(_) => return None,
            Event::Eof if depth == 0 && document => {
                field(f, "FreeCAD objects", &count.to_string());
                return Some(());
            }
            Event::Eof => return None,
            _ => (),
        }
    }
    None
}

fn unity(data: &[u8], f: &mut Fields) -> Option<Option<Plot>> {
    let mut bytes = Vec::new();
    let cap = (settings::current().input_limit() * 1024 * 1024).min(16 * 1024 * 1024);
    flate2::read::GzDecoder::new(data)
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > cap {
        return None;
    }
    let mut names = BTreeMap::new();
    let mut previews = BTreeMap::new();
    package::visit_tar(&bytes, f, |name, body| {
        let Some((guid, member)) = name.trim_start_matches("./").split_once('/') else {
            return Some(());
        };
        if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(());
        }
        match member {
            "pathname" if body.len() <= 200 => {
                let path = std::str::from_utf8(body)
                    .ok()?
                    .trim_end_matches(['\r', '\n']);
                if !archive::safe(path) || path.chars().any(char::is_control) {
                    return Some(());
                }
                if names.insert(guid.to_owned(), path.to_owned()).is_some() {
                    return None;
                }
            }
            "preview.png" if body.len() <= 2 * 1024 * 1024 && previews.len() < 16 => {
                previews.insert(guid.to_owned(), body);
            }
            _ => (),
        }
        Some(())
    })?;
    if names.is_empty() {
        return None;
    }
    field(f, "Unity assets", &names.len().to_string());
    for (guid, path) in &names {
        field(f, &format!("Asset · {guid}"), path)
    }
    let saved = names
        .keys()
        .find_map(|guid| previews.get(guid).map(|b| (guid, b)));
    Some(saved.and_then(|(guid, b)| {
        let plot = poster(b)?;
        field(f, "Saved preview", &names[guid]);
        Some(plot)
    }))
}

// Traverse only MAIN3DS → EDIT3DS → EDIT_OBJECT → OBJ_TRIMESH.
// Unknown chunks and animation tracks are skipped as opaque bytes.
fn studio_mesh(data: &[u8], f: &mut Fields) -> Option<Plot> {
    fn word(b: &[u8]) -> Option<usize> {
        Some(u16::from_le_bytes(b.get(..2)?.try_into().ok()?) as usize)
    }
    fn chunks<'a>(mut b: &'a [u8], budget: &mut usize) -> Option<Vec<(usize, &'a [u8])>> {
        let mut out = vec![];
        while !b.is_empty() {
            *budget = budget.checked_sub(1)?;
            let n = u32::from_le_bytes(b.get(2..6)?.try_into().ok()?) as usize;
            out.push((word(b)?, b.get(6..n)?));
            b = b.get(n..)?;
        }
        Some(out)
    }
    let mut budget = 16384;
    let mut faces = vec![];
    let mut objects = 0;
    let main = chunks(data, &mut budget)?;
    let [(0x4d4d, root)] = main.as_slice() else {
        return None;
    };
    for (kind, editor) in chunks(root, &mut budget)? {
        if kind != 0x3d3d {
            continue;
        }
        for (kind, obj) in chunks(editor, &mut budget)? {
            if kind != 0x4000 {
                continue;
            }
            let n = obj.iter().take(256).position(|b| *b == 0)?;
            objects += 1;
            if objects > 1024 {
                return None;
            }
            field(
                f,
                &format!("Object {objects:04}"),
                &String::from_utf8_lossy(&obj[..n]),
            );
            for (kind, mesh) in chunks(&obj[n + 1..], &mut budget)? {
                if kind != 0x4100 {
                    continue;
                }
                let parts = chunks(mesh, &mut budget)?;
                let Some((_, v)) = parts.iter().find(|p| p.0 == 0x4110) else {
                    continue;
                };
                let Some((_, t)) = parts.iter().find(|p| p.0 == 0x4120) else {
                    continue;
                };
                let len = word(v)?;
                let count = word(t)?;
                if v.len() != 2 + len * 12 || count + faces.len() > 100_000 {
                    return None;
                }
                let mut points = Vec::with_capacity(len);
                for bytes in v[2..].chunks_exact(12) {
                    let mut xyz = [0.; 3];
                    for (x, b) in xyz.iter_mut().zip(bytes.chunks_exact(4)) {
                        *x = f32::from_le_bytes(b.try_into().ok()?);
                        if !x.is_finite() || x.abs() > 1e9 {
                            return None;
                        }
                    }
                    points.push(xyz)
                }
                for face in t.get(2..2 + count * 8)?.chunks_exact(8) {
                    faces.push([
                        *points.get(word(face)?)?,
                        *points.get(word(&face[2..])?)?,
                        *points.get(word(&face[4..])?)?,
                    ]);
                }
            }
        }
    }
    field(
        f,
        "3DS geometry",
        "Stored triangles without keyframes or material mapping",
    );
    field(f, "Triangle count", &faces.len().to_string());
    (!faces.is_empty()).then_some(Plot::Mesh(faces))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floating_pixels_are_bottom_up_and_bounded() {
        for scale in [-1f32, 1.] {
            let mut data = format!("Pf\n1 2\n{scale}\n").into_bytes();
            for v in [1f32, 0.] {
                data.extend(if scale < 0. {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                })
            }
            let Plot::Animation(frames) = pfm(&data, &mut Fields::new()).unwrap() else {
                panic!()
            };
            assert_eq!(frames[0].pixels.pixels, [Color32::BLACK, Color32::WHITE]);
            data.pop();
            assert!(pfm(&data, &mut Fields::new()).is_none());
        }
        assert!(pfm(b"PF\n18446744073709551615 2\n-1\n", &mut Fields::new()).is_none());
    }
    #[test]
    fn signed_primary_plane_uses_scale_blank_and_padding() {
        let mut d = Vec::new();
        for (key, value) in [
            ("SIMPLE", "T"),
            ("NAXIS", "2"),
            ("NAXIS1", "3"),
            ("NAXIS2", "1"),
            ("BITPIX", "16"),
            ("BSCALE", "2"),
            ("BZERO", "1"),
            ("BLANK", "-1"),
        ] {
            d.extend(format!("{key:<8}= {value:<70}").bytes())
        }
        d.extend(format!("{:<80}", "END").bytes());
        d.resize(2880, b' ');
        for v in [-2i16, -1, 5] {
            d.extend(v.to_be_bytes())
        }
        let mut fields = Fields::new();
        let Plot::Animation(frames) = containers::inspect(&d, "fits", &mut fields) else {
            panic!()
        };
        assert_eq!(
            frames[0].pixels.pixels,
            [Color32::BLACK, Color32::TRANSPARENT, Color32::WHITE]
        );
        assert_eq!(fields["Primary plane range"], "-3 … 11");
        d.pop();
        assert!(fits(&d, 9, &mut fields).is_none());
    }
    #[test]
    fn cad_ignores_executable_properties() {
        let mut f = Fields::new();
        cad_objects(br#"<Document><Objects><Object name="Box" type="Part::Box"/></Objects><ObjectData><Object name="Box"/></ObjectData></Document>"#,&mut f).unwrap();
        assert_eq!(f["Object · Box"], "Part::Box");
        assert!(cad_objects(b"<!DOCTYPE Document><Document/>", &mut f).is_none());
        assert!(cad_objects(b"<Document>", &mut f).is_none());
    }
    #[test]
    fn bounded_triangles() {
        fn chunk(id: u16, data: Vec<u8>) -> Vec<u8> {
            let mut b = id.to_le_bytes().to_vec();
            b.extend(((data.len() + 6) as u32).to_le_bytes());
            b.extend(data);
            b
        }
        let scene = |index| {
            let mut v = vec![3, 0];
            for n in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
                v.extend(n.to_le_bytes())
            }
            let mesh = chunk(
                0x4100,
                [
                    chunk(0x4110, v),
                    chunk(0x4120, vec![1, 0, 0, 0, 1, 0, index, 0, 0, 0]),
                ]
                .concat(),
            );
            chunk(
                0x4d4d,
                chunk(0x3d3d, chunk(0x4000, [b"face\0".to_vec(), mesh].concat())),
            )
        };
        assert!(
            matches!(studio_mesh(&scene(2),&mut Fields::new()),Some(Plot::Mesh(v)) if v.len()==1)
        );
        assert!(studio_mesh(&scene(3), &mut Fields::new()).is_none());
        assert!(studio_mesh(b"MM\0\0\0\0", &mut Fields::new()).is_none());
    }
    #[test]
    fn package_paths_never_escape() {
        use std::io::Write;
        let packed = |path: &str| {
            let mut b = vec![0; 1536];
            let name = format!("{}/pathname", "a".repeat(32));
            b[..name.len()].copy_from_slice(name.as_bytes());
            b[124..136].copy_from_slice(format!("{:011o}\0", path.len()).as_bytes());
            let sum = b.iter().map(|v| *v as usize).sum::<usize>() + 256;
            b[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            b[512..512 + path.len()].copy_from_slice(path.as_bytes());
            let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
            gz.write_all(&b).unwrap();
            gz.finish().unwrap()
        };
        let mut f = Fields::new();
        assert!(unity(&packed("Assets/stone.mat"), &mut f).is_some());
        assert_eq!(f["Unity assets"], "1");
        assert!(unity(&packed("../secret"), &mut f).is_none());
    }
}
