//! Static geometry only. Never send moves to a printer or controller.
use super::*;
use formats::field;
use plot::Plot;
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
pub(super) type Segment = ([f32; 3], [f32; 3], bool);
fn number(s: &str) -> Option<f32> {
    s.trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() < 1e9)
}
fn attribute(e: &BytesStart<'_>, name: &[u8]) -> Option<String> {
    let a = e
        .attributes()
        .take(32)
        .flatten()
        .find(|a| a.key.as_ref() == name)?;
    std::str::from_utf8(&a.value).ok().map(str::to_owned)
}
pub(super) fn mesh(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let xml = composite::member(data, b"3D/3dmodel.model", 4 * 1024 * 1024)?;
    let mut reader = Reader::from_reader(xml.as_slice());
    let mut vertices = vec![];
    let mut tris = vec![];
    for _ in 0..100000 {
        match reader.read_event().ok()? {
            Event::Empty(e) | Event::Start(e) => match e.local_name().as_ref() {
                b"model" => field(
                    fields,
                    "Units",
                    &attribute(&e, b"unit").unwrap_or_else(|| "millimeter".into()),
                ),
                b"mesh" => vertices.clear(),
                b"vertex" => vertices.push([
                    number(&attribute(&e, b"x")?)?,
                    number(&attribute(&e, b"y")?)?,
                    number(&attribute(&e, b"z")?)?,
                ]),
                b"triangle" => {
                    let v = |key: &[u8]| {
                        vertices
                            .get(attribute(&e, key)?.parse::<usize>().ok()?)
                            .copied()
                    };
                    tris.push([v(b"v1")?, v(b"v2")?, v(b"v3")?]);
                    if tris.len() >= 4000 {
                        break;
                    }
                }
                _ => {}
            },
            Event::DocType(_) => return None,
            Event::Eof => break,
            _ => {}
        }
    }
    field(fields, "Displayed triangles", &tris.len().to_string());
    (!tris.is_empty()).then_some(Plot::Mesh(tris))
}
pub(super) fn gcode(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut pos = [0f32; 4];
    let mut relative = false;
    let mut relative_e = false;
    let mut segments = vec![];
    let mut extrusion = 0.;
    let mut tools = 0;
    let mut layers = BTreeMap::<String, (usize, f32, Sha256)>::new();
    for line in text.lines().take(100000) {
        let mut words = line.split(';').next()?.split_whitespace();
        let Some(cmd) = words.next() else { continue };
        match cmd {
            t if t.starts_with('T') && t[1..].parse::<u16>().is_ok() => {
                field(fields, &format!("Tool change {tools:04}"), t);
                tools += 1;
            }
            "G90" => relative = false,
            "G91" => relative = true,
            "M82" => relative_e = false,
            "M83" => relative_e = true,
            "G0" | "G00" | "G1" | "G01" | "G92" => {
                let mut next = pos;
                for w in words.take(32) {
                    let Some(i) = b"XYZE".iter().position(|c| *c == w.as_bytes()[0]) else {
                        continue;
                    };
                    let v = number(w.get(1..)?)?;
                    next[i] = if cmd != "G92" && if i == 3 { relative_e } else { relative } {
                        pos[i] + v
                    } else {
                        v
                    };
                }
                if cmd != "G92" && pos[..3] != next[..3] {
                    let delta = next[3] - pos[3];
                    extrusion += delta.max(0.);
                    let layer = layers.entry(format!("{:.4}", next[2])).or_default();
                    layer.0 += 1;
                    layer.1 += delta.max(0.);
                    for v in next {
                        layer.2.update(v.to_le_bytes());
                    }
                    segments.push((
                        [pos[0], pos[1], pos[2]],
                        [next[0], next[1], next[2]],
                        delta <= 0.,
                    ));
                }
                pos = next;
                if segments.len() >= 12000 {
                    break;
                }
            }
            _ => {}
        }
    }
    field(
        fields,
        "Positive E on linear moves",
        &format!("{extrusion:.3}"),
    );
    for (z, (n, e, hash)) in layers {
        field(
            fields,
            &format!("Layer Z {z}"),
            &format!("{n} moves · E+ {e:.3} · {:x}", hash.finalize()),
        )
    }
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for (a, b, travel) in &segments {
        if *travel {
            continue;
        }
        for j in 0..3 {
            lo[j] = lo[j].min(a[j]).min(b[j]);
            hi[j] = hi[j].max(a[j]).max(b[j]);
        }
    }
    if hi[0] >= lo[0] {
        field(
            fields,
            "Printed span · XYZ",
            &format!(
                "{:.3} × {:.3} × {:.3} machine units",
                hi[0] - lo[0],
                hi[1] - lo[1],
                hi[2] - lo[2]
            ),
        );
        field(
            fields,
            "Estimated filament",
            &format!(
                "{:.3} m · assuming linear E in mm, excluding stationary moves",
                extrusion / 1000.
            ),
        );
    }
    field(fields, "Displayed moves", &segments.len().to_string());
    (!segments.is_empty()).then_some(Plot::Segments(segments))
}
pub(super) fn dxf(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut lines = text.lines();
    let mut edges = vec![];
    let mut coords = [None; 6];
    let mut active = false;
    for _ in 0..100000 {
        let Some(key) = lines.next() else { break };
        let v = lines.next()?.trim();
        if key.trim() == "0" {
            if active {
                if let [Some(x), Some(y), z, Some(u), Some(v), w] = coords {
                    edges.push(([x, y, z.unwrap_or(0.)], [u, v, w.unwrap_or(0.)], false))
                }
            }
            active = v == "LINE";
            coords = [None; 6];
            if edges.len() >= 12000 {
                break;
            }
        } else if active {
            if let Some(i) = ["10", "20", "30", "11", "21", "31"]
                .iter()
                .position(|k| *k == key.trim())
            {
                coords[i] = number(v)
            }
        }
    }
    field(fields, "LINE entities", &edges.len().to_string());
    (!edges.is_empty()).then_some(Plot::Segments(edges))
}
fn xy(text: &str, part: &str) -> Option<[f32; 3]> {
    let mut parts = text
        .split_once(part)?
        .1
        .split(')')
        .next()?
        .split_whitespace();
    Some([number(parts.next()?)?, number(parts.next()?)?, 0.])
}
pub(super) fn kicad(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut edges = vec![];
    for (n, line) in text.lines().take(80000).enumerate() {
        let s = line.trim();
        for key in ["(footprint ", "(net ", "(pad ", "(symbol "] {
            if let Some(item) = s.strip_prefix(key) {
                field(
                    fields,
                    &format!("{} {n:05}", key.trim_matches(['(', ' '])),
                    item,
                )
            }
        }
    }
    for (i, wire) in text.split("(wire").skip(1).take(4096).enumerate() {
        let part = wire.get(..wire.len().min(1024)).unwrap_or("");
        let Some((_, pts)) = part.split_once("(pts") else {
            continue;
        };
        let Some((_, after)) = pts.split_once("(xy ") else {
            continue;
        };
        if let (Some(a), Some(b)) = (xy(pts, "(xy "), xy(after, "(xy ")) {
            edges.push((a, b, false));
            field(fields, &format!("Wire {i:04}"), &format!("{a:?} → {b:?}"));
        }
    }
    for (i, part) in text
        .split("(property \"Reference\"")
        .skip(1)
        .take(1024)
        .enumerate()
    {
        let Some(name) = part
            .trim_start()
            .strip_prefix('"')
            .and_then(|s| s.split_once('"'))
            .map(|p| p.0)
        else {
            continue;
        };
        if name.len() > 100 {
            continue;
        }
        let body = part.get(..part.len().min(512)).unwrap_or("");
        field(
            fields,
            &format!("Component · {name}"),
            &format!("Reference {}", i + 1),
        );
        if let Some(pos) = xy(body, "(at ") {
            field(
                fields,
                &format!("Reference position · {name}"),
                &format!("{pos:?}"),
            )
        }
    }
    for prefix in ["(segment ", "(gr_line ", "(fp_line "] {
        for chunk in text.split(prefix).skip(1).take(12000) {
            let part = chunk.get(..chunk.len().min(768)).unwrap_or("");
            let (Some(a), Some(b)) = (xy(part, "(start "), xy(part, "(end ")) else {
                continue;
            };
            let layer = part
                .split_once("(layer ")
                .and_then(|(_, p)| p.split_once(')'))
                .map(|p| p.0.trim_matches('"'))
                .unwrap_or("");
            field(
                fields,
                &format!("Route {:05}", edges.len()),
                &format!("{layer} {a:?} → {b:?}"),
            );
            edges.push((a, b, false));
            if edges.len() >= 12000 {
                break;
            }
        }
    }
    field(fields, "Track and line segments", &edges.len().to_string());
    (!edges.is_empty()).then_some(Plot::Segments(edges))
}
#[test]
fn paths() {
    let mut f = Fields::new();
    let Plot::Segments(edges) = gcode("G90\nG0 X1 Y2\nG91\nG1 X2 E1", &mut f).unwrap() else {
        panic!()
    };
    assert_eq!(edges[1].1, [3., 2., 0.]);
    assert!(!edges[1].2);
    assert!(dxf("0\nLINE\n10\n1\n20\n2\n11\n3\n21\n4\n0\nEOF", &mut f).is_some());
    assert!(kicad("(segment (start 1 2) (end 3 4))", &mut f).is_some());
}
pub(super) fn step(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut pts = BTreeMap::new();
    let mut paths = vec![];
    for row in text.split(';').take(60000) {
        let Some((id, definition)) = row.trim().split_once('=') else {
            continue;
        };
        let Some(id) = id
            .trim()
            .strip_prefix('#')
            .and_then(|v| v.parse::<usize>().ok())
        else {
            continue;
        };
        let def = definition.trim();
        if def.starts_with("CARTESIAN_POINT(") {
            let Some(coords) = def
                .rsplit_once('(')
                .map(|(_, v)| v.trim_end_matches([')', ' ']))
            else {
                continue;
            };
            let values = coords.split(',').map(number).collect::<Option<Vec<_>>>();
            if let Some(v) = values.filter(|v| matches!(v.len(), 2 | 3)) {
                pts.insert(id, [v[0], v[1], v.get(2).copied().unwrap_or(0.)]);
            }
        } else if def.starts_with("POLYLINE(") {
            let refs = def
                .split('#')
                .skip(1)
                .take(8192)
                .filter_map(|n| n.split([',', ')']).next()?.trim().parse::<usize>().ok())
                .collect::<Vec<_>>();
            paths.push(refs)
        } else if def.starts_with("PRODUCT(")
            || def.starts_with("SI_UNIT(")
            || def.starts_with("NEXT_ASSEMBLY_USAGE_OCCURRENCE(")
        {
            field(fields, &format!("Record #{id}"), def)
        }
    }
    let mut edges = vec![];
    for path in paths {
        for pair in path.windows(2) {
            if let (Some(a), Some(b)) = (pts.get(&pair[0]), pts.get(&pair[1])) {
                edges.push((*a, *b, false))
            }
            if edges.len() >= 12000 {
                break;
            }
        }
        if edges.len() >= 12000 {
            break;
        }
    }
    field(fields, "STEP Cartesian points", &pts.len().to_string());
    field(
        fields,
        "Geometry",
        "Explicit polylines or Cartesian points only · no solid reconstruction",
    );
    if !edges.is_empty() {
        Some(Plot::Segments(edges))
    } else if !pts.is_empty() {
        Some(Plot::Points(pts.into_values().take(8192).collect()))
    } else {
        None
    }
}
pub(super) fn iges(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut data = String::new();
    for line in text.lines().take(40000) {
        if line.as_bytes().get(72) == Some(&b'P') {
            data.push_str(line.get(..64)?.trim())
        }
    }
    let mut edges = vec![];
    for item in data.split(';').take(20000) {
        let mut parts = item.split(',');
        if parts.next()?.trim() != "110" {
            continue;
        }
        let coords = parts
            .take(6)
            .map(|s| number(&s.replace('D', "E")))
            .collect::<Option<Vec<_>>>()?;
        if let [a, b, c, d, e, f] = coords.as_slice() {
            edges.push(([*a, *b, *c], [*d, *e, *f], false))
        }
        if edges.len() >= 12000 {
            break;
        }
    }
    field(fields, "IGES type 110 lines", &edges.len().to_string());
    (!edges.is_empty()).then_some(Plot::Segments(edges))
}
pub(super) fn board(text: &str, drill: bool, fields: &mut Fields) -> Option<Plot> {
    let mut precision = None;
    let mut pos = [0.; 3];
    let mut lines = vec![];
    let mut hits = vec![];
    let mut d = 2;
    for cmd in text.split(['*', '\n']).take(100000) {
        let s = cmd.trim().trim_matches('%');
        if s.starts_with("G04") || s.starts_with(';') {
            continue;
        }
        if s.starts_with("FSLAX") {
            let places = (*s.as_bytes().get(6)? as char).to_digit(10)?;
            precision = Some(10f32.powi(places as i32));
            continue;
        }
        if s.starts_with("MOMM") || s.starts_with("METRIC") {
            field(fields, "Units", "mm");
            continue;
        }
        if s.starts_with("MOIN") || s.starts_with("INCH") {
            field(fields, "Units", "inch");
            continue;
        }
        if s.starts_with("G02") || s.starts_with("G03") {
            field(fields, "Geometry warning", "Arcs unsupported");
            return None;
        }
        if s.starts_with("ADD") || s.starts_with('T') {
            field(
                fields,
                &format!("Tool · {}", s.split(['C', ',']).next()?),
                s,
            );
            continue;
        }
        if s.ends_with("D01") {
            d = 1
        } else if s.ends_with("D02") {
            d = 2
        } else if s.ends_with("D03") {
            d = 3
        }
        if !s.contains(['X', 'Y']) {
            continue;
        }
        let mut next = pos;
        for (i, c) in ['X', 'Y'].into_iter().enumerate() {
            if let Some((_, v)) = s.split_once(c) {
                let token = v
                    .split(|c: char| !c.is_ascii_digit() && !matches!(c, '-' | '+' | '.'))
                    .next()?;
                next[i] = if token.contains('.') {
                    number(token)?
                } else {
                    number(token)? / precision?
                };
            }
        }
        if drill || d == 3 {
            hits.push(next)
        } else if d == 1 {
            lines.push((pos, next, false))
        }
        pos = next;
        if hits.len() + lines.len() >= 12000 {
            break;
        }
    }
    field(fields, "Flashes or drill hits", &hits.len().to_string());
    field(fields, "Linear draws", &lines.len().to_string());
    field(
        fields,
        "Geometry",
        "Centerlines or point locations only · no aperture widths or polarity",
    );
    if !lines.is_empty() {
        Some(Plot::Segments(lines))
    } else if !hits.is_empty() {
        Some(Plot::Points(hits))
    } else {
        None
    }
}
#[test]
fn interchange() {
    let mut f = Fields::new();
    assert!(
        matches!(step("#1=CARTESIAN_POINT('',(0.,0.,0.));#2=CARTESIAN_POINT('',(1.,1.,0.));#3=POLYLINE('',(#1,#2));",&mut f),Some(Plot::Segments(v)) if v.len()==1)
    );
    assert!(
        matches!(board("%FSLAX24Y24*%\nX000000Y000000D02*X010000Y020000D01*",false,&mut f),Some(Plot::Segments(v)) if v[0].1==[1.,2.,0.])
    );
    assert!(matches!(
        board("METRIC\nX1.5Y2.6", true, &mut f),
        Some(Plot::Points(_))
    ));
}

#[test]
fn schematic_wire_points() {
    let mut f = Fields::new();
    assert!(matches!(
        kicad(
            r#"(wire (pts (xy 1 2)(xy 3 4))) (property "Reference" "R5" (at 2 2))"#,
            &mut f
        ),
        Some(Plot::Segments(_))
    ));
    assert!(f.contains_key("Component · R5"));
    assert!(f["Wire 0000"].contains("3.0"));
}
