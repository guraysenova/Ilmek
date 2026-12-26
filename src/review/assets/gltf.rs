//! Static glTF 2.0 scene with base colors. Skinning is not evaluated.
use super::*;
use plot::Plot;
use serde_json::Value;

fn u32le(bytes: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize)
}
fn chunk<'a>(buf: &'a [u8], kind: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    if buf.get(4..8)? != kind {
        return None;
    }
    let end = 8usize.checked_add(u32le(buf)?)?;
    Some((buf.get(8..end)?, buf.get(end..)?))
}
pub(super) fn container(data: &[u8]) -> Option<(Value, &[u8])> {
    if !data.starts_with(b"glTF")
        || u32le(data.get(4..)?)? != 2
        || u32le(data.get(8..)?)? != data.len()
    {
        return None;
    }
    let (json, rest) = chunk(data.get(12..)?, b"JSON")?;
    if json.len() > 2 * 1024 * 1024 {
        return None;
    }
    let (bin, _) = chunk(rest, b"BIN\0")?;
    Some((serde_json::from_slice(json).ok()?, bin))
}
fn number(v: &Value) -> Option<usize> {
    v.as_u64()?.try_into().ok()
}
fn offset(v: &Value) -> Option<usize> {
    if v.is_null() {
        Some(0)
    } else {
        number(v)
    }
}
pub(super) struct Access<'a> {
    bytes: &'a [u8],
    pub(super) count: usize,
    stride: usize,
    width: usize,
}
impl<'a> Access<'a> {
    pub(super) fn new(json: &Value, buffer: &'a [u8], id: &Value, position: u8) -> Option<Self> {
        let acc = json["accessors"].get(number(id)?)?;
        if acc.get("sparse").is_some() {
            return None;
        }
        let view = json["bufferViews"].get(number(&acc["bufferView"])?)?;
        if number(&view["buffer"])? != 0 {
            return None;
        }
        let width = match (
            position,
            acc["type"].as_str()?,
            number(&acc["componentType"])?,
        ) {
            (1, "VEC3", 5126) => 12,
            (3, "SCALAR", 5126) => 4,
            (4, "VEC4", 5126) => 16,
            (2, "VEC2", 5126) => 8,
            (0, "SCALAR", 5121) => 1,
            (0, "SCALAR", 5123) => 2,
            (0, "SCALAR", 5125) => 4,
            _ => return None,
        };
        let bytes = buffer
            .get(offset(&view["byteOffset"])?..)?
            .get(..number(&view["byteLength"])?)?
            .get(offset(&acc["byteOffset"])?..)?;
        let stride = number(&view["byteStride"]).unwrap_or(width);
        let count = number(&acc["count"])?;
        if stride < width
            || count == 0
            || (count - 1).checked_mul(stride)?.checked_add(width)? > bytes.len()
        {
            return None;
        }
        Some(Self {
            bytes,
            count,
            stride,
            width,
        })
    }
    pub(super) fn at(&self, i: usize) -> Option<&[u8]> {
        if i >= self.count {
            return None;
        }
        self.bytes.get(i * self.stride..)?.get(..self.width)
    }
    fn index(&self, i: usize) -> Option<usize> {
        match self.at(i)? {
            [v] => Some(*v as usize),
            [a, b] => Some(u16::from_le_bytes([*a, *b]) as usize),
            bytes => u32le(bytes),
        }
    }
}
pub(super) fn mesh(
    root: &Path,
    src: &Source,
    json: &Value,
    bin: Option<&[u8]>,
    fields: &mut Fields,
) -> Option<Plot> {
    inventory(json, fields);
    let meshes = json["meshes"].as_array()?;
    fields.insert("Mesh count".into(), meshes.len().to_string());
    let desc = &json["buffers"][0];
    let external;
    let data = if let Some(uri) = desc["uri"].as_str() {
        external = if uri.starts_with("data:") {
            scene::embedded(uri)?
        } else if uri.len() <= 512 {
            src.related(uri)?.bytes(root, 8).ok()?
        } else {
            return None;
        };
        external.as_slice()
    } else {
        bin?
    };
    let data = data.get(..number(&desc["byteLength"])?)?;
    let mut triangles = vec![];
    let mut skipped = 0;

    let mut colors = vec![];
    let mut mapping = uv::Mapping::default();
    let mut requested = BTreeSet::new();
    let mut vertex_total = 0usize;
    let mut index_total = 0usize;
    let mut primitive_total = 0usize;
    let instances = scene::instances(json, fields)?;
    for (primitive, transform) in instances
        .iter()
        .flat_map(|(m, t)| {
            m["primitives"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |p| (p, t))
        })
        .take(1024)
    {
        let color = scene::tint(json, primitive);
        let before = triangles.len();
        if triangles.len() == 4000 {
            break;
        }
        let result = (|| {
            if number(&primitive["mode"]).unwrap_or(4) != 4
                || primitive["extensions"]
                    .get("KHR_draco_mesh_compression")
                    .is_some()
            {
                return None;
            }
            let vertices = Access::new(json, data, &primitive["attributes"]["POSITION"], 1)?;
            let indices = if let Some(id) = primitive.get("indices") {
                Some(Access::new(json, data, id, 0)?)
            } else {
                None
            };
            let count = indices.as_ref().map_or(vertices.count, |v| v.count);
            vertex_total += vertices.count;
            index_total += indices.as_ref().map_or(0, |v| v.count);
            primitive_total += 1;
            let material = number(&primitive["material"]);
            let mat = material
                .and_then(|i| json["materials"].get(i))
                .unwrap_or(&Value::Null);
            let name = material
                .map(|i| {
                    format!(
                        "{} · {}",
                        i,
                        mat["name"]
                            .as_str()
                            .unwrap_or("Material")
                            .chars()
                            .take(80)
                            .collect::<String>()
                    )
                })
                .unwrap_or_default();
            let mat_id = mapping.material(&name);
            let tex = &mat["pbrMetallicRoughness"]["baseColorTexture"];
            let attr = format!("TEXCOORD_{}", number(&tex["texCoord"]).unwrap_or(0));
            let coords = Access::new(json, data, &primitive["attributes"][attr.as_str()], 2);
            if coords.is_some()
                && tex.is_object()
                && requested.len() < 12
                && requested.insert(mat_id)
            {
                let load = || -> Option<Vec<u8>> {
                    let source = number(&json["textures"].get(number(&tex["index"])?)?["source"])?;
                    let image = json["images"].get(source)?;
                    if let Some(uri) = image["uri"].as_str() {
                        if let Some(payload) = uri
                            .strip_prefix("data:image/png;base64,")
                            .or_else(|| uri.strip_prefix("data:image/jpeg;base64,"))
                        {
                            return scene::base64(payload);
                        }
                        if uri.len() > 512 {
                            return None;
                        }
                        return src.related(uri)?.bytes(root, 4).ok();
                    }
                    let v = json["bufferViews"].get(number(&image["bufferView"])?)?;
                    let n = number(&v["byteLength"])?;
                    if number(&v["buffer"])? != 0 || n > 4194304 {
                        return None;
                    }
                    Some(data.get(offset(&v["byteOffset"])?..)?.get(..n)?.to_vec())
                };
                if load()
                    .and_then(|bytes| mapping.decode(mat_id, bytes, "base color", &name, fields))
                    .is_none()
                {
                    formats::field(
                        fields,
                        &format!("Texture · {name}"),
                        "Missing, unsupported or over texture limit",
                    )
                }
            }
            for i in 0..(count / 3).min(4000 - triangles.len()) {
                let mut tri = [[0.; 3]; 3];
                let mut uv = Some([egui::Pos2::ZERO; 3]);
                for (j, pt) in tri.iter_mut().enumerate() {
                    let k = i * 3 + j;
                    let id = if let Some(ids) = &indices {
                        ids.index(k)?
                    } else {
                        k
                    };
                    let bytes = vertices.at(id)?;
                    uv = uv.and_then(|mut set| {
                        let b = coords.as_ref()?.at(id)?;
                        let u = f32::from_le_bytes(b[..4].try_into().ok()?);
                        let v = f32::from_le_bytes(b[4..8].try_into().ok()?);
                        if !u.is_finite() || !v.is_finite() || u.abs() > 1024. || v.abs() > 1024. {
                            return None;
                        }
                        set[j] = egui::pos2(u, v);
                        Some(set)
                    });
                    for (x, b) in pt.iter_mut().zip(bytes.chunks_exact(4)) {
                        *x = f32::from_le_bytes(b.try_into().ok()?);
                        if !x.is_finite() || x.abs() > 1e15 {
                            return None;
                        }
                    }
                }
                let tri = tri.map(|p| scene::apply(transform, p));
                if tri
                    .iter()
                    .flatten()
                    .any(|x| !x.is_finite() || x.abs() > 1e15)
                {
                    return None;
                }
                triangles.push(tri);
                colors.push(color);
                mapping.coords.push(uv);
                mapping.materials.push(mat_id);
            }
            Some(())
        })();
        if result.is_none() {
            triangles.truncate(before);
            colors.truncate(before);
            mapping.coords.truncate(before);
            mapping.materials.truncate(before);
            skipped += 1
        }
    }
    fields.insert("Skipped primitives".into(), skipped.to_string());
    fields.insert("Displayed triangles".into(), triangles.len().to_string());
    fields.insert(
        "Geometry".into(),
        "Static pose · first buffer · no skinning".into(),
    );
    formats::field(fields, "Primitive count", &primitive_total.to_string());
    formats::field(fields, "Referenced vertices", &vertex_total.to_string());
    formats::field(fields, "Referenced indices", &index_total.to_string());
    if mapping.coords.iter().any(Option::is_some) {
        for (i, uv) in mapping.coords.iter().enumerate().take(512) {
            formats::field(fields, &format!("Triangle UV {i:04}"), &format!("{uv:?}"))
        }
        return Some(Plot::Mapped(triangles, colors, mapping));
    }
    if triangles.is_empty() {
        None
    } else {
        Some(Plot::painted(triangles, colors))
    }
}
#[test]
fn indexed_triangle() {
    let mut data = Vec::new();
    for n in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
        data.extend(n.to_le_bytes())
    }
    data.extend([2, 1, 0]);
    let json = serde_json::json!({"buffers":[{"byteLength":39}],"bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteLength":3,"byteOffset":36}],"accessors":[{"bufferView":0,"type":"VEC3","componentType":5126,"count":3},{"bufferView":1,"type":"SCALAR","componentType":5121,"count":3}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}]});
    let mut bytes = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
    let mut body = json.to_string().into_bytes();
    while body.len() % 4 != 0 {
        body.push(b' ')
    }
    data.push(0);
    for (id, payload) in [(b"JSON", body), (b"BIN\0", data)] {
        bytes.extend((payload.len() as u32).to_le_bytes());
        bytes.extend(id);
        bytes.extend(payload)
    }
    let len = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&len.to_le_bytes());
    let (doc, bin) = container(&bytes).unwrap();
    let Plot::Mesh(v) = mesh(
        Path::new("."),
        &Source::Absent,
        &doc,
        Some(bin),
        &mut Fields::new(),
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(v[0][0], [0., 1., 0.]);
    for i in 0..bytes.len() {
        assert!(container(&bytes[..i]).is_none())
    }
}

// Preserve declaration metadata even when geometry or animation buffers are unavailable.
fn inventory(doc: &Value, fields: &mut Fields) {
    use formats::field;
    let array = |key: &str| doc[key].as_array().map(Vec::as_slice).unwrap_or_default();
    for key in [
        "meshes",
        "textures",
        "materials",
        "images",
        "animations",
        "skins",
        "nodes",
    ] {
        let items = array(key);
        field(fields, &format!("Count · {key}"), &items.len().to_string());
        for (i, item) in items.iter().take(256).enumerate() {
            let name = item["name"].as_str().unwrap_or("Unnamed");
            field(fields, &format!("{key} · {i:03}"), name);
        }
    }
    let mut channels = 512;
    for (i, clip) in array("animations").iter().take(128).enumerate() {
        let mut span = (f64::INFINITY, f64::NEG_INFINITY);
        for (j, channel) in clip["channels"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if channels == 0 {
                field(fields, "Animation limit", "Showing 512 channels");
                return;
            }
            channels -= 1;
            let Some(sampler) = number(&channel["sampler"]).and_then(|n| clip["samplers"].get(n))
            else {
                continue;
            };
            let Some(times) = number(&sampler["input"]).and_then(|n| array("accessors").get(n))
            else {
                continue;
            };
            if let (Some(min), Some(max)) = (times["min"][0].as_f64(), times["max"][0].as_f64()) {
                if min >= 0. && max >= min {
                    span = (span.0.min(min), span.1.max(max))
                }
            }
            let target = &channel["target"];
            field(
                fields,
                &format!("Clip {i:03} · channel {j:03}"),
                &format!(
                    "node {:?} · {} · {} keys · {}",
                    target["node"].as_u64(),
                    target["path"].as_str().unwrap_or("?"),
                    times["count"].as_u64().unwrap_or(0),
                    sampler["interpolation"].as_str().unwrap_or("LINEAR")
                ),
            );
        }
        if span.0 <= span.1 {
            field(
                fields,
                &format!("Clip {i:03} · declared time span"),
                &format!("{:.3} s", span.1 - span.0),
            );
        }
    }
    let mut remaining = 512;
    for (i, skin) in array("skins").iter().take(128).enumerate() {
        for (j, joint) in skin["joints"].as_array().into_iter().flatten().enumerate() {
            if remaining == 0 {
                return;
            }
            remaining -= 1;
            if let Some(id) = number(joint) {
                let name = array("nodes")
                    .get(id)
                    .and_then(|n| n["name"].as_str())
                    .unwrap_or("Unnamed");
                field(
                    fields,
                    &format!("Skin {i:03} · joint {j:03}"),
                    &format!("node {id} · {name}"),
                );
            }
        }
    }
}
#[test]
fn clips_and_skin_without_playback() {
    let mut fields = Fields::new();
    inventory(
        &serde_json::json!({"nodes":[{"name":"root"}],"skins":[{"joints":[0]}],
        "accessors":[{"count":4,"min":[1.0],"max":[3.5]}],
        "animations":[{"samplers":[{"input":0}],"channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}}]}]}),
        &mut fields,
    );
    assert_eq!(fields["Clip 000 · declared time span"], "2.500 s");
    assert!(fields["Clip 000 · channel 000"].contains("4 keys"));
    assert!(fields["Skin 000 · joint 000"].contains("root"));
}
