//! Static text scene inspection. No project imports, asset loading or script calls.
use super::*;
use formats::field;
use serde_json::Value;

fn attribute<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let value = s.split_once(&format!(" {key}=\""))?.1.split_once('"')?.0;
    (value.len() <= 160).then_some(value)
}

pub(super) fn hierarchy(text: &str, ext: &str, f: &mut Fields) -> Option<plot::Plot> {
    let mut graph = diagram::Graph::default();
    let godot = matches!(ext, "tscn" | "tres");
    let mut scope = String::new();
    let mut object = String::new();
    let mut component = String::new();
    let mut transforms = BTreeMap::new();
    let mut parents = BTreeMap::new();
    let mut labels = BTreeMap::new();
    let mut links = 0;
    let mut serial = 0;
    for line in text.lines().take(60000) {
        if f.len() >= 3500 {
            field(
                f,
                "Scene limit",
                "Only the first 3500 fields were inspected",
            );
            break;
        }
        let s = line.trim();
        if s.len() > 2048 || s.is_empty() || s.starts_with([';', '#', '%']) {
            continue;
        }
        if godot && s.starts_with('[') {
            serial += 1;
            if s.starts_with("[node ") {
                let name = attribute(s, "name").unwrap_or("Unnamed");
                let parent = attribute(s, "parent");
                let path = match parent {
                    None => ".".to_owned(),
                    Some(".") => name.to_owned(),
                    Some(p) => format!("{p}/{name}"),
                };
                let id = attribute(s, "unique_id").unwrap_or(&path);
                graph.add(&path, name);
                if let Some(p) = parent {
                    graph.connect(p, &path);
                }
                scope = format!("Node {id}");
                field(f, &format!("{scope}/parent"), parent.unwrap_or("Root"));
                field(
                    f,
                    &format!("{scope}/type"),
                    attribute(s, "type").unwrap_or("Instance"),
                );
            } else {
                scope = format!(
                    "Resource {}",
                    attribute(s, "id")
                        .map(str::to_owned)
                        .unwrap_or_else(|| serial.to_string())
                );
            }
            field(f, &format!("{scope}/declaration"), s);
            continue;
        }
        if !godot && s.starts_with("--- !u!") {
            let Some(id) = s
                .split_once('&')
                .and_then(|(_, tail)| tail.split_whitespace().next())
                .filter(|id| id.parse::<i64>().is_ok())
            else {
                continue;
            };
            object = id.into();
            scope = format!("Object {object}");
            component.clear();
            continue;
        }
        let Some((key, value)) = s.split_once(if godot { '=' } else { ':' }) else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if !godot && component.is_empty() && value.is_empty() {
            component = key.to_owned();
            field(f, &format!("{scope}/component"), key);
            if key == "GameObject" {
                labels.insert(object.clone(), object.clone());
            }
            continue;
        }
        if !godot {
            let id = || {
                value
                    .split_once("fileID:")
                    .and_then(|(_, v)| v.trim().split([',', '}']).next())
                    .and_then(|s| s.parse::<i64>().ok())
                    .map(|n| n.to_string())
            };
            match key {
                "m_Name" if component == "GameObject" => {
                    labels.insert(object.clone(), value.to_owned());
                }
                "m_GameObject" => {
                    if let Some(owner) = id() {
                        field(
                            f,
                            &format!("Component {object}"),
                            &format!("{component} · GameObject {owner}"),
                        );
                        if matches!(component.as_str(), "Transform" | "RectTransform") {
                            transforms.insert(object.clone(), owner);
                        }
                    }
                }
                "m_Father" => {
                    if let Some(parent) = id() {
                        parents.insert(object.clone(), parent);
                    }
                }
                _ => (),
            }
            if let Some((_, tail)) = value.split_once("guid: ") {
                let guid = tail.split([',', '}']).next().unwrap_or_default();
                if guid.len() == 32 && guid.bytes().all(|b| b.is_ascii_hexdigit()) {
                    links += 1;
                    field(f, &format!("GUID · {object} · {links}"), guid);
                }
            }
        }
        let mut path = format!("{scope}/{key}");
        if f.contains_key(&path) {
            serial += 1;
            path = format!("{path} #{serial}");
        }
        field(f, &path, value);
    }
    for (id, name) in labels {
        graph.add(&id, &name);
    }
    for (transform, parent) in parents {
        if parent == "0" {
            continue;
        }
        if let Some(child) = transforms.get(&transform) {
            if let Some(owner) = transforms.get(&parent) {
                graph.connect(owner, child);
                field(f, &format!("Parent of {child}"), owner);
            } else {
                field(f, &format!("Unresolved parent · {child}"), &parent);
            }
        }
    }
    diagram::finish(graph, f)
}

pub(super) fn tiled(v: &Value, f: &mut Fields) {
    for key in [
        "tilewidth",
        "tileheight",
        "tilecount",
        "columns",
        "width",
        "height",
    ] {
        if let Some(n) = v[key].as_u64() {
            field(f, &format!("Map · {key}"), &n.to_string());
        }
    }
    for tile in v["tiles"].as_array().into_iter().flatten().take(256) {
        if let Some(id) = tile["id"].as_u64() {
            if let Some(props) = tile.get("properties") {
                field(f, &format!("Tile properties · {id}"), &props.to_string())
            }
            if let Some(collisions) = tile["objectgroup"].get("objects") {
                field(
                    f,
                    &format!("Collision objects · {id}"),
                    &collisions.to_string(),
                )
            }
        }
    }
    for layer in v["layers"].as_array().into_iter().flatten().take(128) {
        let Some(id) = layer["id"].as_u64() else {
            continue;
        };
        field(
            f,
            &format!("Layer ID {id}"),
            layer["name"].as_str().unwrap_or("Unnamed"),
        );
        for obj in layer["objects"].as_array().into_iter().flatten().take(1024) {
            if f.len() > 2000 {
                return;
            }
            if let Some(key) = obj["id"].as_u64() {
                field(
                    f,
                    &format!("Object {key}"),
                    &format!(
                        "layer {id} · {} · x {} y {} · {} × {}",
                        obj["name"].as_str().unwrap_or(""),
                        obj["x"].as_f64().unwrap_or_default(),
                        obj["y"].as_f64().unwrap_or_default(),
                        obj["width"].as_f64().unwrap_or_default(),
                        obj["height"].as_f64().unwrap_or_default()
                    ),
                );
            }
        }
    }
}

#[test]
fn scene_graphs() {
    let mut f = Fields::new();
    let scene="--- !u!1 &10\nGameObject:\n  m_Name: Root\n--- !u!4 &20\nTransform:\n  m_GameObject: {fileID: 10}\n--- !u!1 &30\nGameObject:\n  m_Name: Child\n--- !u!4 &40\nTransform:\n  m_GameObject: {fileID: 30}\n  m_Father: {fileID: 20}";
    assert!(hierarchy(scene, "prefab", &mut f).is_some());
    assert_eq!(f["Parent of 30"], "10");
    assert_eq!(f["Node · 30"], "Child");
    let tscn="[node name=\"Scene\" type=\"Node\"]\n[node name=\"Hero\" type=\"Sprite2D\" parent=\".\"]\nposition = Vector2(1, 4)";
    assert!(hierarchy(tscn, "tscn", &mut f).is_some());
    assert_eq!(f["Node Hero/position"], "Vector2(1, 4)");
    assert!(f.contains_key("Edge · . → Hero"));
}
