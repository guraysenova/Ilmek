//! Column-major affine transforms for the selected glTF scene.
use super::*;
use serde_json::Value;
pub(super) type Mat = [[f32; 4]; 4];
const ID: Mat = [
    [1., 0., 0., 0.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];
fn array<const N: usize>(v: &Value, mut fallback: [f32; N]) -> Option<[f32; N]> {
    if v.is_null() {
        return Some(fallback);
    }
    let values = v.as_array()?;
    if values.len() != N {
        return None;
    }
    for (n, v) in fallback.iter_mut().zip(values) {
        *n = v.as_f64()? as f32;
        if !n.is_finite() {
            return None;
        }
    }
    Some(fallback)
}
pub(super) fn local(v: &Value) -> Option<Mat> {
    if let Some(m) = v.get("matrix") {
        let data = array(m, [0.; 16])?;
        return Some(std::array::from_fn(|i| {
            std::array::from_fn(|j| data[4 * i + j])
        }));
    }
    let [x, y, z, w] = array(&v["rotation"], [0., 0., 0., 1.])?;
    let [a, b, c] = array(&v["translation"], [0.; 3])?;
    let scale = array(&v["scale"], [1.; 3])?;
    let mut m = [
        [
            1. - 2. * (y * y + z * z),
            2. * (x * y + w * z),
            2. * (x * z - w * y),
            0.,
        ],
        [
            2. * (x * y - w * z),
            1. - 2. * (x * x + z * z),
            2. * (y * z + w * x),
            0.,
        ],
        [
            2. * (x * z + w * y),
            2. * (y * z - w * x),
            1. - 2. * (x * x + y * y),
            0.,
        ],
        [a, b, c, 1.],
    ];
    for i in 0..3 {
        for n in &mut m[i] {
            *n *= scale[i]
        }
    }
    Some(m)
}
pub(super) fn mul(a: &Mat, b: &Mat) -> Mat {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[k][j] * b[i][k]).sum()))
}
pub(super) fn apply(m: &Mat, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|j| m[3][j] + (0..3).map(|i| m[i][j] * p[i]).sum::<f32>())
}
pub(super) fn instances<'a>(
    doc: &'a Value,
    fields: &mut Fields,
) -> Option<Vec<(&'a Value, Mat, &'a Value)>> {
    let meshes = doc["meshes"].as_array()?;
    for key in [
        "materials",
        "animations",
        "nodes",
        "skins",
        "textures",
        "scenes",
    ] {
        if let Some(items) = doc[key].as_array() {
            formats::field(fields, &format!("Count · {key}"), &items.len().to_string())
        }
    }
    let Some(scenes) = doc["scenes"].as_array() else {
        return Some(
            meshes
                .iter()
                .take(1024)
                .map(|m| (m, ID, &m["weights"]))
                .collect(),
        );
    };
    let scene = scenes.get(usize::try_from(doc["scene"].as_u64().unwrap_or(0)).ok()?)?;
    let nodes = doc["nodes"].as_array()?;
    let mut stack = vec![];
    let mut visited = BTreeSet::new();
    let mut out = vec![];
    let push =
        |stack: &mut Vec<(usize, Mat, usize)>, list: &Value, m: Mat, depth: usize| -> Option<()> {
            if let Some(children) = list.as_array() {
                if depth > 64 || stack.len() + children.len() > 4096 {
                    return None;
                }
                for child in children.iter().rev() {
                    stack.push((child.as_u64()?.try_into().ok()?, m, depth))
                }
            }
            Some(())
        };
    push(&mut stack, &scene["nodes"], ID, 0)?;
    while let Some((id, parent, depth)) = stack.pop() {
        if !visited.insert(id) || visited.len() > 4096 {
            return None;
        }
        let node = nodes.get(id)?;
        let world = mul(&parent, &local(node)?);
        formats::field(
            fields,
            &format!("Hierarchy · node {id:04}"),
            &format!(
                "depth {depth} · {} · mesh {} · children {:?}",
                node["name"]
                    .as_str()
                    .unwrap_or("Unnamed")
                    .chars()
                    .take(100)
                    .collect::<String>(),
                node["mesh"]
                    .as_u64()
                    .map_or_else(|| "none".into(), |n| n.to_string()),
                node["children"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .take(24)
                    .collect::<Vec<_>>()
            ),
        );
        formats::field(
            fields,
            &format!("World transform · node {id:04}"),
            &format!("{world:?}"),
        );
        if !world.iter().flatten().all(|x| x.is_finite()) {
            return None;
        }
        formats::field(
            fields,
            &format!("World position · node {id}"),
            &format!("{:?}", apply(&world, [0.; 3])),
        );
        if let Some(i) = node["mesh"].as_u64() {
            let mesh = meshes.get(usize::try_from(i).ok()?)?;
            out.push((mesh, world, node.get("weights").unwrap_or(&mesh["weights"])))
        }
        push(&mut stack, &node["children"], world, depth + 1)?;
    }
    Some(out)
}
pub(super) fn tint(doc: &Value, primitive: &Value) -> Option<Color32> {
    let id = usize::try_from(primitive["material"].as_u64()?).ok()?;
    let m = doc["materials"].get(id)?;
    let [r, g, b, _] = array(&m["pbrMetallicRoughness"]["baseColorFactor"], [1.; 4])?;
    Some(linear([r, g, b]))
}
pub(super) fn linear(rgb: [f32; 3]) -> Color32 {
    let [r, g, b] = rgb.map(|c| (255. * c.clamp(0., 1.).powf(1. / 2.2)).round() as u8);
    Color32::from_rgb(r, g, b)
}
pub(super) fn embedded(uri: &str) -> Option<Vec<u8>> {
    let (kind, body) = uri.split_once(',')?;
    if !matches!(
        kind,
        "data:application/octet-stream;base64" | "data:application/gltf-buffer;base64"
    ) || body.len() > 3 * 1024 * 1024
        || body.len() % 4 != 0
    {
        return None;
    }
    base64(body)
}
pub(super) fn base64(body: &str) -> Option<Vec<u8>> {
    if body.len() % 4 != 0 || body.len() > 3 * 1024 * 1024 {
        return None;
    }
    let mut output = Vec::with_capacity(body.len() / 4 * 3);
    let mut bits = 0u32;
    let mut n = 0;
    let trimmed = body.trim_end_matches('=');
    if body.len() - trimmed.len() > 2 {
        return None;
    }
    for b in trimmed.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(val);
        n += 6;
        if n >= 8 {
            n -= 8;
            output.push((bits >> n) as u8)
        }
    }
    (bits & ((1 << n) - 1) == 0).then_some(output)
}
#[test]
fn hierarchy_and_cycles() {
    let mut doc = serde_json::json!({"scenes":[{"nodes":[0]}],"nodes":[{"children":[1],"translation":[1,2,3]},{"mesh":0,"scale":[2,3,4]}],"meshes":[{}]});
    let mut fields = Fields::new();
    assert_eq!(
        apply(&instances(&doc, &mut fields).unwrap()[0].1, [1.; 3]),
        [3., 5., 7.]
    );
    doc["nodes"][1]["children"] = serde_json::json!([0]);
    assert!(instances(&doc, &mut fields).is_none());
    assert_eq!(
        embedded("data:application/octet-stream;base64,AQIDBA==").unwrap(),
        [1, 2, 3, 4]
    );
    assert!(embedded("data:application/octet-stream;base64,%%%%").is_none());
}
