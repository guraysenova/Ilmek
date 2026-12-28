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
#[derive(Default)]
struct Object {
    faces: Vec<[[f32; 3]; 3]>,
    children: Vec<(u32, scene::Mat)>,
}
fn placement(e: &BytesStart<'_>) -> Option<(u32, scene::Mat)> {
    let id = attribute(e, b"objectid")?.parse().ok()?;
    let mut mat = scene::local(&serde_json::Value::Null)?;
    if let Some(t) = attribute(e, b"transform") {
        let mut values = t.split_whitespace();
        for col in &mut mat {
            for v in &mut col[..3] {
                *v = number(values.next()?)?;
            }
        }
        if values.next().is_some() {
            return None;
        }
    }
    Some((id, mat))
}
pub(super) fn mesh(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let xml = composite::member(data, b"3D/3dmodel.model", 4 * 1024 * 1024)?;
    let result = assembly(&xml, fields);
    if result.is_none() {
        field(
            fields,
            "Preview issue",
            "Invalid, empty or oversized 3MF assembly",
        )
    }
    result
}
fn assembly(xml: &[u8], fields: &mut Fields) -> Option<Plot> {
    let mut reader = Reader::from_reader(xml);
    let mut objects = BTreeMap::new();
    let mut current = None;
    let mut vertices = vec![];
    let mut items = vec![];
    let mut complete = false;
    let mut face_count = 0;
    let mut placements = 0;
    for _ in 0..100000 {
        match reader.read_event().ok()? {
            Event::Empty(e) | Event::Start(e) => match e.local_name().as_ref() {
                b"model" => field(
                    fields,
                    "Units",
                    &attribute(&e, b"unit").unwrap_or_else(|| "millimeter".into()),
                ),
                b"object" => {
                    let id = attribute(&e, b"id")?.parse::<u32>().ok()?;
                    if objects.len() >= 512 || objects.insert(id, Object::default()).is_some() {
                        return None;
                    }
                    current = Some(id);
                    field(
                        fields,
                        &format!("3MF part · {id}"),
                        &attribute(&e, b"name").unwrap_or_else(|| format!("Object {id}")),
                    );
                }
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
                    if face_count < 4000 {
                        objects
                            .get_mut(&current?)?
                            .faces
                            .push([v(b"v1")?, v(b"v2")?, v(b"v3")?]);
                    }
                    face_count += 1;
                }
                b"item" | b"component" => {
                    placements += 1;
                    if placements > 1024 {
                        return None;
                    }
                    let pair = placement(&e)?;
                    if e.local_name().as_ref() == b"item" {
                        items.push(pair)
                    } else {
                        objects.get_mut(&current?)?.children.push(pair);
                    }
                }
                _ => {}
            },
            Event::End(e) if e.local_name().as_ref() == b"object" => current = None,
            Event::DocType(_) => return None,
            Event::Eof => {
                complete = true;
                break;
            }
            _ => {}
        }
    }
    if !complete {
        return None;
    }
    let mut output = vec![];
    let mut pending = vec![];
    if items.is_empty() {
        let identity = scene::local(&serde_json::Value::Null)?;
        items.extend(
            objects
                .iter()
                .filter(|(_, o)| !o.faces.is_empty())
                .map(|(&id, _)| (id, identity)),
        );
        field(
            fields,
            "3MF warning",
            "No build list · displaying unplaced meshes",
        );
    }
    for (n, (id, m)) in items.into_iter().enumerate().rev() {
        pending.push((id, m, format!("{n:03}"), 0));
    }
    let mut count = 0;
    while let Some((id, m, path, depth)) = pending.pop() {
        count += 1;
        if depth > 16
            || count > 1024
            || m.iter().flatten().any(|v| !v.is_finite() || v.abs() > 1e12)
        {
            return None;
        }
        let object = objects.get(&id)?;
        field(
            fields,
            &format!("Placement · {path}"),
            &format!("Object {id} · {m:?}"),
        );
        for face in object.faces.iter().take(4000 - output.len()) {
            let tri = face.map(|v| scene::apply(&m, v));
            if tri
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 1e15)
            {
                return None;
            }
            output.push(tri);
        }
        if pending.len() + object.children.len() + count > 1024 {
            return None;
        }
        for (i, (child, t)) in object.children.iter().enumerate().rev() {
            pending.push((
                *child,
                scene::mul(&m, t),
                format!("{path}/{i:03}"),
                depth + 1,
            ));
        }
    }
    if output.len() == 4000 || face_count > 4000 {
        field(
            fields,
            "3MF preview limit",
            "Up to 4000 source and displayed triangles",
        )
    }
    field(fields, "Displayed triangles", &output.len().to_string());
    (!output.is_empty()).then_some(Plot::Mesh(output))
}

#[test]
fn assembled_instances_and_cycles() {
    let mut fields = Fields::new();
    let xml=br#"<model><object id="1"><mesh><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/><triangle v1="0" v2="1" v3="2"/></mesh></object><object id="2"><component objectid="1" transform="1 0 0 0 1 0 0 0 1 0 3 0"/></object><build><item objectid="2" transform="2 0 0 0 2 0 0 0 2 1 0 0"/></build></model>"#;
    let model = assembly(xml, &mut fields).unwrap();
    assert_eq!(model.geometry()[0][0], [1., 6., 0.]);
    assert!(fields.contains_key("Placement · 000/000"));
    assert!(assembly(
        br#"<model><object id="1"><component objectid="1"/></object><item objectid="1"/></model>"#,
        &mut Fields::new()
    )
    .is_none());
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
    board_info(text, fields);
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
        for chunk in text
            .split(prefix)
            .skip(1)
            .take(12000)
            .filter_map(expression)
        {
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

pub(super) fn off(text: &str, f: &mut Fields) -> Option<Plot> {
    let mut lines = text.lines().take(100000).filter_map(|s| {
        let row = s.split('#').next()?.trim();
        (!row.is_empty() && row.len() <= 4096).then_some(row)
    });
    let magic = lines.next()?;
    if !matches!(magic, "OFF" | "COFF") {
        return None;
    }
    let mut counts = lines.next()?.split_whitespace();
    let n = counts.next()?.parse::<usize>().ok()?;
    let faces = counts.next()?.parse::<usize>().ok()?;
    if n > 64000 || faces > 32000 {
        return None;
    }
    let mut vertices = Vec::with_capacity(n);
    for _ in 0..n {
        let mut row = lines.next()?.split_whitespace();
        let pos = [
            number(row.next()?)?,
            number(row.next()?)?,
            number(row.next()?)?,
        ];
        let color = if magic == "COFF" {
            let mut rgb = [
                number(row.next()?)?,
                number(row.next()?)?,
                number(row.next()?)?,
            ];
            if rgb.iter().all(|&n| (0.0..=1.0).contains(&n)) {
                rgb = rgb.map(|n| n * 255.)
            }
            Some(rgb)
        } else {
            None
        };
        vertices.push((pos, color));
    }
    field(f, "Vertices", &n.to_string());
    field(f, "Polygons", &faces.to_string());
    let mut tris = vec![];
    let mut colors = vec![];
    for _ in 0..faces {
        let mut row = lines.next()?.split_whitespace();
        let count = row.next()?.parse::<usize>().ok()?;
        if !(3..=256).contains(&count) {
            return None;
        }
        let mut polygon = vec![];
        for _ in 0..count {
            polygon.push(*vertices.get(row.next()?.parse::<usize>().ok()?)?);
        }
        for edge in polygon[1..].windows(2) {
            if tris.len() >= 4000 {
                return None;
            }
            let tri = [polygon[0], edge[0], edge[1]];
            tris.push(tri.map(|p| p.0));
            colors.push(if magic == "COFF" {
                let [r, g, b] = [0, 1, 2]
                    .map(|i| (tri.iter().map(|p| p.1.unwrap()[i]).sum::<f32>() / 3.) as u8);
                Some(Color32::from_rgb(r, g, b))
            } else {
                None
            });
        }
    }
    field(f, "Triangles", &tris.len().to_string());
    if magic == "COFF" {
        field(f, "Vertex colors", "Mean of triangle vertices");
    }
    (!tris.is_empty()).then(|| Plot::painted(tris, colors))
}
#[test]
fn colored_off_triangulation() {
    let mut f = Fields::new();
    let text = "COFF\n4 1 0\n0 0 0 255 0 0\n1 0 0 255 0 0\n1 1 0 255 0 0\n0 1 0 255 0 0\n4 0 1 2 3";
    let Plot::Painted(t, c) = off(text, &mut f).unwrap() else {
        panic!()
    };
    assert_eq!(t.len(), 2);
    assert_eq!(c[1], Some(Color32::RED));
    assert!(off(&text.replace("2 3", "2 8"), &mut f).is_none());
}

// Return one balanced KiCad expression. Strings can contain parentheses.
fn expression(s: &str) -> Option<&str> {
    let mut depth = 1usize;
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in s.bytes().take(65536).enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if quoted && c == b'\\' {
            escaped = true;
            continue;
        }
        if c == b'"' {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        if c == b'(' {
            depth += 1;
        }
        if c == b')' {
            depth -= 1;
            if depth == 0 {
                return s.get(..i);
            }
        }
    }
    None
}
fn board_info(text: &str, f: &mut Fields) {
    let quoted = |s: &str| {
        s.trim_start()
            .strip_prefix('"')?
            .split_once('"')
            .map(|v| v.0.chars().take(80).collect::<String>())
    };
    for item in text
        .split("(footprint ")
        .skip(1)
        .take(512)
        .filter_map(expression)
    {
        let Some(reference) = item
            .split_once("(property \"Reference\"")
            .and_then(|p| quoted(p.1))
            .or_else(|| {
                item.split_once("(fp_text reference ")
                    .and_then(|p| quoted(p.1))
            })
        else {
            continue;
        };
        if let Some(pos) = xy(item.split("(property").next().unwrap_or(""), "(at ") {
            field(
                f,
                &format!("Placement · {reference}"),
                &format!("{}, {} mm", pos[0], pos[1]),
            );
        }
        for pad in item.split("(pad ").skip(1).take(256).filter_map(expression) {
            if let (Some(pin), Some(net)) = (
                quoted(pad),
                pad.split_once("(net ").and_then(|p| p.1.split_once(')')),
            ) {
                field(f, &format!("Connection · {reference}/{pin}"), net.0);
            }
        }
    }
    let mut outlines = Vec::new();
    let mut min = [f32::MAX; 2];
    let mut max = [f32::MIN; 2];
    for tag in ["(gr_line ", "(gr_rect "] {
        for item in text.split(tag).skip(1).take(4096).filter_map(expression) {
            if !item.contains("(layer \"Edge.Cuts\")") && !item.contains("(layer Edge.Cuts)") {
                continue;
            }
            let (Some(a), Some(b)) = (xy(item, "(start "), xy(item, "(end ")) else {
                continue;
            };
            for p in [a, b] {
                for i in 0..2 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
            let mut ends = [format!("{a:?}"), format!("{b:?}")];
            ends.sort();
            outlines.push(format!("{tag}{ends:?}"));
        }
    }
    if !outlines.is_empty() {
        outlines.sort();
        field(
            f,
            "Board line/rectangle extent",
            &format!("{:.3} × {:.3} mm", max[0] - min[0], max[1] - min[1]),
        );
        field(
            f,
            "Board line/rectangle outline",
            &format!("{:x}", Sha256::digest(outlines.join("\n"))),
        );
    }
}
#[test]
fn pcb_placement_pads_and_outline() {
    let mut f = Fields::new();
    board_info(
        r#"(footprint "part" (at 1 2) (property "Reference" "R1") (pad "1" smd (net 2 "GND")))
    (gr_rect (start 0 0) (end 25 10) (layer "Edge.Cuts"))"#,
        &mut f,
    );
    assert_eq!(f["Placement · R1"], "1, 2 mm");
    assert_eq!(f["Connection · R1/1"], "2 \"GND\"");
    assert_eq!(f["Board line/rectangle extent"], "25.000 × 10.000 mm");
}

pub(super) fn amf(text: &str, f: &mut Fields) -> Option<Plot> {
    let mut reader = Reader::from_str(text);
    let mut vertices = vec![];
    let mut faces = vec![];
    let mut point = [None; 3];
    let mut tri = [None; 3];
    let mut seen = false;
    for _ in 0..100000 {
        match reader.read_event().ok()? {
            Event::Start(e) => match e.local_name().as_ref() {
                b"amf" => {
                    seen = true;
                    field(
                        f,
                        "Units",
                        &attribute(&e, b"unit").unwrap_or_else(|| "millimeter".into()),
                    );
                }
                b"object" => vertices.clear(),
                b"vertex" => point = [None; 3],
                b"triangle" => tri = [None; 3],
                b"x" | b"y" | b"z" => {
                    let i = usize::from(e.local_name().as_ref()[0] - b'x');
                    point[i] = Some(number(&reader.read_text(e.name()).ok()?.decode().ok()?)?);
                }
                b"v1" | b"v2" | b"v3" => {
                    let i = usize::from(e.local_name().as_ref()[1] - b'1');
                    let n = reader
                        .read_text(e.name())
                        .ok()?
                        .decode()
                        .ok()?
                        .trim()
                        .parse::<usize>()
                        .ok()?;
                    tri[i] = Some(*vertices.get(n)?);
                }
                b"constellation" => field(
                    f,
                    "AMF limitation",
                    "Raw objects only · instance transforms omitted",
                ),
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                b"vertex" => vertices.push([point[0]?, point[1]?, point[2]?]),
                b"triangle" => {
                    faces.push([tri[0]?, tri[1]?, tri[2]?]);
                    if faces.len() == 4000 {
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
    (seen && !faces.is_empty()).then_some(Plot::Mesh(faces))
}
#[test]
fn amf_vertex_indices() {
    let xml="<amf><object><mesh><vertices><vertex><coordinates><x>1</x><y>2</y><z>3</z></coordinates></vertex></vertices><volume><triangle><v1>0</v1><v2>0</v2><v3>0</v3></triangle></volume></mesh></object></amf>";
    assert_eq!(
        amf(xml, &mut Fields::new()).unwrap().geometry()[0][0],
        [1., 2., 3.]
    );
    assert!(amf(&xml.replace("<v2>0", "<v2>1"), &mut Fields::new()).is_none());
}
