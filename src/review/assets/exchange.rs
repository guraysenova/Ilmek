//! Inspect selected polygon arrays without evaluating an external scene.
use super::*;
use formats::field;
type Point = [f32; 3];
fn values<T: std::str::FromStr>(s: &str, max: usize) -> Option<Vec<T>> {
    let v = s
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')'))
        .filter(|s| !s.is_empty())
        .take(max + 1)
        .map(str::parse)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    (v.len() <= max).then_some(v)
}
fn points(s: &str) -> Option<Vec<Point>> {
    let v = values::<f32>(s, 120000)?;
    if v.len() % 3 != 0 || v.iter().any(|x| !x.is_finite() || x.abs() > 1e12) {
        return None;
    }
    Some(v.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect())
}
fn emit(out: &mut Vec<[Point; 3]>, v: &[Point], idx: &[usize], counts: &[usize]) -> Option<()> {
    let mut at = 0;
    for &n in counts {
        if !(3..=256).contains(&n) {
            return None;
        }
        let face = idx.get(at..)?.get(..n)?;
        for i in 2..n {
            if out.len() >= 40000 {
                return None;
            }
            out.push([*v.get(face[0])?, *v.get(face[i - 1])?, *v.get(face[i])?]);
        }
        at += n;
    }
    (at == idx.len()).then_some(())
}
fn bracket<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    Some(s.split_once(k)?.1.split_once('[')?.1.split_once(']')?.0)
}
fn fbx_array<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    let s = s.split_once(k)?.1;
    Some(s.split_once("a:")?.1.split_once('}')?.0)
}
fn collada(s: &str, out: &mut Vec<[Point; 3]>) -> Option<()> {
    use quick_xml::{events::Event, Reader};
    let mut r = Reader::from_str(s);
    let mut pos = BTreeMap::new();
    let mut aliases = BTreeMap::new();
    let mut current = String::new();
    let mut source = String::new();
    let mut triangles = false;
    let mut stride = 0;
    let mut offset = 0;
    let mut capture = 0;
    for _ in 0..100000 {
        match r.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => {
                let attr = |k: &[u8]| {
                    e.attributes()
                        .take(12)
                        .flatten()
                        .find(|a| a.key.as_ref() == k)
                        .filter(|a| a.value.len() < 200)
                        .map(|a| {
                            String::from_utf8_lossy(&a.value)
                                .trim_start_matches('#')
                                .to_owned()
                        })
                };
                match e.local_name().as_ref() {
                    b"source" | b"vertices" => current = attr(b"id")?,
                    b"float_array" => capture = 1,
                    b"triangles" => {
                        triangles = true;
                        stride = 0;
                        source.clear()
                    }
                    b"input" if triangles => {
                        let n = attr(b"offset")
                            .unwrap_or_else(|| "0".into())
                            .parse::<usize>()
                            .ok()?;
                        if n > 31 {
                            return None;
                        }
                        stride = stride.max(n + 1);
                        if attr(b"semantic")? == "VERTEX" {
                            source = attr(b"source")?;
                            offset = n
                        }
                    }
                    b"input" if attr(b"semantic").as_deref() == Some("POSITION") => {
                        aliases.insert(current.clone(), attr(b"source")?);
                    }
                    b"p" if triangles => capture = 2,
                    _ => (),
                }
            }
            Event::Text(t) if capture == 1 => {
                if let Some(v) = points(&t.decode().ok()?) {
                    pos.insert(current.clone(), v);
                }
            }
            Event::Text(t) if capture == 2 => {
                let v = pos.get(aliases.get(&source)?)?;
                let idx = values::<usize>(&t.decode().ok()?, 360000)?;
                if stride == 0 || idx.len() % (stride * 3) != 0 {
                    return None;
                }
                let indices = idx
                    .into_iter()
                    .skip(offset)
                    .step_by(stride)
                    .collect::<Vec<_>>();
                emit(out, v, &indices, &vec![3; indices.len() / 3])?;
            }
            Event::End(e) => {
                capture = 0;
                if e.local_name().as_ref() == b"triangles" {
                    triangles = false
                }
            }
            Event::DocType(_) => return None,
            Event::Eof => return Some(()),
            _ => (),
        }
    }
    None
}
pub(super) fn model(data: &[u8], ext: &str, f: &mut Fields) -> Option<plot::Plot> {
    if ext == "usdz" {
        formats::zip_entries(data, f);
        let name = f
            .keys()
            .filter_map(|k| k.strip_prefix("Entry · "))
            .filter(|n| {
                archive::safe(n)
                    && (n.ends_with(".usda") || n.ends_with(".usd") || n.ends_with(".usdc"))
            })
            .min_by_key(|n| !n.ends_with(".usda"))?
            .to_owned();
        let bytes = composite::member(data, name.as_bytes(), 2 * 1024 * 1024)?;
        field(f, "USD layer", &name);
        if bytes.starts_with(b"PXR-USDC") {
            return Some(containers::inspect(&bytes, "usdc", f));
        }
        return model(&bytes, "usda", f);
    }
    if data.len() > 2 * 1024 * 1024 {
        return None;
    }
    let s = std::str::from_utf8(data).ok()?;
    let mut tris = vec![];
    match ext {
        "dae" => collada(s, &mut tris)?,
        "fbx" => {
            for mesh in s.split("Geometry:").skip(1).take(128) {
                if !mesh.contains("Vertices:") {
                    continue;
                }
                let p = points(fbx_array(mesh, "Vertices:")?)?;
                let mut idx = vec![];
                let mut counts = vec![];
                let mut n = 0;
                for i in values::<i32>(fbx_array(mesh, "PolygonVertexIndex:")?, 120000)? {
                    n += 1;
                    if i < 0 {
                        idx.push((!i) as usize);
                        counts.push(n);
                        n = 0
                    } else {
                        idx.push(i as usize)
                    }
                }
                emit(&mut tris, &p, &idx, &counts)?;
            }
        }
        _ if s.trim_start().starts_with("#usda") => {
            for (i, m) in s.split("def Mesh").skip(1).take(128).enumerate() {
                let p = points(bracket(m, "point3f[] points")?)?;
                let idx = values(bracket(m, "faceVertexIndices")?, 120000)?;
                let counts = values(bracket(m, "faceVertexCounts")?, 40000)?;
                emit(&mut tris, &p, &idx, &counts)?;
                field(
                    f,
                    &format!("Mesh {i:03}"),
                    m.split('"').nth(1).unwrap_or("Unnamed"),
                );
            }
        }
        _ => return None,
    }
    field(
        f,
        "Geometry subset",
        "Local coordinates · polygon fans · no scene transforms, rigs or external layers",
    );
    (!tris.is_empty()).then_some(plot::Plot::Mesh(tris))
}
#[test]
fn indexed_formats() {
    for (ext,text) in [
        ("usda",r#"#usda 1.0
def Mesh "part" { int[] faceVertexCounts = [3]
int[] faceVertexIndices = [0,1,2]
point3f[] points = [(0,0,0),(1,0,0),(0,1,0)] }"#),
        ("fbx","Geometry: 1 { Vertices: *9 { a:0,0,0,1,0,0,0,1,0 } PolygonVertexIndex: *3 {a:0,1,-3} }"),
        ("dae",r##"<mesh><source id="pos"><float_array>0 0 0 1 0 0 0 1 0</float_array></source><vertices id="v"><input semantic="POSITION" source="#pos"/></vertices><triangles><input semantic="VERTEX" source="#v" offset="0"/><p>0 1 2</p></triangles></mesh>"##)
    ]{
        let plot=model(text.as_bytes(),ext,&mut Fields::new()).unwrap();
        assert_eq!(plot.geometry().len(),1);
        assert_eq!(plot.geometry()[0][2],[0.,1.,0.]);
    }
    assert!(emit(&mut vec![], &[[0.; 3]], &[0, 0, 1], &[3]).is_none());
}
