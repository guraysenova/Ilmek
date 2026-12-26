use super::*;
use formats::field;
use plot::Plot;
pub(super) fn developer(text: &str, ext: &str, fields: &mut Fields) -> Option<Plot> {
    let mut scope = String::new();
    let mut parents = Vec::new();
    let mut events = BTreeMap::new();
    let mut vertices = vec![];
    let mut triangles = vec![];
    let mut ply_header = true;
    let mut remaining = 0usize;
    for (i, line) in text.lines().take(60000).enumerate() {
        if fields.len() >= 4095 {
            field(fields, "Limit", "Only the first 4095 properties are shown");
            break;
        }
        let s = line.trim();
        if s.is_empty() || s.len() > 4096 {
            continue;
        }
        let mut words = s.split_whitespace();
        let key = words.next()?;
        match ext {
            "proto" => {
                if matches!(key, "message" | "service" | "enum") {
                    if parents.len() >= 32 {
                        break;
                    }
                    let ident = words.next().unwrap_or("").trim_end_matches('{');
                    if ident.len() > 128 {
                        break;
                    }
                    parents.push(scope.clone());
                    scope = if scope.is_empty() {
                        ident.into()
                    } else {
                        format!("{scope}.{ident}")
                    };
                    field(fields, &format!("{key} {scope}"), "Declared");
                    if s.contains('}') {
                        scope = parents.pop().unwrap_or_default()
                    }
                } else if s.starts_with('}') {
                    scope = parents.pop().unwrap_or_default()
                } else if let Some((lhs, rhs)) = s.split_once('=') {
                    let number = rhs.trim().split([' ', ';', '[']).next()?;
                    if number.parse::<i64>().is_ok() {
                        field(fields, &format!("{scope} · #{number}"), lhs.trim())
                    }
                } else if key == "rpc" {
                    field(fields, &format!("{scope} · {}", words.next()?), s)
                }
            }
            "glsl" | "vert" | "frag" | "hlsl" | "shader" | "wgsl" | "gdshader" => {
                if matches!(
                    key,
                    "uniform"
                        | "in"
                        | "out"
                        | "attribute"
                        | "varying"
                        | "const"
                        | "sampler"
                        | "cbuffer"
                        | "#include"
                        | "#define"
                        | "fn"
                        | "var"
                ) || key.starts_with("layout")
                    || key.starts_with('@')
                {
                    let name = s
                        .split([';', '=', ':', '('])
                        .next()?
                        .split_whitespace()
                        .last()
                        .unwrap_or(key);
                    field(fields, &format!("{key} · {name} · {i}"), s);
                }
            }
            "tscn" | "tres" | "ini" | "cfg" | "qml" | "css" | "unity" | "prefab" | "mat" => {
                if s.starts_with('[') || s.ends_with('{') || s.starts_with("--- !u!") {
                    scope = s.to_owned();
                    field(fields, &format!("Group {i:05}"), s)
                } else if let Some((k, v)) = s.split_once(['=', ':']) {
                    field(fields, &format!("{scope}/{}", k.trim()), v.trim())
                }
            }
            "log" | "jsonl" | "ndjson" => {
                let event = if ext != "log" {
                    serde_json::from_str::<serde_json::Value>(s).ok()
                } else {
                    None
                };
                let level = event
                    .as_ref()
                    .and_then(|v| v["level"].as_str())
                    .unwrap_or_else(|| {
                        s.split_whitespace()
                            .find(|v| matches!(*v, "ERROR" | "WARN" | "INFO" | "DEBUG" | "TRACE"))
                            .unwrap_or("Other")
                    });
                *events
                    .entry(level.chars().take(48).collect::<String>())
                    .or_insert(0usize) += 1;
                if i < 2048 {
                    field(fields, &format!("Event {i:05}"), s)
                }
            }
            "srt" | "vtt" => {
                if s.contains("-->") {
                    scope = s.to_owned();
                    field(fields, &format!("Cue {i:05}"), s)
                } else if !scope.is_empty() && s.parse::<usize>().is_err() {
                    field(fields, &format!("Text {i:05} · {scope}"), s)
                }
            }
            "stl" if key == "vertex" && triangles.len() < 4000 => {
                vertices.push(point(words)?);
                if vertices.len() == 3 {
                    triangles.push([vertices[0], vertices[1], vertices[2]]);
                    vertices.clear()
                }
            }
            "ply" => {
                if ply_header {
                    if s.starts_with("format ") && !s.starts_with("format ascii ") {
                        return None;
                    }
                    if let Some(n) = s.strip_prefix("element vertex ") {
                        remaining = n.parse().ok()?;
                        if remaining > 60000 {
                            return None;
                        }
                    }
                    if s == "end_header" {
                        ply_header = false
                    }
                } else if remaining > 0 {
                    vertices.push(point(s.split_whitespace())?);
                    remaining -= 1
                } else if triangles.len() < 4000 {
                    let n = key.parse::<usize>().ok()?;
                    if !(3..=64).contains(&n) {
                        continue;
                    }
                    let mut indices = words
                        .take(n)
                        .map(|s| vertices.get(s.parse::<usize>().ok()?).copied());
                    let start = indices.next()??;
                    let mut prev = indices.next()??;
                    for v in indices {
                        let current = v?;
                        triangles.push([start, prev, current]);
                        prev = current;
                    }
                }
            }
            _ => {}
        }
    }
    for (k, n) in events {
        field(fields, &format!("Count · {k}"), &n.to_string())
    }
    if !triangles.is_empty() {
        field(fields, "Displayed triangles", &triangles.len().to_string());
        return Some(Plot::Mesh(triangles));
    }
    if ext == "ply" && !vertices.is_empty() {
        return Some(Plot::Points(vertices));
    }
    None
}
fn point<'a>(mut it: impl Iterator<Item = &'a str>) -> Option<[f32; 3]> {
    Some([
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ])
}
#[test]
fn scoped_entries() {
    let mut f = Fields::new();
    developer("[a]\nx=1\n[b]\nx=2", "ini", &mut f);
    assert_eq!(f["[a]/x"], "1");
    developer("message Thing {\n string text = 1;\n}", "proto", &mut f);
    assert_eq!(f["Thing · #1"], "string text");
    assert!(matches!(
        developer(
            "solid\nvertex 0 0 0\nvertex 1 1 0\nvertex 1 0 0",
            "stl",
            &mut f
        ),
        Some(Plot::Mesh(_))
    ));
}
