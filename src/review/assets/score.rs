//! Static melody inspection. Neither external DTDs nor instruments are loaded.
use super::*;
use csv::StringRecord;
use formats::field;
use quick_xml::{events::Event, Reader};
type Parts = BTreeMap<String, Vec<Vec<String>>>;
fn add(parts: &mut Parts, id: &str) -> Option<()> {
    if parts.len() >= 64 || id.is_empty() || id.len() > 100 {
        return None;
    }
    parts.entry(id.into()).or_default();
    Some(())
}
fn xml(data: &[u8], fields: &mut Fields) -> Option<Parts> {
    let mut reader = Reader::from_reader(data);
    let mut parts = Parts::new();
    let mut id = String::new();
    let mut tag = Vec::new();
    let mut pitch = String::new();
    let mut octave = String::new();
    let mut accidental = "";
    let mut notes = Vec::new();
    let mut meter = String::new();
    let mut measures = 0;
    for _ in 0..200000 {
        match reader.read_event().ok()? {
            Event::Start(ref e) | Event::Empty(ref e) => {
                tag = e.local_name().as_ref().to_vec();
                let attr = |name: &[u8]| {
                    e.attributes()
                        .take(16)
                        .flatten()
                        .find(|a| a.key.as_ref() == name)
                        .map(|a| {
                            String::from_utf8_lossy(&a.value)
                                .chars()
                                .take(80)
                                .collect::<String>()
                        })
                };
                match tag.as_slice() {
                    b"part" | b"score-part" => {
                        id = attr(b"id")?;
                        add(&mut parts, &id)?;
                    }
                    b"note" => {
                        pitch.clear();
                        octave.clear();
                        accidental = "";
                    }
                    b"measure" => notes.clear(),
                    b"rest" => pitch = "z".into(),
                    b"sound" => {
                        if let Some(v) = attr(b"tempo") {
                            field(fields, &format!("Tempo · {id} · {measures}"), &v)
                        }
                    }
                    _ => (),
                }
            }
            Event::Text(t) => {
                let s = t
                    .decode()
                    .ok()?
                    .trim()
                    .chars()
                    .take(100)
                    .collect::<String>();
                match tag.as_slice() {
                    b"part-name" => field(fields, &format!("Instrument · {id}"), &s),
                    b"step" => pitch = s,
                    b"octave" => octave = s,
                    b"alter" => {
                        accidental = match s.as_str() {
                            "1" => "#",
                            "-1" => "b",
                            _ => "",
                        }
                    }
                    b"beats" => meter = s,
                    b"beat-type" => field(
                        fields,
                        &format!("Meter · {id} · {measures}"),
                        &format!("{meter}/{s}"),
                    ),
                    b"per-minute" => field(fields, &format!("Tempo · {id} · {measures}"), &s),
                    _ => (),
                }
            }
            Event::End(e) => {
                tag.clear();
                match e.local_name().as_ref() {
                    b"note" if notes.len() < 128 => {
                        notes.push(format!("{pitch}{accidental}{octave}"))
                    }
                    b"measure" => {
                        parts.get_mut(&id)?.push(std::mem::take(&mut notes));
                        measures += 1;
                        if measures >= 4096 {
                            break;
                        }
                    }
                    _ => (),
                }
            }
            Event::Eof => break,
            _ => (),
        }
    }
    Some(parts)
}
fn abc(text: &str, fields: &mut Fields) -> Option<Parts> {
    let mut parts = Parts::new();
    let mut id = "Melody".to_string();
    let mut total = 0;
    for line in text.lines().take(10000) {
        let line = line.split('%').next()?.trim();
        if line.is_empty() || line.len() > 4096 {
            continue;
        }
        if line.as_bytes().get(1) == Some(&b':') {
            let v = line[2..].trim();
            match line.as_bytes()[0] {
                b'V' => id = v.chars().take(80).collect(),
                b'M' => field(fields, &format!("Meter · {id} · {total}"), v),
                b'Q' => field(fields, &format!("Tempo · {id} · {total}"), v),
                b'K' => field(fields, "Key", v),
                b'T' => field(fields, "Title", v),
                _ => (),
            }
            continue;
        }
        add(&mut parts, &id)?;
        for bar in line.split('|') {
            let mut notes = vec![];
            let mut chars = bar.chars().peekable();
            let mut acc = "";
            while let Some(c) = chars.next() {
                match c {
                    '"' => {
                        for c in chars.by_ref() {
                            if c == '"' {
                                break;
                            }
                        }
                    }
                    '^' => acc = "#",
                    '_' => acc = "b",
                    '=' => acc = "",
                    'z' | 'x' => notes.push("z".into()),
                    'A'..='G' | 'a'..='g' => {
                        let mut octave = if c.is_ascii_lowercase() { 5i32 } else { 4 };
                        while matches!(chars.peek(), Some(',' | '\'')) {
                            octave += if chars.next() == Some(',') { -1 } else { 1 }
                        }
                        notes.push(format!("{}{acc}{octave}", c.to_ascii_uppercase()));
                        acc = "";
                    }
                    _ => (),
                }
                if notes.len() >= 128 {
                    break;
                }
            }
            if !notes.is_empty() {
                parts.get_mut(&id)?.push(notes);
                total += 1;
                if total >= 4096 {
                    return Some(parts);
                }
            }
        }
    }
    Some(parts)
}
pub(super) fn parse(data: &[u8], ext: &str, f: &mut Fields) -> Option<plot::Plot> {
    let parts = if ext == "abc" {
        abc(std::str::from_utf8(data).ok()?, f)?
    } else {
        xml(data, f)?
    };
    let mut tables = BTreeMap::new();
    field(f, "Score parts", &parts.len().to_string());
    for (id, bars) in parts {
        if bars.is_empty() {
            continue;
        }
        let mut rows = vec![];
        for (n, notes) in bars.iter().enumerate() {
            let s = notes.join(" ");
            field(f, &format!("Measure · {id} · {:04}", n + 1), &s);
            rows.push(StringRecord::from(vec![(n + 1).to_string(), s]));
        }
        tables.insert(
            id,
            grid::Table {
                headers: StringRecord::from(vec!["Measure", "Pitches"]),
                rows,
                keyed: true,
            },
        );
    }
    (!tables.is_empty()).then_some(plot::Plot::Database(tables))
}
pub(super) fn draw(
    ui: &mut Ui,
    tools: &mut Ui,
    tables: [Option<&grid::Table>; 2],
    index: &mut usize,
) {
    let n = tables
        .iter()
        .flatten()
        .map(|t| t.rows.len())
        .max()
        .unwrap_or(0);
    if n == 0 {
        return;
    }
    *index = (*index).clamp(1, n);
    tools.add(egui::Slider::new(index, 1..=n).text("Measure"));
    ui.weak("Treble staff · pitch order only · no rhythm or key signature adjustment");
    for (i, t) in tables.into_iter().enumerate() {
        let Some(notes) = t
            .and_then(|v| v.rows.get(*index - 1))
            .and_then(|row| row.get(1))
        else {
            continue;
        };
        ui.label(["Before", "After"][i]);
        let notes = notes.split_whitespace().collect::<Vec<_>>();
        egui::ScrollArea::horizontal()
            .id_salt(("staff", i))
            .show(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2((notes.len() * 26 + 16) as f32, 110.),
                    egui::Sense::hover(),
                );
                let ink = ui.visuals().text_color();
                let p = ui.painter_at(r);
                for j in 0..5 {
                    p.hline(r.x_range(), r.top() + 36. + 8. * j as f32, (1., ink));
                }
                for (j, note) in notes.iter().enumerate() {
                    let x = r.left() + 16. + j as f32 * 26.;
                    let Some(&first) = note.as_bytes().first() else {
                        continue;
                    };
                    let Some(step) = b"CDEFGAB".iter().position(|&v| v == first) else {
                        p.text(
                            egui::pos2(x, r.center().y),
                            egui::Align2::CENTER_CENTER,
                            "–",
                            egui::FontId::proportional(16.),
                            ink,
                        );
                        continue;
                    };
                    let octave = note[1..]
                        .trim_start_matches(['#', 'b'])
                        .parse::<i32>()
                        .unwrap_or(4)
                        .clamp(2, 6);
                    let y = r.top() + 76. - 4. * ((octave - 4) * 7 + step as i32) as f32;
                    p.circle_filled(egui::pos2(x, y), 3.8, ink);
                    p.vline(x + 3., y - 17. ..=y, (1., ink));
                    p.text(
                        egui::pos2(x, r.bottom() - 2.),
                        egui::Align2::CENTER_BOTTOM,
                        *note,
                        egui::FontId::monospace(11.),
                        ink,
                    );
                }
            });
    }
}
#[test]
fn pitches_and_instruments() {
    let mut f = Fields::new();
    parse(b"M:4/4\nQ:120\nC^D E|z c,", "abc", &mut f).unwrap();
    assert_eq!(f["Measure · Melody · 0001"], "C4 D#4 E4");
    assert_eq!(f["Measure · Melody · 0002"], "z C4");
    parse(br#"<score-partwise><part id="P"><measure><note><pitch><step>D</step><octave>5</octave></pitch></note></measure></part></score-partwise>"#,"musicxml",&mut f).unwrap();
    assert_eq!(f["Measure · P · 0001"], "D5");
}
