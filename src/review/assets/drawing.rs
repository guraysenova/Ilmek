use super::*;
use formats::field;
use plot::Plot;
use resvg::tiny_skia as sk;
use serde_json::Value;
use std::sync::Arc;
fn raster(p: sk::Pixmap) -> Plot {
    Plot::Animation(vec![animation::Frame {
        pixels: Arc::new(egui::ColorImage::from_rgba_premultiplied(
            [p.width() as usize, p.height() as usize],
            p.data(),
        )),
        ms: 0.,
    }])
}
struct Outline(sk::PathBuilder, usize, bool);
impl Outline {
    fn new(limit: usize) -> Self {
        Self(sk::PathBuilder::new(), limit, false)
    }
    fn accept(&mut self, v: &[f32]) -> bool {
        if self.2 || self.1 == 0 || v.iter().any(|n| !n.is_finite() || n.abs() > 1_000_000.) {
            self.2 = true;
            return false;
        }
        self.1 -= 1;
        true
    }
}
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.accept(&[x, y]) {
            self.0.move_to(x, y)
        }
    }
    fn line_to(&mut self, x: f32, y: f32) {
        if self.accept(&[x, y]) {
            self.0.line_to(x, y)
        }
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if self.accept(&[x1, y1, x, y]) {
            self.0.quad_to(x1, y1, x, y)
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if self.accept(&[x1, y1, x2, y2, x, y]) {
            self.0.cubic_to(x1, y1, x2, y2, x, y)
        }
    }
    fn close(&mut self) {
        if self.accept(&[]) {
            self.0.close()
        }
    }
}

// Account for repeated children on every expansion, even when an outline
// emits no vertices. Limiting only path storage would miss empty composites.
fn glyph_budget<'a>(
    id: u16,
    lookup: &impl Fn(u16) -> Option<&'a [u8]>,
    stack: &mut Vec<u16>,
    remaining: &mut usize,
) -> Option<()> {
    if stack.len() >= 12 || stack.contains(&id) {
        return None;
    }
    *remaining = remaining.checked_sub(1)?;
    let Some(data) = lookup(id) else {
        return Some(());
    };
    if data.len() > 128 * 1024 {
        return None;
    }
    if i16::from_be_bytes(data.get(..2)?.try_into().ok()?) >= 0 {
        return Some(());
    }
    stack.push(id);
    let mut rest = data.get(10..)?;
    loop {
        let flags = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?);
        let child = u16::from_be_bytes(rest.get(2..4)?.try_into().ok()?);
        let args = if flags & 1 != 0 { 4 } else { 2 };
        let transform = match flags & 0xc8 {
            0 => 0,
            8 => 2,
            64 => 4,
            128 => 8,
            _ => return None,
        };
        rest = rest.get(4 + args + transform..)?;
        glyph_budget(child, lookup, stack, remaining)?;
        if flags & 32 == 0 {
            break;
        }
    }
    stack.pop();
    Some(())
}
#[test]
fn glyph_cycles_and_outline_limits() {
    use ttf_parser::OutlineBuilder;
    let mut parent = vec![0xff; 10];
    parent.extend([0, 32, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0]);
    let lookup = |id| {
        if id == 0 {
            Some(parent.as_slice())
        } else {
            None
        }
    };
    assert!(glyph_budget(0, &lookup, &mut vec![], &mut 3).is_some());
    assert!(glyph_budget(0, &lookup, &mut vec![], &mut 2).is_none());
    assert!(glyph_budget(1, &|_| Some(parent.as_slice()), &mut vec![], &mut 64).is_none());
    let mut path = Outline::new(1);
    path.move_to(0., 0.);
    path.line_to(1., 1.);
    assert!(path.2);
    assert!(!Outline::new(8).accept(&[f32::NAN]));
}
pub(super) fn font(face: &ttf_parser::Face, fields: &mut Fields) -> Plot {
    for (name, id) in [
        ("Family", ttf_parser::name_id::FAMILY),
        ("Style", ttf_parser::name_id::SUBFAMILY),
    ] {
        if let Some(value) = face
            .names()
            .into_iter()
            .take(256)
            .filter(|n| n.name_id == id && n.name.len() <= 1024)
            .find_map(|n| n.to_string())
        {
            field(fields, name, &value);
        }
    }
    field(fields, "Weight", &face.weight().to_number().to_string());
    field(fields, "Ascender", &face.ascender().to_string());
    field(fields, "Descender", &face.descender().to_string());
    field(fields, "Line gap", &face.line_gap().to_string());
    for axis in face.variation_axes().into_iter().take(64) {
        field(
            fields,
            &format!("Axis · {}", axis.tag),
            &format!(
                "{} to {} · default {}",
                axis.min_value, axis.max_value, axis.def_value
            ),
        );
    }
    specimen(face, fields, &super::typeface::Sample::default())
}
pub(super) fn specimen(
    face: &ttf_parser::Face,
    fields: &mut Fields,
    sample: &super::typeface::Sample,
) -> Plot {
    let mut p = sk::Pixmap::new(1024, 320).unwrap();
    let [r, g, b] = sample.paper;
    p.fill(sk::Color::from_rgba8(r, g, b, 255));
    let mut paint = sk::Paint::default();
    let [r, g, b] = sample.ink;
    paint.set_color_rgba8(r, g, b, 255);
    let mut x = 18.;
    let size = if sample.grid {
        28.
    } else {
        f32::from(sample.size)
    };
    let mut y = size + 14.;
    let scale = size / face.units_per_em() as f32;
    let mut previous = None;
    let mut covered = 0;
    let mut available = 65536usize;
    let raw = face.raw_face();
    let glyf = raw.table(ttf_parser::Tag::from_bytes(b"glyf"));
    let locations = raw
        .table(ttf_parser::Tag::from_bytes(b"loca"))
        .and_then(|data| {
            ttf_parser::loca::Table::parse(
                face.tables().maxp.number_of_glyphs,
                face.tables().head.index_to_location_format,
                data,
            )
        });
    let lookup = |id| glyf?.get(locations.as_ref()?.glyph_range(ttf_parser::GlyphId(id))?);
    let logical = sample.text.chars().take(128).collect::<String>();
    let ordered = if sample.grid {
        logical
    } else {
        typeface::visual_order(&logical)
    };
    for (i, c) in ordered.chars().enumerate() {
        if sample.grid {
            x = 12. + (i % 16) as f32 * 64.;
            y = 30. + (i / 16) as f32 * 40.;
            if let Some(rect) = sk::Rect::from_xywh(x - 11., y - 29., 62., 38.) {
                let mut bg = sk::Paint::default();
                bg.set_color_rgba8(r, g, b, 18);
                p.fill_rect(rect, &bg, sk::Transform::identity(), None);
            }
        }
        let label = format!("U+{:04X}", c as u32);
        let Some(id) = face.glyph_index(c) else {
            previous = None;
            field(fields, &label, "Missing");
            continue;
        };
        field(
            fields,
            &label,
            &format!(
                "{c} · glyph {} · advance {:?}",
                id.0,
                face.glyph_hor_advance(id)
            ),
        );
        covered += 1;
        if let (Some((prev, left)), Some(kern)) = (previous, face.tables().kern) {
            for sub in kern.subtables.into_iter().take(8) {
                if sub.horizontal && !sub.variable {
                    if let Some(v) = sub.glyphs_kerning(left, id) {
                        field(fields, &format!("Kerning · {prev}{c}"), &v.to_string());
                        if !sample.grid {
                            x += scale * f32::from(v)
                        }
                        break;
                    }
                }
            }
        }
        previous = Some((c, id));
        if available == 0 || glyph_budget(id.0, &lookup, &mut Vec::new(), &mut 128).is_none() {
            field(
                fields,
                "Preview issue",
                "Font component or sample limit reached.",
            );
            break;
        }
        let budget = available.min(8192);
        let mut path = Outline::new(budget);
        face.outline_glyph(id, &mut path);
        available -= budget - path.1;
        if path.2 {
            field(
                fields,
                "Preview issue",
                "Invalid or overly complex glyph outline.",
            );
            break;
        }
        let advance = scale * face.glyph_hor_advance(id).unwrap_or_default() as f32;
        if !sample.grid && x + advance > 1000. {
            x = 18.;
            y += size + 10.
        }
        if let Some(path) = path.0.finish() {
            let mut hash = Sha256::new();
            for point in path.points() {
                hash.update(point.x.to_le_bytes());
                hash.update(point.y.to_le_bytes())
            }
            field(
                fields,
                &format!("Outline · {c}"),
                &format!("{:x}", hash.finalize()),
            );
            p.fill_path(
                &path,
                &paint,
                sk::FillRule::Winding,
                sk::Transform::from_row(scale, 0., 0., -scale, x, y),
                None,
            );
        }
        x += advance;
    }
    field(fields, "Covered sample characters", &covered.to_string());
    raster(p)
}
fn paths(v: &Value, lines: &mut Vec<Vec<[f32; 2]>>, budget: &mut usize) {
    if *budget == 0 {
        return;
    }
    if let Some(items) = v.as_array() {
        if items.first().is_some_and(Value::is_number) {
            if let (Some(x), Some(y)) = (v[0].as_f64(), v[1].as_f64()) {
                if x.abs() <= 180. && y.abs() <= 90. {
                    lines.last_mut().unwrap().push([x as f32, y as f32]);
                    *budget -= 1;
                }
            }
        } else {
            let is_line = items.first().is_some_and(|item| item[0].is_number());
            if is_line && !lines.last().unwrap().is_empty() {
                lines.push(vec![])
            }
            for item in items {
                paths(item, lines, budget);
                if *budget == 0 {
                    break;
                }
            }
        }
    } else if v.is_object() {
        for k in ["features", "geometry", "geometries", "coordinates"] {
            if let Some(value) = v.get(k) {
                if k == "coordinates" && !lines.last().unwrap().is_empty() {
                    lines.push(vec![])
                }
                paths(value, lines, budget)
            }
        }
    }
}
pub(super) fn geo(value: &Value, fields: &mut Fields) -> Option<Plot> {
    for feature in value["features"].as_array().into_iter().flatten().take(512) {
        if let Some(id) = feature.get("id").filter(|v| v.is_string() || v.is_number()) {
            field(
                fields,
                &format!("Feature ID · {id}"),
                &format!("{:x}", Sha256::digest(feature.to_string().as_bytes())),
            );
        }
    }
    if let Some(crs) = value.get("crs") {
        field(fields, "Declared coordinate reference", &crs.to_string());
    }
    let mut lines = vec![vec![]];
    let mut budget = 20000;
    paths(value, &mut lines, &mut budget);
    if budget == 20000 {
        return None;
    }
    let (mut lo, mut hi) = ([180f32, 90.], [-180f32, -90.]);
    for pt in lines.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(pt[k]);
            hi[k] = hi[k].max(pt[k]);
        }
    }
    field(fields, "Map extent", &format!("{lo:?} → {hi:?}"));
    field(
        fields,
        "Displayed coordinates",
        &(20000 - budget).to_string(),
    );
    let scale = (740. / (hi[0] - lo[0]).max(0.000001)).min(380. / (hi[1] - lo[1]).max(0.000001));
    let mut frames = vec![map_frame(lines, lo, hi, scale)?];
    let mut groups = BTreeMap::<String, Vec<Vec<[f32; 2]>>>::new();
    let mut remaining = 20000;
    for feature in value["features"].as_array().into_iter().flatten().take(512) {
        let Some(layer) = feature["properties"]["layer"]
            .as_str()
            .or_else(|| feature["geometry"]["type"].as_str())
            .filter(|v| !v.is_empty() && v.len() <= 96)
        else {
            continue;
        };
        if !groups.contains_key(layer) && groups.len() >= 16 {
            continue;
        }
        paths(
            &feature["geometry"],
            groups.entry(layer.into()).or_insert_with(|| vec![vec![]]),
            &mut remaining,
        );
        if remaining == 0 {
            break;
        }
    }
    if !groups.is_empty() {
        field(fields, "Map layer 000", "All features");
        for (label, lines) in groups {
            if (frames.len() + 1) * 800 * 440 * 4 > settings::current().frame_limit() {
                break;
            }
            if let Some(frame) = map_frame(lines, lo, hi, scale) {
                field(fields, &format!("Map layer {:03}", frames.len()), &label);
                frames.push(frame);
            }
        }
    }
    Some(Plot::Animation(frames))
}
fn map_frame(
    lines: Vec<Vec<[f32; 2]>>,
    lo: [f32; 2],
    hi: [f32; 2],
    scale: f32,
) -> Option<animation::Frame> {
    let mut p = sk::Pixmap::new(800, 440)?;
    p.fill(sk::Color::from_rgba8(235, 245, 250, 255));
    let mut paint = sk::Paint::default();
    paint.set_color_rgba8(0, 105, 145, 255);
    let mut path = sk::PathBuilder::new();
    for line in lines {
        for (i, pt) in line.iter().enumerate() {
            let x = 400. + (pt[0] - lo[0] - (hi[0] - lo[0]) * 0.5) * scale;
            let y = 220. - (pt[1] - lo[1] - (hi[1] - lo[1]) * 0.5) * scale;
            if line.len() == 1 {
                path.move_to(x - 3., y);
                path.line_to(x + 3., y);
                path.move_to(x, y - 3.);
                path.line_to(x, y + 3.)
            } else if i == 0 {
                path.move_to(x, y)
            } else {
                path.line_to(x, y)
            }
        }
    }
    let stroke = sk::Stroke {
        width: 2.5,
        ..Default::default()
    };
    p.stroke_path(&path.finish()?, &paint, &stroke, Default::default(), None);
    Some(animation::Frame {
        pixels: Arc::new(egui::ColorImage::from_rgba_premultiplied(
            [800, 440],
            p.data(),
        )),
        ms: 0.,
    })
}
pub(super) fn tiled(v: &Value, fields: &mut Fields) -> Option<Plot> {
    let mut frames = vec![];
    let mut budget = 4_194_304usize;
    for layer in v["layers"]
        .as_array()?
        .iter()
        .take(128)
        .filter(|l| l["type"] == "tilelayer")
        .take(32)
    {
        let chunks = layer["chunks"]
            .as_array()
            .map_or_else(|| std::slice::from_ref(layer), Vec::as_slice);
        if chunks.is_empty() || chunks.len() > 1024 {
            continue;
        }
        let mut items = vec![];
        let mut bounds = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
        for chunk in chunks {
            let Some(values) = chunk["data"].as_array() else {
                continue;
            };
            let x = i32::try_from(chunk["x"].as_i64().unwrap_or(0)).ok()? as i64;
            let y = i32::try_from(chunk["y"].as_i64().unwrap_or(0)).ok()? as i64;
            let w = chunk["width"].as_i64()?;
            let h = chunk["height"].as_i64()?;
            if !(1..=1024).contains(&w) || !(1..=1024).contains(&h) || w * h != values.len() as i64
            {
                return None;
            }
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x + w),
                bounds[3].max(y + h),
            ];
            items.push((x, y, w as usize, values));
        }
        if items.is_empty() {
            continue;
        }
        let [x0, y0, right, bottom] = bounds;
        let w = (right - x0) as usize;
        let h = (bottom - y0) as usize;
        if w.max(h) > 1024 || w * h > budget {
            field(fields, "Tile limit", "Layer exceeds display budget");
            continue;
        }
        budget -= w * h;
        let mut img = egui::ColorImage::new([w, h], Color32::TRANSPARENT);
        let id = layer["id"].as_u64().unwrap_or(frames.len() as u64);
        let mut digest = Sha256::new();
        for (x, y, stride, values) in items {
            digest.update(x.to_le_bytes());
            digest.update(y.to_le_bytes());
            for (n, item) in values.iter().enumerate() {
                let value = item.as_u64()?;
                let tx = x + (n % stride) as i64;
                let ty = y + (n / stride) as i64;
                digest.update(value.to_le_bytes());
                if fields.len() < 2500 && value != 0 {
                    field(
                        fields,
                        &format!("Tile {id} · {tx},{ty}"),
                        &value.to_string(),
                    )
                }
                let gid = value & 0x0fffffff;
                if gid != 0 {
                    let c = gid.wrapping_mul(2654435761).to_le_bytes();
                    img[((tx - x0) as usize, (ty - y0) as usize)] =
                        Color32::from_rgb(c[0], c[1], c[2]);
                }
            }
        }
        let name = layer["name"].as_str().unwrap_or("Unnamed");
        field(
            fields,
            &format!("Tile layer {:03}", frames.len()),
            &format!("{name} · origin {x0},{y0} · {w} × {h}"),
        );
        field(
            fields,
            &format!("Tile contents · {id}"),
            &format!("{:x}", digest.finalize()),
        );
        frames.push(animation::Frame {
            pixels: Arc::new(img),
            ms: 0.,
        });
    }
    if frames.is_empty() {
        return None;
    }
    field(
        fields,
        "Tile ID map",
        "Numeric layers · colors represent tile IDs",
    );
    Some(Plot::Animation(frames))
}
#[test]
fn tile_chunks() {
    let v = serde_json::json!({"layers":[{"type":"tilelayer","chunks":[{"x":-1,"y":0,"width":1,"height":1,"data":[3]},{"x":1,"y":0,"width":1,"height":1,"data":[4]}]}]});
    let mut f = Fields::new();
    let Plot::Animation(frames) = tiled(&v, &mut f).unwrap() else {
        panic!()
    };
    assert_eq!(frames[0].pixels.size, [3, 1]);
    assert_eq!(frames[0].pixels[(1, 0)], Color32::TRANSPARENT);
    assert_eq!(f["Tile 0 · -1,0"], "3");
}
#[test]
fn map_views() {
    let mut fields = Fields::new();
    let geojson = serde_json::json!({"type":"LineString","coordinates":[[1,2],[3,4]]});
    assert!(geo(&geojson, &mut fields).is_some());
    let map =
        serde_json::json!({"layers":[{"type":"tilelayer","width":2,"height":1,"data":[1,0]}]});
    assert!(tiled(&map, &mut fields).is_some());
}
pub(super) fn ldtk(v: &Value, fields: &mut Fields) -> Option<Plot> {
    let level = v
        .get("levels")
        .and_then(|levels| levels.get(0))
        .unwrap_or(v);
    for layer in level["layerInstances"].as_array()?.iter().take(128) {
        let (Some(w), Some(h)) = (layer["__cWid"].as_u64(), layer["__cHei"].as_u64()) else {
            continue;
        };
        if w.min(h) == 0 || w.max(h) > 1024 {
            continue;
        }
        let Some(ids) = layer["intGridCsv"].as_array() else {
            continue;
        };
        if ids.len() as u64 != w * h {
            continue;
        }
        field(
            fields,
            "Level",
            level["identifier"].as_str().unwrap_or("First level"),
        );
        field(
            fields,
            "Layer",
            layer["__identifier"].as_str().unwrap_or("IntGrid"),
        );
        return tiled(
            &serde_json::json!({"layers":[{"type":"tilelayer","width":w,"height":h,"data":ids}]}),
            fields,
        );
    }
    None
}
pub(super) fn tmx(text: &str, fields: &mut Fields) -> Option<Plot> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(text);
    let mut size = None;
    let mut csv = false;
    for _ in 0..50000 {
        match reader.read_event().ok()? {
            Event::Start(tag) if tag.name().as_ref() == b"layer" => {
                let value = |key: &[u8]| {
                    tag.attributes()
                        .take(32)
                        .flatten()
                        .find(|a| a.key.as_ref() == key)
                        .and_then(|a| std::str::from_utf8(&a.value).ok()?.parse::<u32>().ok())
                };
                size = Some((value(b"width")?, value(b"height")?));
            }
            Event::Start(tag) if tag.name().as_ref() == b"data" => {
                csv = tag
                    .attributes()
                    .take(16)
                    .flatten()
                    .any(|a| a.key.as_ref() == b"encoding" && a.value.as_ref() == b"csv")
            }
            Event::Text(t) if csv => {
                let (w, h) = size?;
                if w.max(h) > 1024 {
                    return None;
                }
                let ids = std::str::from_utf8(t.as_ref())
                    .ok()?
                    .trim()
                    .trim_end_matches(',')
                    .split(',')
                    .take(1048577)
                    .map(|s| s.trim().parse::<u32>().ok())
                    .collect::<Option<Vec<_>>>()?;
                return tiled(
                    &serde_json::json!({"layers":[{"type":"tilelayer","width":w,"height":h,"data":ids}]}),
                    fields,
                );
            }
            Event::End(tag) if tag.name().as_ref() == b"data" => csv = false,
            Event::Eof | Event::DocType(_) => break,
            _ => {}
        }
    }
    None
}
#[test]
fn grid_sources() {
    let mut fields = Fields::new();
    assert!(tmx(
        r#"<map><layer width="2" height="1"><data encoding="csv">0,1</data></layer></map>"#,
        &mut fields
    )
    .is_some());
    assert!(ldtk(
        &serde_json::json!({"layerInstances":[{"__cWid":2,"__cHei":1,"intGridCsv":[0,1]}]}),
        &mut fields
    )
    .is_some());
}

// A single embedded tileset with a local image. Fall back to the existing ID
// view for external tilesets, transforms we cannot reproduce or oversized maps.
pub(super) fn render_map(
    root: &Path,
    source: &Source,
    map: &Value,
    f: &mut Fields,
) -> Option<Plot> {
    if map["orientation"]
        .as_str()
        .is_some_and(|s| s != "orthogonal")
    {
        return None;
    }
    let [set] = map["tilesets"].as_array()?.as_slice() else {
        return None;
    };
    let read = |v: &Value| usize::try_from(v.as_u64()?).ok();
    let (tw, th, cols, base) = (
        read(&set["tilewidth"])?,
        read(&set["tileheight"])?,
        read(&set["columns"])?,
        read(&set["firstgid"])?,
    );
    if tw.min(th) == 0
        || tw.max(th) > 1600
        || cols == 0
        || base == 0
        || read(&map["tilewidth"])? != tw
        || read(&map["tileheight"])? != th
    {
        return None;
    }
    let spacing = read(&set["spacing"]).unwrap_or(0);
    let margin = read(&set["margin"]).unwrap_or(0);
    let file = set["image"].as_str()?;
    let related = source.related(file)?;
    let bytes = related.bytes(root, 8).ok()?;
    let sheet = sprites::sheet(&bytes)?;
    let mut frames = vec![];
    let mut budget = settings::current().frame_limit() / 4;
    for layer in map["layers"]
        .as_array()?
        .iter()
        .filter(|l| l["type"] == "tilelayer")
        .take(32)
    {
        let (w, h) = (read(&layer["width"])?, read(&layer["height"])?);
        let (width, height) = (w.checked_mul(tw)?, h.checked_mul(th)?);
        if width.min(height) == 0 || width.max(height) > 2048 {
            return None;
        }
        budget = budget.checked_sub(width * height)?;
        let values = layer["data"].as_array()?;
        if values.len() != w * h {
            return None;
        }
        let mut img = egui::ColorImage::new([width, height], Color32::TRANSPARENT);
        for (pos, v) in values.iter().enumerate() {
            let id = u32::try_from(v.as_u64()?).ok()?;
            if id == 0 {
                continue;
            }
            if id & 0x30000000 != 0 {
                return None;
            }
            let index = ((id & 0x0fffffff) as usize).checked_sub(base)?;
            let sx = margin.checked_add((index % cols).checked_mul(tw.checked_add(spacing)?)?)?;
            let sy = margin.checked_add((index / cols).checked_mul(th.checked_add(spacing)?)?)?;
            if sx.checked_add(tw)? > sheet.width() || sy.checked_add(th)? > sheet.height() {
                return None;
            }
            for y in 0..th {
                for x in 0..tw {
                    let u = if id & 0x80000000 == 0 { x } else { tw - 1 - x };
                    let v = if id & 0x40000000 == 0 { y } else { th - 1 - y };
                    img[((pos % w) * tw + x, (pos / w) * th + y)] = sheet[(sx + u, sy + v)];
                }
            }
        }
        frames.push(animation::Frame {
            pixels: std::sync::Arc::new(img),
            ms: 0.,
        });
    }
    if frames.is_empty() {
        return None;
    }
    field(f, "Tile ID map", "Local atlas · orthogonal layers");
    field(
        f,
        &format!("Resource · {file}"),
        &format!("{} B · {:x}", bytes.len(), Sha256::digest(&bytes)),
    );
    Some(Plot::Animation(frames))
}
#[test]
fn local_tile_flip_and_bounds() {
    let dir = tempfile::tempdir().unwrap();
    image::RgbaImage::from_fn(2, 1, |x, _| image::Rgba([x as u8 * 255, 0, 0, 255]))
        .save(dir.path().join("atlas.png"))
        .unwrap();
    let mut map = serde_json::json!({"tilewidth":2,"tileheight":1,"tilesets":[{"firstgid":1,"columns":1,"tilewidth":2,"tileheight":1,"image":"atlas.png"}],"layers":[{"type":"tilelayer","width":1,"height":1,"data":[2147483649u32]}]});
    let render = |m: &Value| {
        render_map(
            dir.path(),
            &Source::Disk("world.tmj".into()),
            m,
            &mut Fields::new(),
        )
    };
    let Plot::Animation(frames) = render(&map).unwrap() else {
        panic!()
    };
    assert_eq!(frames[0].pixels[(0, 0)], Color32::RED);
    map["layers"][0]["data"][0] = 2.into();
    assert!(render(&map).is_none());
}

pub(super) fn page(lines: &[document::Line]) -> Option<egui::ColorImage> {
    let fonts = egui::FontDefinitions::default();
    let face = fonts
        .font_data
        .values()
        .filter_map(|f| ttf_parser::Face::parse(f.font.as_ref(), 0).ok())
        .find(|f| f.glyph_index('A').is_some() && f.glyph_index('a').is_some())?;
    let mut p = sk::Pixmap::new(240, 300)?;
    p.fill(sk::Color::WHITE);
    let mut paint = sk::Paint::default();
    paint.set_color_rgba8(28, 36, 53, 255);
    let mut y = 20.;
    let mut drawn = false;
    let scale = 12. / f32::from(face.units_per_em());
    'page: for line in lines.iter().take(20) {
        let mut x = 12.;
        for c in typeface::visual_order(&line.value).chars().take(1024) {
            let Some(id) = face.glyph_index(c).or_else(|| face.glyph_index('?')) else {
                continue;
            };
            let advance = scale * f32::from(face.glyph_hor_advance(id).unwrap_or_default());
            if x + advance > 228. {
                x = 12.;
                y += 15.;
            }
            if y > 290. {
                break 'page;
            }
            let mut path = Outline::new(8192);
            face.outline_glyph(id, &mut path);
            if let Some(path) = path.0.finish() {
                p.fill_path(
                    &path,
                    &paint,
                    sk::FillRule::Winding,
                    sk::Transform::from_row(scale, 0., 0., -scale, x, y),
                    None,
                );
                drawn = true;
            }
            x += advance.max(1.);
        }
        y += 15.;
    }
    drawn.then(|| egui::ColorImage::from_rgba_premultiplied([240, 300], p.data()))
}
#[test]
fn first_extracted_page() {
    let lines = document::markdown("# First heading\nBody", &mut Fields::new());
    let img = page(&lines).unwrap();
    assert!(img.pixels.iter().any(|c| *c != Color32::WHITE));
    assert!(page(&[]).is_none());
}

#[test]
fn geo_layers_retain_overview_bounds() {
    let mut f = Fields::new();
    let value = serde_json::json!({"features":[{"properties":{"layer":"towns"},"geometry":{"type":"Point","coordinates":[0,0]}},{"geometry":{"type":"Point","coordinates":[1,1]}}]});
    let Plot::Animation(frames) = geo(&value, &mut f).unwrap() else {
        panic!()
    };
    assert_eq!(frames.len(), 3);
    assert_eq!(f["Map layer 002"], "towns");
    assert_ne!(frames[1].pixels.pixels, frames[2].pixels.pixels);
}

pub(super) fn ogmo(value: &Value, fields: &mut Fields) -> Option<Plot> {
    let mut layers = vec![];
    let mut budget = 262144usize;
    for layer in value["layers"].as_array()?.iter().take(32) {
        let Some(data) = layer["data"].as_array() else {
            continue;
        };
        let w = usize::try_from(layer["gridCellsX"].as_u64()?).ok()?;
        let h = usize::try_from(layer["gridCellsY"].as_u64()?).ok()?;
        if w.checked_mul(h)? != data.len() || w.max(h) > 1024 || w.min(h) == 0 {
            return None;
        }
        budget = budget.checked_sub(data.len())?;
        let gids = data
            .iter()
            .map(|v| {
                let i = v.as_i64()?;
                (-1..=0x0ffffffe).contains(&i).then(|| Value::from(i + 1))
            })
            .collect::<Option<Vec<_>>>()?;
        let name = layer["name"]
            .as_str()
            .unwrap_or("Layer")
            .chars()
            .take(96)
            .collect::<String>();
        layers.push(
            serde_json::json!({"type":"tilelayer","width":w,"height":h,"name":name,"data":gids}),
        );
    }
    field(
        fields,
        "Ogmo Editor",
        "Flat tile layers · displayed IDs offset by one",
    );
    let mut map = serde_json::json!({});
    map["layers"] = Value::Array(layers);
    tiled(&map, fields)
}
#[test]
fn ogmo_empty_cell() {
    let level = serde_json::json!({"layers":[{"name":"floor","gridCellsX":2,"gridCellsY":1,"data":[-1,0]}]});
    let Plot::Animation(frames) = ogmo(&level, &mut Fields::new()).unwrap() else {
        panic!()
    };
    assert_ne!(frames[0].pixels.pixels[0], frames[0].pixels.pixels[1]);
}
