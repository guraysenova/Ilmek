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
struct Outline(sk::PathBuilder);
impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y)
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y)
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y)
    }
    fn close(&mut self) {
        self.0.close()
    }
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
    for (i, c) in sample.text.chars().take(128).enumerate() {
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
        let mut path = Outline(sk::PathBuilder::new());
        face.outline_glyph(id, &mut path);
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
    Some(raster(p))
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
