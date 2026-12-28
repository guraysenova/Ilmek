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
    let compressed = b[104] & 128 != 0;
    let format = b[104] & 127;
    let len = u16::from_le_bytes(b.get(105..107)?.try_into().ok()?) as usize;
    if len < 12 || format > 10 || offset < 227 {
        return None;
    }
    let mut n = long(b, 107)? as usize;
    if n == 0 && b[25] == 4 {
        n = usize::try_from(u64::from_le_bytes(b.get(247..255)?.try_into().ok()?)).ok()?
    }
    if n == 0 || (!compressed && n > b.get(offset..)?.len() / len) {
        return None;
    }
    let scales = [double(b, 131)?, double(b, 139)?, double(b, 147)?];
    let shift = [double(b, 155)?, double(b, 163)?, double(b, 171)?];
    field(fields, "Total points", &n.to_string());
    let payload = b.get(offset..)?;
    if compressed {
        field(
            fields,
            "Point record type",
            &format!("LAZ 1.{} · {format}", b[25]),
        );
        #[cfg(not(feature = "laz-preview"))]
        {
            field(
                fields,
                "LAZ preview",
                "Point decoding requires the laz-preview feature",
            );
            return None;
        }
        #[cfg(feature = "laz-preview")]
        {
            let Some(records) = std::panic::catch_unwind(|| laz_sample(b, offset, format, len, n))
                .ok()
                .flatten()
            else {
                field(
                    fields,
                    "LAZ preview",
                    "Requires fixed chunks and standard LASzip v2 point formats 0–3",
                );
                return None;
            };
            field(
                fields,
                "LAZ preview",
                &format!("First chunk · {} sampled points", records.len() / len),
            );
            return coordinates(&records, len, records.len() / len, scales, shift, fields);
        }
    }
    field(
        fields,
        "Point record type",
        &format!("LAS 1.{} · {format}", b[25]),
    );
    coordinates(payload, len, n, scales, shift, fields)
}
fn coordinates(
    b: &[u8],
    len: usize,
    n: usize,
    scales: [f64; 3],
    shift: [f64; 3],
    fields: &mut Fields,
) -> Option<Plot> {
    let mut points = vec![];
    let mut origin = [0.; 3];
    for i in (0..n).step_by(n.div_ceil(8192)) {
        let mut pt = [0f32; 3];
        for j in 0..3 {
            let absolute = (long(b, i * len + j * 4)? as i32) as f64 * scales[j] + shift[j];
            if i == 0 {
                origin[j] = absolute
            }
            pt[j] = (absolute - origin[j]) as f32;
            if !pt[j].is_finite() {
                return None;
            }
        }
        points.push(pt);
    }
    field(fields, "Local origin", &format!("{origin:?}"));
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

// Avoid allocating a chunk index or layered buffers from untrusted record counts.
#[cfg(feature = "laz-preview")]
fn laz_sample(data: &[u8], offset: usize, format: u8, stride: usize, n: usize) -> Option<Vec<u8>> {
    use laz::record::{RecordDecompressor, SequentialPointRecordDecompressor};
    if format > 3 {
        return None;
    }
    let start = usize::from(u16::from_le_bytes([data[94], data[95]]));
    if start < 227 {
        return None;
    }
    let mut directory = data.get(start..offset)?;
    for _ in 0..long(data, 100)?.min(1024) {
        let header = directory.get(..54)?;
        let len = usize::from(u16::from_le_bytes([header[20], header[21]]));
        let body = directory.get(54..54 + len)?;
        directory = &directory[54 + len..];
        if !header[2..18].starts_with(b"laszip encoded\0")
            || header[18..20] != 22204u16.to_le_bytes()
        {
            continue;
        }
        if !(40..=52).contains(&len)
            || body[..4] != [2, 0, 0, 0]
            || body[32..34] != ((len - 34) / 6).to_le_bytes()[..2]
            || len % 6 != 4
        {
            return None;
        }
        let vlr = laz::LazVlr::from_buffer(body).ok()?;
        if vlr.uses_variable_size_chunks()
            || vlr.items_size() != stride as u64
            || *vlr.items()
                != laz::LazItemRecordBuilder::default_for_point_format_id(format, 0).ok()?
        {
            return None;
        }
        let count = n.min(vlr.chunk_size() as usize).min(8192);
        let mut decoder =
            SequentialPointRecordDecompressor::new(data.get(offset.checked_add(8)?..)?);
        decoder.set_fields_from(vlr.items()).ok()?;
        let mut result = vec![0; stride.checked_mul(count)?];
        decoder.decompress_many(&mut result).ok()?;
        return Some(result);
    }
    None
}

#[cfg(all(test, feature = "laz-preview"))]
#[test]
fn compressed_las_uses_first_chunk_and_rejects_item_count() {
    let vlr = laz::LazVlr::from_laz_items(
        laz::LazItemRecordBuilder::default_for_point_format_id(0, 0).unwrap(),
    );
    let mut record = Vec::new();
    vlr.write_to(&mut record).unwrap();
    let mut data = vec![0; 227 + 54];
    data[..4].copy_from_slice(b"LASF");
    data[24..26].copy_from_slice(&[1, 2]);
    data[94] = 227;
    let offset = (data.len() + record.len()) as u32;
    data[96..100].copy_from_slice(&offset.to_le_bytes());
    data[100] = 1;
    data[104] = 128;
    data[105] = 20;
    data[107] = 2;
    data[131..139].copy_from_slice(&0.5f64.to_le_bytes());
    data[229..243].copy_from_slice(b"laszip encoded");
    data[245..247].copy_from_slice(&22204u16.to_le_bytes());
    data[247] = record.len() as u8;
    data.extend(record);
    let mut points = [0; 40];
    points[20] = 8;
    let mut output = std::io::Cursor::new(Vec::new());
    laz::compress_buffer(&mut output, &points, vlr).unwrap();
    data.extend(output.into_inner());
    let Plot::Points(pts) = las(&data, &mut Fields::new()).unwrap() else {
        panic!()
    };
    assert_eq!(pts[1][0], 4.);
    data[281 + 32] = 255;
    assert!(las(&data, &mut Fields::new()).is_none());
}
