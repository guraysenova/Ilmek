use super::*;
use formats::field;
use plot::Plot;
use quick_xml::{events::Event, Reader};

pub(super) fn route(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut paths = vec![Vec::<[f64; 2]>::new()];
    let mut reader = Reader::from_str(text);
    let mut coordinates = false;
    let mut elevation = false;
    let mut heights = vec![];
    let mut count = 0;
    for _ in 0..100000 {
        if count >= 20000 || paths.len() > 2048 {
            break;
        }
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"ele" => elevation = true,
                b"coordinates" | b"coord" => {
                    coordinates = true;
                    if e.local_name().as_ref() == b"coordinates" {
                        paths.push(vec![])
                    }
                }
                b"trkseg" | b"rte" | b"Track" => paths.push(vec![]),
                b"trkpt" | b"rtept" | b"wpt" => {
                    let get = |key: &[u8]| {
                        e.attributes()
                            .take(24)
                            .flatten()
                            .find(|a| a.key.as_ref() == key)
                            .and_then(|a| std::str::from_utf8(&a.value).ok()?.parse::<f64>().ok())
                    };
                    let pt = [get(b"lon")?, get(b"lat")?];
                    if e.local_name().as_ref() == b"wpt" {
                        paths.push(vec![pt]);
                        paths.push(vec![])
                    } else {
                        paths.last_mut()?.push(pt)
                    }
                    count += 1;
                }
                _ => {}
            },
            Event::Text(t) if elevation => {
                if let Ok(h) = t.decode().ok()?.trim().parse::<f32>() {
                    if h.is_finite() && h.abs() < 1e6 {
                        heights.push(h)
                    }
                }
            }
            Event::Text(t) if coordinates => {
                let values = std::str::from_utf8(t.as_ref()).ok()?;
                if values.contains(',') {
                    for part in values.split_whitespace().take(20000 - count) {
                        let mut parts = part.split(',');
                        paths
                            .last_mut()?
                            .push([parts.next()?.parse().ok()?, parts.next()?.parse().ok()?]);
                        count += 1;
                    }
                } else {
                    let mut parts = values.split_whitespace();
                    paths
                        .last_mut()?
                        .push([parts.next()?.parse().ok()?, parts.next()?.parse().ok()?]);
                    count += 1;
                }
            }
            Event::End(_) => {
                coordinates = false;
                elevation = false
            }
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => {}
        }
    }
    for (i, h) in heights.iter().take(1024).enumerate() {
        field(fields, &format!("Elevation {i:04}"), &h.to_string());
    }
    field(fields, "Route coordinates", &count.to_string());
    drawing::geo(&serde_json::json!({"coordinates":paths}), fields)
}
fn long(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(i..i.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn double(b: &[u8], i: usize) -> Option<f64> {
    let n = f64::from_le_bytes(b.get(i..i.checked_add(8)?)?.try_into().ok()?);
    n.is_finite().then_some(n)
}
pub(super) fn las(b: &[u8], fields: &mut Fields) -> Option<Plot> {
    if b.len() < 227 || b.get(..4)? != b"LASF" || b[24] != 1 || b[25] > 4 {
        return None;
    }
    let offset = long(b, 96)? as usize;
    let format = *b.get(104)?;
    let len = u16::from_le_bytes(b.get(105..107)?.try_into().ok()?) as usize;
    if len < 12 || format > 10 || offset < 227 {
        return None;
    }
    let mut n = long(b, 107)? as usize;
    if n == 0 && b[25] == 4 {
        n = usize::try_from(u64::from_le_bytes(b.get(247..255)?.try_into().ok()?)).ok()?
    }
    if n == 0 || n > b.get(offset..)?.len() / len {
        return None;
    }
    let scales = [double(b, 131)?, double(b, 139)?, double(b, 147)?];
    let shift = [double(b, 155)?, double(b, 163)?, double(b, 171)?];
    let mut points = vec![];
    let mut origin = [0.; 3];
    for i in (0..n).step_by(n.div_ceil(8192)) {
        let mut pt = [0f32; 3];
        for j in 0..3 {
            let absolute =
                (long(b, offset + i * len + j * 4)? as i32) as f64 * scales[j] + shift[j];
            if i == 0 {
                origin[j] = absolute
            }
            pt[j] = (absolute - origin[j]) as f32;
        }
        points.push(pt);
    }
    field(fields, "Total points", &n.to_string());
    field(fields, "Local origin", &format!("{origin:?}"));
    field(
        fields,
        "Point record type",
        &format!("LAS 1.{} · {format}", b[25]),
    );
    Some(Plot::Points(points))
}
pub(super) fn pcd(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut xyz = None;
    let mut lines = text.lines();
    let mut ascii = false;
    for line in lines.by_ref().take(64) {
        if let Some(s) = line.strip_prefix("FIELDS ") {
            let names = s.split_whitespace().take(128).collect::<Vec<_>>();
            xyz = Some(["x", "y", "z"].map(|key| names.iter().position(|v| *v == key)));
        }
        if line.starts_with("DATA ") {
            ascii = line.trim() == "DATA ascii";
            break;
        }
    }
    if !ascii {
        return None;
    }
    let [Some(x), Some(y), Some(z)] = xyz? else {
        return None;
    };
    let mut pts = vec![];
    for row in lines.take(8192) {
        let values = row.split_whitespace().take(128).collect::<Vec<_>>();
        let pt = [
            values.get(x)?.parse::<f32>().ok()?,
            values.get(y)?.parse().ok()?,
            values.get(z)?.parse().ok()?,
        ];
        if pt.iter().all(|v| v.is_finite()) {
            pts.push(pt)
        }
    }
    field(fields, "Sampled points", &pts.len().to_string());
    (!pts.is_empty()).then_some(Plot::Points(pts))
}
pub(super) fn shp(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    if data.get(..4)? != [0, 0, 39, 10] || long(data, 28)? != 1000 {
        return None;
    }
    let mut rest = data.get(100..)?;
    let mut lines = vec![];
    let mut points = vec![];
    let mut count = 0usize;
    for _ in 0..8192 {
        if rest.is_empty() || count >= 20000 {
            break;
        }
        let len = (u32::from_be_bytes(rest.get(4..8)?.try_into().ok()?) as usize).checked_mul(2)?;
        let record = rest.get(8..)?.get(..len)?;
        rest = rest.get(8 + len..)?;
        let read = |i: usize| Some([double(record, i)? as f32, double(record, i + 8)? as f32, 0.]);
        match long(record, 0)? {
            0 => continue,
            1 | 11 | 21 => {
                points.push(read(4)?);
                count += 1;
            }
            3 | 5 | 13 | 15 | 23 | 25 => {
                let parts = long(record, 36)? as usize;
                let n = long(record, 40)? as usize;
                if parts > 8192 || n > 20000 - count {
                    return None;
                }
                let mut next = 0;
                for j in 0..parts {
                    let start = long(record, 44 + 4 * j)? as usize;
                    let end = if j + 1 == parts {
                        n
                    } else {
                        long(record, 48 + 4 * j)? as usize
                    };
                    if start != next || end > n || end < start {
                        return None;
                    }
                    next = end;
                    for k in start + 1..end {
                        let at = 44 + 4 * parts + 16 * k;
                        lines.push((read(at - 16)?, read(at)?, false));
                    }
                }
                count += n;
            }
            _ => return None,
        }
    }
    field(fields, "Sampled XY coordinates", &count.to_string());
    if !lines.is_empty() {
        Some(Plot::Segments(lines))
    } else if !points.is_empty() {
        Some(Plot::Points(points))
    } else {
        None
    }
}
#[test]
fn geography() {
    let mut f = Fields::new();
    assert!(route(
        r#"<gpx><trkseg><trkpt lat="42" lon="12"/><trkpt lat="43" lon="13"/></trkseg></gpx>"#,
        &mut f
    )
    .is_some());
    assert!(route("<coordinates>1,2 3,4</coordinates>", &mut f).is_some());
    let Plot::Points(p) = pcd("FIELDS y z x\nDATA ascii\n1 2 3", &mut f).unwrap() else {
        panic!()
    };
    assert_eq!(p[0], [3., 1., 2.]);
    assert!(shp(&[0; 100], &mut f).is_none());
    assert!(las(b"LASF", &mut f).is_none());
}

pub(super) fn profile(ui: &mut Ui, sides: &[Asset; 2]) {
    if !sides
        .iter()
        .any(|s| s.fields.contains_key("Elevation 0000"))
    {
        return;
    }
    ui.collapsing("Elevation profile", |ui| {
        let samples = sides.each_ref().map(|s| {
            s.fields
                .range("Elevation ".to_owned()..)
                .take_while(|(k, _)| k.starts_with("Elevation "))
                .filter_map(|(_, v)| v.parse::<f32>().ok())
                .collect::<Vec<_>>()
        });
        let lo = samples.iter().flatten().copied().fold(f32::MAX, f32::min);
        let hi = samples.iter().flatten().copied().fold(f32::MIN, f32::max);
        ui.label(format!(
            "{lo}–{hi} m · first 1024 elevations by sample order"
        ));
        for (i, values) in samples.iter().enumerate() {
            if values.len() < 2 {
                continue;
            }
            ui.label(["Before", "After"][i]);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 76.), egui::Sense::hover());
            let points = values
                .iter()
                .enumerate()
                .map(|(n, h)| {
                    egui::pos2(
                        rect.left() + n as f32 * rect.width() / (values.len() - 1) as f32,
                        rect.bottom() - (h - lo) * rect.height() / (hi - lo).max(0.01),
                    )
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(points, (1.5, interface::accent(ui))));
        }
    });
}
#[test]
fn elevation_samples() {
    let mut f = Fields::new();
    route(
        r#"<gpx><trkpt lat="1" lon="0"><ele>75.5</ele></trkpt><trkpt lat="2" lon="1"><ele>80</ele></trkpt></gpx>"#,
        &mut f,
    );
    assert_eq!(f["Elevation 0001"], "80");
}
