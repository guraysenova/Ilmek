//! Static graph subset. Inputs never reach a script engine, renderer executable or URL loader.
use super::*;
use formats::field;
use plot::Plot;
#[derive(Default, Clone)]
pub(super) struct Graph {
    nodes: BTreeMap<String, String>,
    pub(super) blocks: Vec<layout::Block>,
    positions: BTreeMap<String, [f64; 2]>,
    edges: BTreeSet<(String, String)>,
}
fn node(raw: &str) -> Option<(&str, &str)> {
    let raw = raw.trim().trim_end_matches('}').trim();
    let end = raw.find(['[', '(', '{', ' ', ':']).unwrap_or(raw.len());
    let id = raw[..end].trim_matches('"');
    if id.is_empty() || id.len() > 96 {
        return None;
    }
    let label = raw[end..]
        .trim()
        .trim_matches(['[', ']', '(', ')', '{', '}'])
        .trim_start_matches("label=")
        .trim_matches('"');
    Some((id, if label.is_empty() { id } else { label }))
}
impl Graph {
    pub(super) fn add(&mut self, id: &str, label: &str) {
        if self.nodes.len() < 256
            && id.len() <= 96
            && !id.is_empty()
            && (id != label || !self.nodes.contains_key(id))
        {
            self.nodes
                .insert(id.to_owned(), label.chars().take(128).collect());
        }
    }
    pub(super) fn connect(&mut self, a: &str, b: &str) {
        if self.edges.len() < 512 && a.len() <= 96 && b.len() <= 96 {
            self.edges.insert((a.to_owned(), b.to_owned()));
        }
    }
    fn text(&mut self, text: &str) {
        for line in text.split(['\n', ';']).take(4096) {
            let line = line.trim();
            if line.len() > 2048
                || ["//", "%%", "!", "@", "#"]
                    .iter()
                    .any(|s| line.starts_with(*s))
            {
                continue;
            }
            let line = if line.starts_with("digraph ") || line.starts_with("graph ") {
                line.split_once('{').map_or(line, |(_, rest)| rest)
            } else {
                line
            };
            let mut prev: Option<String> = None;
            let line = line
                .replace("-->", "->")
                .replace("==>", "->")
                .replace(" -- ", " -> ");
            if !line.contains("->") && !line.contains('[') {
                continue;
            }
            for raw in line.split("->").take(64) {
                if let Some((id, label)) = node(raw) {
                    self.add(id, label);
                    if let Some(a) = prev.take() {
                        self.connect(&a, id)
                    }
                    prev = Some(id.to_owned());
                }
            }
        }
    }
    fn drawio(&mut self, text: &str) -> Option<()> {
        use quick_xml::{events::Event, Reader};
        let mut reader = Reader::from_str(text);
        for _ in 0..50000 {
            match reader.read_event().ok()? {
                Event::Empty(e) | Event::Start(e) if e.name().as_ref() == b"mxCell" => {
                    let attr = |key: &[u8]| {
                        e.attributes()
                            .take(32)
                            .flatten()
                            .find(|a| a.key.as_ref() == key)
                            .map(|a| {
                                String::from_utf8_lossy(&a.value)
                                    .chars()
                                    .take(160)
                                    .collect::<String>()
                            })
                    };
                    if let (Some(a), Some(b)) = (attr(b"source"), attr(b"target")) {
                        self.connect(&a, &b)
                    } else if let (Some(id), Some(label)) = (attr(b"id"), attr(b"value")) {
                        self.add(&id, &label)
                    }
                }
                Event::DocType(_) => return None,
                Event::Eof => break,
                _ => {}
            }
        }
        Some(())
    }
}
pub(super) fn parse(text: &str, ext: &str, fields: &mut Fields) -> Option<Plot> {
    let mut graph = Graph::default();
    match ext {
        "drawio" => graph.drawio(text)?,
        "excalidraw" => {
            let v: serde_json::Value = bounded::json(text.as_bytes())?;
            for el in v["elements"].as_array()?.iter().take(1024) {
                if el["isDeleted"] == true {
                    continue;
                }
                if let (Some(a), Some(b)) = (
                    el["startBinding"]["elementId"].as_str(),
                    el["endBinding"]["elementId"].as_str(),
                ) {
                    graph.connect(a, b);
                    continue;
                }
                if let Some(id) = el["id"].as_str().filter(|id| id.len() <= 96) {
                    if let (Some(x), Some(y)) = (el["x"].as_f64(), el["y"].as_f64()) {
                        if id.len() <= 96 {
                            graph.positions.insert(id.into(), [x, y]);
                        }
                    }
                    graph.add(
                        id,
                        el["text"]
                            .as_str()
                            .or_else(|| el["type"].as_str())
                            .unwrap_or(id),
                    );
                    field(
                        fields,
                        &format!("Position · {id}"),
                        &format!("{:?}, {:?}", el["x"].as_f64(), el["y"].as_f64()),
                    );
                }
            }
        }
        _ => graph.text(text),
    }
    finish(graph, fields)
}
pub(super) fn finish(graph: Graph, fields: &mut Fields) -> Option<Plot> {
    for (id, label) in &graph.nodes {
        field(fields, &format!("Node · {id}"), label)
    }
    for (a, b) in &graph.edges {
        field(fields, &format!("Edge · {a} → {b}"), "Connected")
    }
    (!graph.nodes.is_empty()).then_some(Plot::Graph(graph))
}
#[derive(Default)]
pub(super) struct View {
    embedded: bool,
    zoom: f32,
    pan: egui::Vec2,
    query: String,
    hit: usize,
}
fn matching_nodes(
    ids: &BTreeSet<&String>,
    graphs: &[Option<&Graph>; 2],
    query: &str,
) -> Vec<usize> {
    ids.iter()
        .enumerate()
        .filter_map(|(j, id)| {
            (id.contains(query)
                || graphs
                    .iter()
                    .flatten()
                    .any(|g| g.nodes.get(*id).is_some_and(|label| label.contains(query))))
            .then_some(j)
        })
        .collect()
}

impl View {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        sides: &[Asset; 2],
        height: f32,
    ) -> f32 {
        if sides.iter().any(|s| s.mermaid.is_some()) {
            ui.checkbox(&mut self.embedded, "Show first Mermaid diagram")
                .on_hover_text("Static node and edge subset");
        }
        let graphs = sides.each_ref().map(|s| {
            if self.embedded {
                s.mermaid.as_ref()
            } else if let Plot::Graph(g) = &s.plot {
                Some(g)
            } else {
                None
            }
        });
        let ids = graphs
            .iter()
            .flatten()
            .flat_map(|g| g.nodes.keys())
            .collect::<BTreeSet<_>>();
        if ids.is_empty() {
            return 0.;
        }
        let start = ui.cursor().top();
        let mut target = None;
        chrome::heading(tools, "Diagram");
        chrome::bar(tools, |ui| {
            let search = ui
                .add(
                    chrome::field(&mut self.query)
                        .hint_text("Find node")
                        .char_limit(128)
                        .desired_width(110.),
                )
                .named("Find diagram node")
                .on_hover_text(
                    "Search both revisions by name or ID. Enter centers the next match.",
                );
            if search.changed() {
                self.hit = 0;
            }
            if !self.query.is_empty() {
                let matches = matching_nodes(&ids, &graphs, &self.query);
                let enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter {
                    search.request_focus();
                }
                if matches.is_empty() {
                    ui.label("No matches");
                } else {
                    let advance = ui.button("Next").clicked() || enter;
                    if advance {
                        target = Some(matches[self.hit % matches.len()]);
                        self.hit = self.hit % matches.len() + 1;
                    }
                    ui.label(format!("{} matches", matches.len()));
                    if ui.button("Clear").clicked() {
                        self.query.clear();
                        self.hit = 0;
                        search.request_focus();
                    }
                }
            }
            ui.add(
                egui::Slider::new(&mut self.zoom, 0.0..=5.)
                    .text("Zoom")
                    .show_value(false),
            );
            if ui.button("Fit").clicked() {
                self.pan = egui::Vec2::ZERO;
                self.zoom = 0.;
            }
            ui.weak("Drag or use arrows to pan · pinch or Ctrl-scroll to zoom");
        });
        let height = (height * 0.46).clamp(100., 370.);
        let columns = (ids.len() as f32).sqrt().ceil() as usize;
        let single = only_present(graphs.each_ref().map(|g| g.is_some()));
        let height = if stacked(ui, single) {
            height * 0.5
        } else {
            height
        };
        comparison(ui, single, |col, i| {
            col.strong(["Before", "After"][i]);
            let Some(g) = graphs[i] else { return };
            let other = graphs[1 - i];
            let (response, p) = col.allocate_painter(
                egui::vec2(col.available_width(), height),
                egui::Sense::click_and_drag(),
            );
            self.pan +=
                gesture::arrows(col, &response, ["Before diagram", "After diagram"][i]) * 24.;
            gesture::canvas(&response, &mut self.zoom, &mut self.pan, 0.0..=5.);
            if response.dragged() {
                self.pan += response.drag_delta()
            }
            let r = response.rect;
            let rows = ids.len().div_ceil(columns);
            let step =
                egui::vec2(r.width() / columns as f32, height / rows as f32) * self.zoom.exp2();
            if let Some(j) = target.take() {
                let x = (j % columns) as f32 + 0.5 - columns as f32 / 2.;
                let y = (j / columns) as f32 + 0.5 - rows as f32 / 2.;
                self.pan = -egui::vec2(step.x * x, step.y * y);
            }
            let positions = ids
                .iter()
                .enumerate()
                .map(|(j, id)| {
                    let x = (j % columns) as f32 + 0.5 - columns as f32 / 2.;
                    let y = (j / columns) as f32 + 0.5 - rows as f32 / 2.;
                    (
                        id.as_str(),
                        r.center() + self.pan + egui::vec2(step.x * x, step.y * y),
                    )
                })
                .collect::<BTreeMap<_, _>>();
            let size = egui::vec2((step.x * 0.78).min(135.), (step.y * 0.6).min(34.));
            for edge in &g.edges {
                if let (Some(&a), Some(&b)) = (
                    positions.get(edge.0.as_str()),
                    positions.get(edge.1.as_str()),
                ) {
                    if a == b {
                        continue;
                    }
                    let color = if other.is_some_and(|v| v.edges.contains(edge)) {
                        col.visuals().text_color()
                    } else {
                        Color32::GOLD
                    };
                    let d = b - a;
                    let ratio = (d.x.abs() / size.x.max(1.))
                        .max(d.y.abs() / size.y.max(1.))
                        .max(1.);
                    let tip = b - d * (0.5 / ratio);
                    p.line_segment([a, tip], (1., color));
                    let dir = d.normalized();
                    for sign in [-1., 1.] {
                        p.line_segment(
                            [tip, tip - dir * 6. + egui::vec2(-dir.y, dir.x) * sign * 3.],
                            (1., color),
                        );
                    }
                }
            }
            for (id, label) in &g.nodes {
                let rect = egui::Rect::from_center_size(positions[id.as_str()], size);
                if !r.intersects(rect) {
                    continue;
                }
                let moved = other.is_some_and(|o| {
                    o.nodes.contains_key(id) && g.positions.get(id) != o.positions.get(id)
                });
                let fill = if moved || other.and_then(|o| o.nodes.get(id)) != Some(label) {
                    Color32::GOLD
                } else {
                    interface::accent(col)
                };
                p.rect_filled(rect, 3., fill);
                if !self.query.is_empty()
                    && (id.contains(&self.query) || label.contains(&self.query))
                {
                    p.rect_stroke(
                        rect,
                        3.,
                        (2., Color32::LIGHT_GREEN),
                        egui::StrokeKind::Inside,
                    );
                }
                let color = layout::readable_ink(fill, Color32::WHITE);
                p.with_clip_rect(rect.intersect(r)).text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if moved {
                        format!("↔ {label}")
                    } else if fill == Color32::GOLD && other.is_some() {
                        format!("≠ {label}")
                    } else {
                        label.clone()
                    },
                    egui::FontId::proportional(12.),
                    color,
                );
                if response.hover_pos().is_some_and(|pos| rect.contains(pos)) {
                    response.clone().on_hover_text(format!("{id} · {label}"));
                }
            }
        });
        ui.cursor().top() - start
    }
}
#[test]
fn static_graph() {
    let mut fields = Fields::new();
    assert!(parse("flowchart LR\nA[Input] --> B[Output]", "mmd", &mut fields).is_some());
    assert_eq!(fields["Node · B"], "Output");
    assert!(fields.contains_key("Edge · A → B"));
    assert!(parse("<mxCell id=\"1\" value=\"Label\"/>", "drawio", &mut fields).is_some());
}

pub(super) fn layout(text: &str, f: &mut Fields) -> Option<Plot> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(text);
    let mut graph = Graph::default();
    let mut stack = Vec::<String>::new();
    let mut index = 0;
    while index < 256 {
        let ev = reader.read_event().ok()?;
        match ev {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                if stack.len() >= 48 {
                    return None;
                }
                let kind = String::from_utf8_lossy(tag.local_name().as_ref())
                    .chars()
                    .take(64)
                    .collect::<String>();
                let mut id = None;
                let mut caption = String::new();
                let mut block = layout::Block::default();
                for a in tag.attributes().take(32).flatten() {
                    if a.value.len() > 96 {
                        continue;
                    }
                    let v = String::from_utf8_lossy(&a.value).into_owned();
                    match a.key.local_name().as_ref() {
                        b"width" | b"Width" | b"layout_width" => {
                            block.width = layout::dimension(&v)
                        }
                        b"height" | b"Height" | b"layout_height" => {
                            block.height = layout::dimension(&v)
                        }
                        b"name" | b"id" | b"Name" => id = Some(v),
                        b"Text" | b"Content" | b"text" | b"title" | b"class" => caption = v,
                        _ => (),
                    }
                }
                let mut key = id.unwrap_or_else(|| format!("element{index}"));
                if key.is_empty() || graph.nodes.contains_key(&key) {
                    key = format!("element{index}")
                }
                block.depth = stack.len();
                block.label = format!("{kind} {caption}");
                graph.add(&key, &block.label);
                graph.blocks.push(block);
                if let Some(parent) = stack.last() {
                    graph.connect(parent, &key)
                }
                if matches!(ev, Event::Start(_)) {
                    stack.push(key)
                }
                index += 1;
            }
            Event::End(_) => {
                stack.pop()?;
            }
            Event::Eof => break,
            Event::DocType(_) => return None,
            _ => (),
        }
    }
    finish(graph, f)
}
pub(super) fn packages(v: &serde_json::Value, f: &mut Fields) -> Option<Plot> {
    let packages = v["packages"].as_object()?;
    let mut graph = Graph::default();
    let mut direct = BTreeSet::new();
    for group in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ] {
        if let Some(deps) = v["packages"][""][group].as_object() {
            direct.extend(deps.keys().take(512));
        }
    }
    for (path, spec) in packages.iter().take(256) {
        let name = path
            .rsplit("node_modules/")
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("Root");
        let id = if path.is_empty() { "Root" } else { path };
        graph.add(id, name);
        if !path.is_empty() && packages.contains_key("") {
            field(
                f,
                &format!("Scope · {path}"),
                if direct.contains(&name.to_string()) && path == &format!("node_modules/{name}") {
                    "Direct"
                } else {
                    "Indirect or workspace"
                },
            );
        }
        for group in [
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "peerDependencies",
        ] {
            for dep in spec[group]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
                .take(128)
            {
                if dep.len() > 96 || id.len() > 96 {
                    continue;
                }
                let mut prefix = path.as_str();
                loop {
                    let child = if prefix.is_empty() {
                        format!("node_modules/{dep}")
                    } else {
                        format!("{prefix}/node_modules/{dep}")
                    };
                    if packages.contains_key(&child) {
                        graph.add(&child, dep);
                        graph.connect(id, &child);
                        break;
                    }
                    if prefix.is_empty() {
                        break;
                    }
                    prefix = prefix.rsplit_once("/node_modules/").map_or("", |p| p.0);
                }
            }
        }
    }
    finish(graph, f)
}
#[test]
fn static_layout_and_package_links() {
    let mut f = Fields::new();
    layout(
        r#"<Window Name="a"><Button x:Name="ok" Content="Submit"/></Window>"#,
        &mut f,
    )
    .unwrap();
    assert_eq!(f["Edge · a → ok"], "Connected");
    let v = serde_json::json!({"packages":{"":{"dependencies":{"x":"1"}},"node_modules/x":{"dependencies":{"y":"1"}},"node_modules/y":{}}});
    packages(&v, &mut f).unwrap();
    assert_eq!(f["Scope · node_modules/x"], "Direct");
    assert_eq!(f["Edge · node_modules/x → node_modules/y"], "Connected");
}

pub(super) fn graphml(text: &str, f: &mut Fields) -> Option<Plot> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(text);
    let mut graph = Graph::default();
    for _ in 0..50000 {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => {
                let get = |name: &[u8]| {
                    e.attributes()
                        .take(32)
                        .flatten()
                        .find(|a| a.key.as_ref() == name && a.value.len() <= 96)
                        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
                };
                match e.local_name().as_ref() {
                    b"node" => {
                        let id = get(b"id")?;
                        graph.add(&id, &id);
                    }
                    b"edge" => graph.connect(&get(b"source")?, &get(b"target")?),
                    _ => (),
                }
            }
            Event::DocType(_) => return None,
            Event::Eof => return finish(graph, f),
            _ => (),
        }
    }
    None
}
#[test]
fn graphml_edges_and_entities() {
    let mut f = Fields::new();
    assert!(graphml(r#"<graphml><graph><node id="a"/><node id="b"/><edge source="a" target="b"/></graph></graphml>"#,&mut f).is_some());
    assert_eq!(f["Edge · a → b"], "Connected");
    assert!(graphml("<!DOCTYPE x><graphml/>", &mut f).is_none());
}

pub(super) fn fenced(text: &str, fields: &mut Fields) -> Option<Graph> {
    let mut open = None;
    let mut mermaid = false;
    let mut source = String::new();
    for line in text.lines().take(4096) {
        let t = line.trim();
        if let Some(fence) = open {
            if t == fence {
                if mermaid {
                    let Plot::Graph(g) = parse(&source, "mmd", fields)? else {
                        return None;
                    };
                    return Some(g);
                }
                open = None;
            } else if mermaid {
                if source.len() + line.len() > 65536 {
                    return None;
                }
                source.push_str(line);
                source.push('\n');
            }
        } else if let Some(f) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            open = Some(f);
            mermaid = t[3..].trim() == "mermaid";
        }
    }
    None
}
#[test]
fn markdown_graph_requires_closed_fence() {
    let mut fields = Fields::new();
    let g = fenced("~~~mermaid\ngraph LR\nA --> B\n~~~", &mut fields).unwrap();
    assert_eq!(g.edges.len(), 1);
    assert!(fenced("~~~mermaid\nA --> B", &mut fields).is_none());
}

#[test]
fn diagram_search_uses_shared_positions_for_renamed_and_removed_nodes() {
    let mut old = Graph::default();
    old.add("a", "Initial");
    old.add("b", "Build");
    let mut new = Graph::default();
    new.add("a", "Ready");
    new.add("c", "Build");
    let graphs = [Some(&old), Some(&new)];
    let ids = old.nodes.keys().chain(new.nodes.keys()).collect();
    assert_eq!(matching_nodes(&ids, &graphs, "Build"), [1, 2]);
    assert_eq!(matching_nodes(&ids, &graphs, "Ready"), [0]);
    assert_eq!(matching_nodes(&ids, &graphs, "Initial"), [0]);
    assert!(matching_nodes(&ids, &graphs, "unrelated").is_empty());
}
