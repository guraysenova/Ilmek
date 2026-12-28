use super::*;
use formats::field;
use serde_json::Value;

#[derive(Clone)]
pub(super) struct Line {
    kind: Kind,
    pub(super) value: String,
    pub(super) block: Option<layout::Block>,
}
#[derive(Clone)]
enum Kind {
    Heading,
    Bullet,
    Numbered,
    Task(bool),
    Footnote,
    Table(bool),
    Text,
    Quote,
    Output,
    Code,
}
fn push(lines: &mut Vec<Line>, kind: Kind, s: &str) {
    if lines.len() < 4096 {
        lines.push(Line {
            block: None,
            kind,
            value: s.chars().take(512).collect(),
        })
    }
}
fn markdown_item(s: &str) -> Option<(Kind, &str)> {
    if let Some(note) = s.strip_prefix("[^").and_then(|s| s.split_once("]: ")) {
        if !note.0.is_empty() {
            return Some((Kind::Footnote, s));
        }
    }
    if let Some(body) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
    {
        for (prefix, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
            if let Some(task) = body.strip_prefix(prefix) {
                return Some((Kind::Task(checked), task));
            }
        }
        return Some((Kind::Bullet, body));
    }
    if s.split_once(". ")
        .is_some_and(|(n, _)| (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some((Kind::Numbered, s));
    }
    None
}
fn cells(s: &str) -> Vec<&str> {
    s.trim()
        .trim_matches('|')
        .split('|')
        .take(16)
        .map(str::trim)
        .collect()
}
fn table_widths(lines: &mut [Line]) {
    let mut i = 1;
    while i < lines.len() {
        let columns = cells(&lines[i].value);
        if !matches!(lines[i].kind, Kind::Text)
            || !matches!(lines[i - 1].kind, Kind::Text)
            || columns.len() < 2
            || !columns.iter().all(|c| {
                let d = c.trim_matches(':');
                d.len() >= 3 && d.bytes().all(|b| b == b'-')
            })
            || cells(&lines[i - 1].value).len() != columns.len()
        {
            i += 1;
            continue;
        }
        let mut widths = vec![0; columns.len()];
        let start = i - 1;
        let mut end = start;
        for line in &lines[start..] {
            let row = cells(&line.value);
            if !matches!(line.kind, Kind::Text) || row.len() != widths.len() {
                break;
            }
            for (w, c) in widths.iter_mut().zip(row) {
                *w = (*w).max(c.chars().count().min(32));
            }
            end += 1;
        }
        for (offset, line) in lines[start..end].iter_mut().enumerate() {
            line.value = cells(&line.value)
                .into_iter()
                .zip(&widths)
                .map(|(c, &w)| format!("{c:w$}"))
                .collect::<Vec<_>>()
                .join(" │ ");
            line.kind = Kind::Table(offset == 0);
        }
        i = end + 1;
    }
}

// Match occurrences, so duplicate paragraphs are counted independently.
pub(super) fn compare(a: &[Line], b: &[Line], summary: &mut Fields) {
    for (src, dst, label) in [(a, b, "Removed"), (b, a, "Added")] {
        let mut available = BTreeMap::<&str, usize>::new();
        for line in dst {
            *available.entry(&line.value).or_default() += 1;
        }
        let mut n = 0;
        for line in src.iter().filter(|l| !l.value.is_empty()) {
            let count = available.entry(&line.value).or_default();
            if *count > 0 {
                *count -= 1;
                continue;
            }
            n += 1;
            if n <= 64 {
                field(summary, &format!("{label} paragraph {n:03}"), &line.value);
            }
        }
        if n > 0 {
            field(summary, &format!("{label} paragraphs"), &n.to_string());
        }
    }
}

pub(super) fn markdown(text: &str, fields: &mut Fields) -> Vec<Line> {
    let mut lines = vec![];
    let mut code = false;
    let mut heading = 0;
    for (i, line) in text.lines().take(4096).enumerate() {
        let s = line.trim_start();
        if s.starts_with("```") || s.starts_with("~~~") {
            code = !code;
            continue;
        }
        let (kind, value) = if code {
            (Kind::Code, line)
        } else if s.starts_with('#')
            || (s.starts_with('=') && s.trim_start_matches('=').starts_with(' '))
        {
            heading += 1;
            let title = s.trim_start_matches(['#', '=', ' ']);
            field(fields, &format!("Heading {heading:04}"), title);
            (Kind::Heading, title)
        } else if let Some(item) = markdown_item(s) {
            item
        } else if let Some(quote) = s.strip_prefix("> ") {
            (Kind::Quote, quote)
        } else {
            (Kind::Text, line)
        };
        if !code {
            if let Some((_, rest)) = s.split_once("](") {
                if let Some((target, _)) = rest.split_once(')') {
                    field(fields, &format!("Link {:04}", i + 1), target);
                }
            }
        }
        if let Kind::Task(done) = kind {
            field(
                fields,
                &format!("Task {:04}", i + 1),
                if done { "Complete" } else { "Open" },
            );
        }
        if matches!(kind, Kind::Footnote) {
            field(fields, &format!("Footnote {:04}", i + 1), value);
        }
        push(&mut lines, kind, value);
        if !value.is_empty() {
            field(fields, &format!("Line {:04}", i + 1), value)
        }
    }
    table_widths(&mut lines);
    lines
}
fn source(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.chars().take(8192).collect();
    }
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .flat_map(str::chars)
        .take(8192)
        .collect()
}
pub(super) fn notebook(value: &Value) -> Option<Vec<Line>> {
    let mut lines = vec![];
    for (i, cell) in value["cells"].as_array()?.iter().take(512).enumerate() {
        let kind = cell["cell_type"].as_str()?;
        push(
            &mut lines,
            Kind::Heading,
            &format!("Cell {} · {kind}", i + 1),
        );
        if kind == "markdown" {
            let parsed = markdown(&source(&cell["source"]), &mut Fields::new());
            lines.extend(parsed.into_iter().take(512.min(4096 - lines.len())));
        } else {
            for s in source(&cell["source"]).lines().take(512) {
                push(
                    &mut lines,
                    if kind == "code" {
                        Kind::Code
                    } else {
                        Kind::Text
                    },
                    s,
                )
            }
        }
        for output in cell["outputs"].as_array().into_iter().flatten().take(32) {
            let s = if output.get("text").is_some() {
                source(&output["text"])
            } else {
                source(&output["data"]["text/plain"])
            };
            for line in s.lines().take(64) {
                push(&mut lines, Kind::Output, line)
            }
        }
        if lines.len() >= 4096 {
            break;
        }
    }
    Some(lines)
}
pub(super) fn latex(text: &str, fields: &mut Fields) -> Vec<Line> {
    let mut lines = vec![];
    for (i, s) in text.lines().take(4096).enumerate() {
        let heading = [r"\chapter{", r"\section{", r"\subsection{", r"\title{"]
            .into_iter()
            .find_map(|tag| s.trim().strip_prefix(tag)?.split_once('}').map(|v| v.0));
        if let Some(title) = heading {
            push(&mut lines, Kind::Heading, title);
            field(fields, &format!("Heading {i:04}"), title);
        } else {
            push(&mut lines, Kind::Code, s)
        }
        field(fields, &format!("Line {i:04}"), s);
    }
    lines
}
pub(super) fn office(fields: &Fields) -> Vec<Line> {
    let mut lines = vec![];
    for (key, text) in fields
        .range("Paragraph · ".to_owned()..)
        .take_while(|(k, _)| k.starts_with("Paragraph · "))
    {
        let _ = key;
        push(&mut lines, Kind::Text, text);
    }
    for i in 1..=16 {
        for name in ["Slide", "Notes"] {
            let title = format!("{name} {i:02}");
            let prefix = format!("{title} · ");
            for (j, (_, text)) in fields
                .range(prefix.clone()..)
                .take_while(|(k, _)| k.starts_with(&prefix))
                .enumerate()
            {
                if j == 0 {
                    push(&mut lines, Kind::Heading, &title)
                }
                push(
                    &mut lines,
                    if name == "Notes" {
                        Kind::Quote
                    } else {
                        Kind::Text
                    },
                    text,
                );
            }
        }
    }
    lines
}
#[derive(Default)]
pub(super) struct View {
    query: String,
    no_match: bool,
    offset: f32,
    selected: usize,
    scale: f32,
    hide_outputs: bool,
    fit: bool,
    math: bool,
}
impl View {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        sides: &[Asset; 2],
        height: f32,
    ) -> f32 {
        if !sides
            .iter()
            .any(|s| matches!(s.plot, plot::Plot::Document(_)))
        {
            return 0.;
        }
        let start = ui.cursor().top();
        let h = (height * 0.5).clamp(80., 400.);
        if self.scale == 0. {
            let prefs = options(ui.ctx());
            self.scale = prefs.document_percent.clamp(80, 160) as f32 / 100.;
            self.hide_outputs = prefs.hide_outputs;
        }
        if sides
            .iter()
            .any(|s| s.fields.contains_key("Notebook cells"))
        {
            if ui
                .checkbox(&mut self.hide_outputs, "Collapse stored outputs")
                .changed()
            {
                self.offset = 0.;
                self.no_match = false;
            }
        }
        let docs = sides.each_ref().map(|a| match &a.plot {
            plot::Plot::Document(lines) => lines
                .iter()
                .filter(|l| !self.hide_outputs || !matches!(l.kind, Kind::Output))
                .collect::<Vec<_>>(),
            _ => vec![],
        });
        let count = docs[0].len().max(docs[1].len());
        if count == 0 {
            ui.weak("No text available.");
            return 24.;
        }

        chrome::heading(tools, "Document");
        chrome::bar(tools, |ui| {
            let search = ui
                .add(
                    chrome::field(&mut self.query)
                        .hint_text("Find text")
                        .desired_width(120.)
                        .char_limit(512),
                )
                .named("Find document text");
            if search.changed() {
                self.selected = count - 1;
                self.no_match = false;
            }
            let enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter {
                search.request_focus();
            }
            if (ui.button("Next match").clicked() || enter) && !self.query.is_empty() {
                self.no_match = false;
                if let Some(index) = (1..=count).map(|i| (self.selected + i) % count).find(|&n| {
                    docs.iter()
                        .any(|lines| lines.get(n).is_some_and(|l| l.value.contains(&self.query)))
                }) {
                    self.selected = index;
                    self.offset = index as f32 * (22. * self.scale + ui.spacing().item_spacing.y);
                } else {
                    self.no_match = true;
                }
            }
            if self.no_match {
                ui.label("No match");
            }
            ui.menu_button("Contents", |ui| {
                ScrollArea::vertical().max_height(200.).show(ui, |ui| {
                    for (i, lines) in docs.iter().enumerate() {
                        if lines.is_empty() {
                            continue;
                        }
                        ui.strong(["Before", "After"][i]);
                        for (n, line) in lines
                            .iter()
                            .enumerate()
                            .filter(|(_, l)| matches!(l.kind, Kind::Heading))
                        {
                            if ui.button(&line.value).clicked() {
                                self.selected = n;
                                self.offset =
                                    n as f32 * (22. * self.scale + ui.spacing().item_spacing.y);
                                ui.close_menu();
                            }
                        }
                    }
                });
            });
        });
        tools.horizontal_wrapped(|ui| {
            ui.switch(&mut self.math, "Math symbols").on_hover_text(
                "Show simple inline dollar-delimited variables, operators and numeric powers",
            );
            ui.switch(&mut self.fit, "Clip long lines")
                .on_hover_text("Shorten long rows to the pane width. Hover for the full text.");
            let previous = self.scale;
            ui.spacing_mut().slider_width = ui.available_width().clamp(55., 110.);
            if ui
                .add(egui::Slider::new(&mut self.scale, 0.8..=1.6).suffix("×"))
                .named("Document text size")
                .on_hover_text("Document text size")
                .changed()
            {
                let gap = ui.spacing().item_spacing.y;
                self.offset *= (22. * self.scale + gap) / (22. * previous + gap);
            }
        });
        let offset = self.offset;
        let single = only_present(
            sides
                .each_ref()
                .map(|s| matches!(s.plot, plot::Plot::Document(_))),
        );
        let h = if stacked(ui, single) { h * 0.5 } else { h };
        comparison(ui, single, |col, i| {
            col.strong(["Before", "After"][i]);
            if let plot::Plot::Document(_) = &sides[i].plot {
                let lines = &docs[i];
                let ink = layout::readable_ink(col.visuals().panel_fill, interface::accent(col));
                let scroll = ScrollArea::both()
                    .id_salt(("doc", i))
                    .vertical_scroll_offset(offset)
                    .max_height(h)
                    .show_rows(col, 22. * self.scale, count, |ui, range| {
                        for n in range {
                            let Some(line) = lines.get(n) else {
                                ui.allocate_space(egui::vec2(1., 22. * self.scale));
                                continue;
                            };
                            let other = docs[1 - i].get(n);
                            let display = match line.kind {
                                Kind::Bullet => format!("• {}", line.value),
                                Kind::Task(done) => {
                                    format!("{} {}", if done { "[x]" } else { "[ ]" }, line.value)
                                }
                                Kind::Text if self.math => math_text(&line.value),
                                _ => line.value.clone(),
                            };
                            let mut text = RichText::new(&display).size(14. * self.scale);
                            if other.is_none_or(|o| o.value != line.value) {
                                text = text.underline();
                            }
                            if !self.query.is_empty() && line.value.contains(&self.query) {
                                text = text.strong().color(ink);
                            }
                            let text = match line.kind {
                                Kind::Heading => text.strong().size(17. * self.scale),
                                Kind::Quote | Kind::Output => text.italics().color(ink),
                                Kind::Code => text
                                    .monospace()
                                    .background_color(ui.visuals().faint_bg_color),
                                Kind::Table(true) => text.monospace().strong(),
                                Kind::Table(false) => text.monospace(),
                                Kind::Footnote => text.italics(),
                                Kind::Task(true) => text.strikethrough(),
                                Kind::Bullet | Kind::Numbered | Kind::Task(false) | Kind::Text => {
                                    text
                                }
                            };
                            ui.allocate_ui(
                                egui::vec2(ui.available_width(), 22. * self.scale),
                                |ui| {
                                    if self.fit {
                                        ui.add(egui::Label::new(text).truncate().selectable(true))
                                            .on_hover_text(display);
                                    } else if matches!(line.kind, Kind::Code) {
                                        let job = highlight(
                                            ui,
                                            &line.value,
                                            self.scale,
                                            other.is_none_or(|o| o.value != line.value),
                                        );
                                        ui.add(egui::Label::new(job).extend().selectable(true));
                                    } else {
                                        ui.add(egui::Label::new(text).extend().selectable(true));
                                    }
                                },
                            );
                        }
                    });
                if col.rect_contains_pointer(scroll.inner_rect)
                    && self.offset != scroll.state.offset.y
                {
                    self.offset = scroll.state.offset.y;
                    col.ctx().request_repaint();
                }
            }
        });
        ui.cursor().top() - start
    }
}
#[test]
fn static_content() {
    let mut f = Fields::new();
    let l = markdown("# Header\n> abc", &mut f);
    assert_eq!(l[0].value, "Header");
    let doc = serde_json::json!({"cells":[{"cell_type":"code","source":["x"],"outputs":[{"data":{"text/plain":["answer"],"text/html":"ignored"}}]}]});
    let l = notebook(&doc).unwrap();
    assert_eq!(l.last().unwrap().value, "answer");
}
pub(super) fn html(text: &str, fields: &mut Fields) -> Vec<Line> {
    let mut lines = vec![];
    let mut stack: Vec<String> = vec![];
    let mut skip: Option<String> = None;
    let mut index = 0;
    for chunk in text.split('<').take(20000) {
        let Some((tag, body)) = chunk.split_once('>') else {
            continue;
        };
        let name = tag
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if name.len() > 64 || name.starts_with('!') {
            continue;
        }
        if let Some(block) = &skip {
            if name.strip_prefix('/') != Some(block.as_str()) {
                continue;
            }
            skip = None;
        } else if matches!(
            name.as_str(),
            "script" | "style" | "iframe" | "template" | "object" | "svg"
        ) {
            skip = Some(name);
            continue;
        } else if let Some(end) = name.strip_prefix('/') {
            if let Some(i) = stack.iter().rposition(|n| n == end) {
                stack.truncate(i)
            }
        } else if !matches!(
            name.as_str(),
            "img"
                | "link"
                | "meta"
                | "hr"
                | "br"
                | "input"
                | "source"
                | "area"
                | "base"
                | "col"
                | "embed"
                | "param"
                | "track"
                | "wbr"
        ) && !tag.ends_with('/')
            && stack.len() < 48
        {
            stack.push(name);
        }
        let body = body.trim();
        if body.is_empty() {
            continue;
        }
        let kind = match stack.last().map(String::as_str) {
            Some("h1" | "h2" | "h3" | "title") => Kind::Heading,
            Some("pre" | "code") => Kind::Code,
            Some("li") => Kind::Bullet,
            Some("blockquote") => Kind::Quote,
            _ => Kind::Text,
        };
        let value = body
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
            .replace("&nbsp;", " ");
        field(
            fields,
            &format!("DOM {index:04} · {}", stack.join("/")),
            &value,
        );
        index += 1;
        push(&mut lines, kind, &value);
        if index <= 256 {
            lines.last_mut().unwrap().block = Some(layout::Block::html(
                tag,
                &value,
                stack.len().saturating_sub(1),
            ));
        }
    }
    lines
}
#[test]
fn static_html() {
    let v = html(
        "<h1>Title</h1><script>ignored()</script><p>One &amp; two</p>",
        &mut Fields::new(),
    );
    assert_eq!(v.len(), 2);
    assert_eq!(v[1].value, "One & two");
}

#[test]
fn headings_notes_and_static_links() {
    let mut f = Fields::new();
    let lines = latex("\\section{Review}\n\\input{ignore}", &mut f);
    assert_eq!(lines[0].value, "Review");
    markdown("[text](https://example.invalid)", &mut f);
    assert_eq!(f["Link 0001"], "https://example.invalid");
    f.insert("Notes 01 · 00001".into(), "Speaker".into());
    f.insert("Slide 01 · 00001".into(), "Title".into());
    let slides = office(&f);
    assert_eq!(slides[1].value, "Title");
    assert_eq!(slides[3].value, "Speaker");
}

pub(super) fn cell_ids(value: &Value, f: &mut Fields) {
    let Some(cells) = value["cells"].as_array() else {
        return;
    };
    field(f, "Notebook cells", &cells.len().to_string());
    let mut seen = BTreeSet::new();
    for (n, cell) in cells.iter().take(512).enumerate() {
        let Some(id) = cell["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)
        else {
            continue;
        };
        let k = format!("Cell position · {id}");
        if seen.insert(id) {
            field(f, &k, &(n + 1).to_string())
        } else {
            field(f, &k, "Duplicate identifier")
        }
    }
}
#[test]
fn markdown_and_cell_identity() {
    let v = serde_json::json!({"cells":[{"cell_type":"markdown","source":"# Title","id":"ab"}]});
    let mut f = Fields::new();
    cell_ids(&v, &mut f);
    assert_eq!(f["Cell position · ab"], "1");
    assert!(matches!(notebook(&v).unwrap()[1].kind, Kind::Heading));
}

fn highlight(ui: &Ui, s: &str, scale: f32, changed: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut comment = false;
    for word in s.split_inclusive(char::is_whitespace) {
        let token = word.trim();
        comment |= token.starts_with("//") || token.starts_with('#');
        let color = if comment {
            ui.visuals().weak_text_color()
        } else if matches!(
            token,
            "fn" | "struct"
                | "return"
                | "let"
                | "var"
                | "if"
                | "for"
                | "else"
                | "while"
                | "const"
                | "float"
                | "vec2"
                | "vec3"
                | "vec4"
                | "void"
                | "uniform"
                | "import"
                | "from"
                | "class"
                | "def"
                | "in"
                | "out"
                | "int"
        ) {
            interface::accent(ui)
        } else if token.trim_end_matches([';', ',']).parse::<f64>().is_ok() {
            ui.visuals().hyperlink_color
        } else {
            ui.visuals().text_color()
        };
        job.append(
            word,
            0.,
            egui::TextFormat {
                font_id: egui::FontId::monospace(14. * scale),
                color,
                underline: if changed {
                    egui::Stroke::new(1_f32, color)
                } else {
                    egui::Stroke::NONE
                },
                ..Default::default()
            },
        );
    }
    job
}
pub(super) fn shader(s: &str, f: &mut Fields) -> Vec<Line> {
    let mut lines = vec![];
    for (n, line) in s.lines().take(4096).enumerate() {
        if line.len() < 2048 {
            let decl = line.trim_start();
            if n < 1024 {
                if let Some(color) = literal_color(decl) {
                    field(
                        f,
                        &format!("Literal color {n:04}"),
                        &format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b()),
                    );
                    {
                        let block = layout::Block::swatch(decl, color);
                        push(&mut lines, Kind::Code, line);
                        if let Some(last) = lines.last_mut() {
                            last.block = Some(block);
                        }
                        continue;
                    }
                }
            }
            if [
                "void main(",
                "fn main(",
                "void vertex(",
                "void fragment(",
                "@vertex",
                "@fragment",
                "@compute",
                "#pragma vertex",
                "#pragma fragment",
            ]
            .iter()
            .any(|p| decl.starts_with(p))
            {
                field(f, &format!("Entry point {n:04}"), decl);
            }
            if decl.starts_with("Shader ")
                || decl.starts_with("shader_type ")
                || decl.starts_with("render_mode ")
            {
                field(f, &format!("Material {n:04}"), decl)
            }
        }
        push(&mut lines, Kind::Code, line)
    }
    lines
}
fn package(xml: &[u8], f: &mut Fields) -> Option<(String, Vec<String>)> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_reader(xml);
    let mut path = String::new();
    let mut items = BTreeMap::new();
    let mut order = Vec::new();
    let mut tag = String::new();
    for _ in 0..20000 {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => {
                let get = |key: &[u8]| {
                    e.attributes()
                        .take(16)
                        .flatten()
                        .find(|a| a.key.as_ref() == key)
                        .filter(|a| a.value.len() <= 200)
                        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
                };
                tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                match tag.as_str() {
                    "rootfile" if path.is_empty() => path = get(b"full-path")?,
                    "item" if items.len() < 1024 => {
                        items.insert(get(b"id")?, get(b"href")?);
                    }
                    "itemref" if order.len() < 32 => order.push(get(b"idref")?),
                    _ => (),
                }
            }
            Event::Text(t)
                if matches!(tag.as_str(), "title" | "creator" | "language" | "publisher") =>
            {
                field(f, &format!("Book · {tag}"), &t.decode().ok()?)
            }
            Event::End(_) => tag.clear(),
            Event::DocType(_) => return None,
            Event::Eof => {
                return Some((
                    path,
                    order
                        .iter()
                        .filter_map(|id| items.get(id).cloned())
                        .collect(),
                ))
            }
            _ => (),
        }
    }
    None
}
pub(super) fn book(d: &[u8], f: &mut Fields) -> Option<Vec<Line>> {
    let container = composite::member(d, b"META-INF/container.xml", 65536)?;
    let (path, _) = package(&container, f)?;
    if !archive::safe(&path) {
        return None;
    }
    let manifest = composite::member(d, path.as_bytes(), 512 * 1024)?;
    let (_, chapters) = package(&manifest, f)?;
    let prefix = path.rfind('/').map_or("", |i| &path[..=i]);
    let mut lines = vec![];
    let mut budget = 4 * 1024 * 1024;
    for (n, name) in chapters.iter().enumerate() {
        let key = format!("{prefix}{name}");
        if !archive::safe(&key) {
            continue;
        }
        let Some(bytes) = composite::member(d, key.as_bytes(), budget.min(512 * 1024)) else {
            field(f, &format!("Unavailable chapter {n}"), name);
            continue;
        };
        budget -= bytes.len();
        field(f, &format!("Chapter {:02}", n + 1), name);
        push(
            &mut lines,
            Kind::Heading,
            &format!("Chapter {} · {name}", n + 1),
        );
        let chapter = html(std::str::from_utf8(&bytes).ok()?, &mut Fields::new());
        for l in chapter {
            if lines.len() >= 4096 {
                break;
            }
            field(f, &format!("Book line {:04}", lines.len()), &l.value);
            lines.push(l)
        }
        if lines.len() >= 4096 {
            break;
        }
    }
    (!lines.is_empty()).then_some(lines)
}
pub(super) fn rtf(data: &[u8], f: &mut Fields) -> Option<Vec<Line>> {
    if !data.starts_with(b"{\\rtf") {
        return None;
    }
    let mut groups = vec![];
    let mut skip = false;
    let mut line = String::new();
    let mut lines = vec![];
    let mut i = 0;
    while i < data.len() && lines.len() < 4096 {
        let c = data[i];
        i += 1;
        match c {
            b'{' => {
                if groups.len() >= 64 {
                    return None;
                }
                groups.push(skip)
            }
            b'}' => skip = groups.pop()?,
            b'\\' => {
                let start = i;
                while data.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1
                }
                if i == start {
                    let escaped = *data.get(i)?;
                    i += 1;
                    if escaped == b'*' {
                        skip = true
                    }
                    if !skip && matches!(escaped, b'\\' | b'{' | b'}') {
                        line.push(escaped as char)
                    }
                    if escaped == b'\'' {
                        let v = u8::from_str_radix(
                            std::str::from_utf8(data.get(i..)?.get(..2)?).ok()?,
                            16,
                        )
                        .ok()?;
                        if !skip {
                            line.push(v as char)
                        }
                        i += 2;
                    }
                    continue;
                }
                let word = &data[start..i];
                let from = i;
                if data.get(i) == Some(&b'-') {
                    i += 1
                }
                while data.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1
                }
                let number = std::str::from_utf8(&data[from..i])
                    .ok()?
                    .parse::<i32>()
                    .ok();
                if data.get(i) == Some(&b' ') {
                    i += 1
                }
                match word {
                    b"bin" => return None,
                    b"fonttbl" | b"colortbl" | b"stylesheet" | b"pict" | b"object" | b"info"
                    | b"fldinst" => skip = true,
                    b"par" | b"line" if !skip => {
                        push(&mut lines, Kind::Text, &line);
                        line.clear()
                    }
                    b"tab" if !skip => line.push('\t'),
                    b"u" if !skip => {
                        line.push(char::from_u32(number? as u16 as u32).unwrap_or('�'));
                        if data.get(i) == Some(&b'?') {
                            i += 1
                        }
                    }
                    _ => (),
                }
            }
            _ if !skip && c >= 32 && line.len() < 2048 => line.push(c as char),
            _ => (),
        }
    }
    if !groups.is_empty() && lines.len() < 4096 {
        return None;
    }
    if !line.is_empty() {
        push(&mut lines, Kind::Text, &line)
    }
    for (i, l) in lines.iter().enumerate() {
        field(f, &format!("Paragraph {i:04}"), &l.value)
    }
    Some(lines)
}
#[test]
fn book_order_and_rtf_groups() {
    let mut f = Fields::new();
    let xml=br#"<package><title>Sample</title><item id="a" href="first"/><item id="b" href="last"/><itemref idref="b"/><itemref idref="a"/></package>"#;
    assert_eq!(package(xml, &mut f).unwrap().1, ["last", "first"]);
    let lines = rtf(
        br#"{\rtf1{\fonttbl hidden}Hello\par {\object hidden}A\u937?}"#,
        &mut f,
    )
    .unwrap();
    assert_eq!(lines[0].value, "Hello");
    assert_eq!(lines[1].value, "AΩ");
    assert!(rtf(br#"{\rtf1\bin100 invalid}"#, &mut f).is_none());
}

#[test]
fn markdown_structures_and_output_deltas() {
    let mut f = Fields::new();
    let lines=markdown("- [x] done\n1. test\n[^a]: note\n| A | B |\n| --- | --- |\n| 12 | 45 |\n```\n- [ ] literal\n```",&mut f);
    assert!(matches!(lines[0].kind, Kind::Task(true)));
    assert!(matches!(lines[1].kind, Kind::Numbered));
    assert!(matches!(lines[2].kind, Kind::Footnote));
    assert!(matches!(lines[3].kind, Kind::Table(true)));
    assert!(matches!(lines[5].kind, Kind::Table(false)));
    assert!(matches!(lines[6].kind, Kind::Code));
    let stored = |s: &str| {
        notebook(&serde_json::json!({"cells":[{"cell_type":"code","source":["x"],"outputs":[{"text":s}]}]})).unwrap()
    };
    compare(&stored("same\nsame"), &stored("same\nchanged"), &mut f);
    assert_eq!(f["Removed paragraphs"], "1");
    assert_eq!(f["Added paragraph 001"], "changed");
}

fn math_text(line: &str) -> String {
    let mut rest = line;
    let mut out = String::new();
    while let Some((left, tail)) = rest.split_once('$') {
        let Some((expr, end)) = tail.split_once('$') else {
            break;
        };
        out.push_str(left);
        let mut word = String::new();
        let mut chars = expr.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '^' | '_' if chars.peek().is_some_and(|d| d.is_ascii_digit()) => {
                    let digits = if c == '^' {
                        "⁰¹²³⁴⁵⁶⁷⁸⁹"
                    } else {
                        "₀₁₂₃₄₅₆₇₈₉"
                    };
                    word.push(
                        digits
                            .chars()
                            .nth(chars.next().unwrap() as usize - '0' as usize)
                            .unwrap(),
                    );
                }
                '\\' => {
                    let mut name = String::new();
                    while chars.peek().is_some_and(char::is_ascii_alphabetic) {
                        name.push(chars.next().unwrap())
                    }
                    word.push_str(match name.as_str() {
                        "pi" => "π",
                        "alpha" => "α",
                        "beta" => "β",
                        "theta" => "θ",
                        "sum" => "∑",
                        "times" => "×",
                        "cdot" => "·",
                        "leq" => "≤",
                        "geq" => "≥",
                        "neq" => "≠",
                        "infty" => "∞",
                        _ => {
                            word.clear();
                            break;
                        }
                    });
                }
                _ => word.push(c),
            }
        }
        if word.is_empty() || expr.contains(['{', '}']) {
            out.push('$');
            out.push_str(expr);
            out.push('$');
        } else {
            out.push_str(&word)
        }
        rest = end;
    }
    out.push_str(rest);
    out
}

#[test]
fn inline_symbols_keep_unknown_commands() {
    assert_eq!(math_text(r"area $\pi r^2$ for $x_1$"), "area π r² for x₁");
    assert_eq!(math_text(r"$\foo{x}$ and $5"), r"$\foo{x}$ and $5");
}

fn literal_color(s: &str) -> Option<Color32> {
    let expr = s
        .split("//")
        .next()?
        .split_once('=')?
        .1
        .trim()
        .trim_end_matches(';')
        .trim();
    let (kind, args) = expr.split_once('(')?;
    let count = match kind.trim() {
        "float3" | "vec3" | "vec3<f32>" => 3,
        "float4" | "vec4" | "vec4<f32>" => 4,
        _ => return None,
    };
    let mut values = args.strip_suffix(')')?.split(',');
    let mut out = [255; 4];
    for slot in out.iter_mut().take(count) {
        let v = values
            .next()?
            .trim()
            .trim_end_matches('f')
            .parse::<f32>()
            .ok()?;
        if !(0.0..=1.0).contains(&v) {
            return None;
        }
        *slot = (255. * v).round() as u8;
    }
    values
        .next()
        .is_none()
        .then(|| Color32::from_rgb(out[0], out[1], out[2]))
}
#[test]
fn static_shader_colors() {
    assert_eq!(literal_color("color = vec3(1.,0.,0.);"), Some(Color32::RED));
    assert!(literal_color("color = vec3(sample(),0.,0.);").is_none());
    assert!(literal_color("color = texture(uv);").is_none());
}

#[test]
fn document_controls_stay_visible_after_resizing() {
    let mut file = Asset::default();
    file.plot = plot::Plot::Document(markdown("# Notes\nSample", &mut Fields::new()));
    let sides = [Asset::default(), file];
    let ctx = egui::Context::default();
    let mut view = View::default();
    for width in [550., 340., 820.] {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 680.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    chrome::workspace(ui, 450., |ui, tools| {
                        let y = ui.cursor().top();
                        let used = view.show(ui, tools, &sides, 450.);
                        assert!((ui.cursor().top() - y - used).abs() < 0.01);
                    });
                });
            },
        );
        for name in [
            "Find text",
            "Contents",
            "Math symbols",
            "Clip long lines",
            "After",
        ] {
            assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()==name && t.pos.x>=0. && t.pos.x+t.galley.size().x<=width)),"{name} at {width}");
        }
    }
}
