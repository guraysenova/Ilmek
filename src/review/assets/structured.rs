use super::*;
use serde_json::Value;
#[derive(Default)]
pub(super) struct Tree {
    loaded: HistoryLoad<[Option<Value>; 2]>,
    mode: usize,
    generation: usize,
}
fn parse(data: &[u8]) -> Option<Value> {
    if data.len() > 2 * 1024 * 1024 {
        return None;
    }
    let doc = bounded::json(data)?;
    let mut count = 0;
    fn within(v: &Value, depth: usize, count: &mut usize) -> bool {
        *count += 1;
        if depth > 32 || *count > 4096 {
            return false;
        }
        match v {
            Value::Array(items) => items.iter().all(|v| within(v, depth + 1, count)),
            Value::Object(map) => map
                .iter()
                .all(|(k, v)| k.len() <= 128 && within(v, depth + 1, count)),
            _ => true,
        }
    }
    within(&doc, 0, &mut count).then_some(doc)
}
fn label(value: Option<&Value>) -> String {
    match value {
        None => "—".into(),
        Some(Value::Array(list)) => format!("array [{}]", list.len()),
        Some(Value::Object(map)) => format!("object {{{}}}", map.len()),
        Some(Value::String(s)) => format!("string {:?}", s.chars().take(100).collect::<String>()),
        Some(Value::Number(n)) => format!("number {n}"),
        Some(other) => other.to_string(),
    }
}
fn entry(
    ui: &mut Ui,
    name: &str,
    a: Option<&Value>,
    b: Option<&Value>,
    mode: usize,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    let changed = a != b;
    let mark = match (a, b) {
        (None, _) => "+ ",
        (_, None) => "− ",
        _ if changed => "≠ ",
        _ => "",
    };
    let title = format!("{mark}{name}   {} → {}", label(a), label(b));
    let objects = [a, b].map(|v| v.and_then(Value::as_object));
    let arrays = [a, b].map(|v| v.and_then(Value::as_array));
    if objects.iter().all(Option::is_none) && arrays.iter().all(Option::is_none) {
        ui.add(egui::Label::new(title).selectable(true));
        return;
    }
    egui::CollapsingHeader::new(title)
        .id_salt(name)
        .default_open(mode == 1 || mode == 2 && changed || name == "$")
        .show(ui, |ui| {
            let keys = objects
                .iter()
                .flatten()
                .flat_map(|map| map.keys())
                .collect::<BTreeSet<_>>();
            for key in keys {
                if *budget == 0 {
                    break;
                }
                let [l, r] = objects.map(|m| m.and_then(|v| v.get(key)));
                entry(ui, key, l, r, mode, budget)
            }
            let n = arrays.iter().flatten().map(|a| a.len()).max().unwrap_or(0);
            for i in 0..n {
                if *budget == 0 {
                    break;
                }
                let [l, r] = arrays.map(|list| list.and_then(|v| v.get(i)));
                entry(ui, &format!("[{i}]"), l, r, mode, budget)
            }
        });
}
impl Tree {
    pub(super) fn draw(&mut self, ui: &mut Ui, tools: &mut Ui, sides: &[Asset; 2]) {
        if sides
            .iter()
            .any(|a| a.fields.keys().any(|k| k.starts_with("Placement · ")))
        {
            ui.collapsing("Assembly tree", |ui| {
                let Some(values) = self.loaded.get(ui, {
                    let input = matches!(self.loaded, HistoryLoad::Idle).then(|| {
                        sides.each_ref().map(|s| {
                            s.fields
                                .iter()
                                .filter_map(|(k, v)| {
                                    Some((k.strip_prefix("Placement · ")?.to_owned(), v.clone()))
                                })
                                .collect::<Vec<_>>()
                        })
                    });
                    move || {
                        Ok(input.unwrap_or_default().map(|parts| {
                            let mut root = serde_json::json!({});
                            for (path, placement) in parts {
                                let mut node = &mut root;
                                for id in path.split('/') {
                                    node = &mut node[id];
                                }
                                node["Transform"] = Value::String(placement);
                            }
                            Some(root)
                        }))
                    }
                }) else {
                    return;
                };
                ScrollArea::both().max_height(240.).show(ui, |ui| {
                    entry(
                        ui,
                        "Build",
                        values[0].as_ref(),
                        values[1].as_ref(),
                        0,
                        &mut 768,
                    );
                });
            });
            return;
        }
        if !sides.iter().any(|a| {
            a.fields
                .get("Media type")
                .is_some_and(|v| v == "application/json")
        }) {
            return;
        }
        egui::CollapsingHeader::new("JSON tree")
            .default_open(options(ui.ctx()).tree_open)
            .show(ui, |ui| {
                let input = sides.each_ref().map(|a| a.bytes.clone());
                let Some(values) = self
                    .loaded
                    .get(ui, move || Ok(input.map(|bytes| parse(&bytes))))
                else {
                    return;
                };
                if values.iter().all(Option::is_none) {
                    ui.weak("Tree requires valid JSON up to 4096 nodes and 32 levels.");
                    return;
                }
                for i in 0..2 {
                    if values[i].is_none() && !sides[i].bytes.is_empty() {
                        ui.weak(
                        "One version cannot be represented. Use the property or patch comparison.",
                    );
                        return;
                    }
                }
                chrome::heading(tools, "JSON tree");
                tools.horizontal_wrapped(|ui| {
                    for (i, action) in ["Collapse branches", "Expand all", "Expand changes"]
                        .iter()
                        .enumerate()
                    {
                        if ui.button(*action).clicked() {
                            self.mode = i;
                            self.generation = self.generation.wrapping_add(1);
                        }
                    }
                    for (i, v) in values.iter().enumerate() {
                        if let Some(v) = v {
                            if ui
                                .button(["Copy formatted Before", "Copy formatted After"][i])
                                .clicked()
                            {
                                if let Ok(text) = serde_json::to_string_pretty(v) {
                                    ui.ctx().copy_text(text)
                                }
                            }
                        }
                    }
                });
                ScrollArea::both()
                    .id_salt("structured tree")
                    .max_height(240.)
                    .show(ui, |ui| {
                        let mut budget = 768;
                        ui.push_id(self.generation, |ui| {
                            entry(
                                ui,
                                "$",
                                values[0].as_ref(),
                                values[1].as_ref(),
                                self.mode,
                                &mut budget,
                            )
                        });
                        if budget == 0 {
                            ui.weak("768 visible nodes · collapse branches to see more");
                        }
                    });
            });
    }
}
#[test]
fn types_and_limits() {
    assert_ne!(label(Some(&Value::from(1))), label(Some(&Value::from("1"))));
    assert!(parse(br#"{"a":[null,true,1]}"#).is_some());
    assert!(parse(&[255]).is_none());
    let deep = format!("{}1{}", "[".repeat(34), "]".repeat(34));
    assert!(parse(deep.as_bytes()).is_none());
}
