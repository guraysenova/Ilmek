use super::*;
use csv::StringRecord;
use formats::field;
use plot::Plot;
fn clock(t: &str) -> Option<u64> {
    let t = t.split_whitespace().next()?.replace(',', ".");
    let (time, frac) = t.split_once('.')?;
    if frac.is_empty() || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut parts = time.rsplit(':');
    let s = parts.next()?.parse::<u64>().ok()?;
    let m = parts.next()?.parse::<u64>().ok()?;
    let h = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if h > 999 || m >= 60 || s >= 60 || parts.next().is_some() {
        return None;
    }
    Some(
        (h * 3600 + m * 60 + s) * 1000
            + frac.parse::<u64>().ok()? * 10u64.pow(3 - frac.len() as u32),
    )
}
pub(super) fn subtitles(text: &str, fields: &mut Fields) -> Option<Plot> {
    let mut cues = Vec::<(u64, u64, String)>::new();
    let mut active = false;
    for line in text.lines().take(50000) {
        if cues.len() >= 2048 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            active = false;
            continue;
        }
        let cue = if let Some(payload) = line.strip_prefix("Dialogue:") {
            let parts = payload.splitn(10, ',').collect::<Vec<_>>();
            if parts.len() != 10 {
                continue;
            }
            Some((parts[1], parts[2], parts[9]))
        } else {
            line.split_once("-->").map(|(a, b)| (a, b, ""))
        };
        if let Some((a, b, s)) = cue {
            active = false;
            if let (Some(start), Some(end)) = (clock(a), clock(b)) {
                if end >= start {
                    cues.push((start, end, s.chars().take(1024).collect()));
                    active = s.is_empty()
                }
            }
        } else if active {
            let dest = &mut cues.last_mut()?.2;
            if dest.len() < 1024 {
                if !dest.is_empty() {
                    dest.push(' ')
                }
                dest.extend(line.chars().take(1024))
            }
        }
    }
    if cues.is_empty() {
        return None;
    }
    let mut rows = vec![];
    let mut last = 0u64;
    let mut overlaps = 0;
    for (i, (a, b, s)) in cues.into_iter().enumerate() {
        let warning = if a < last {
            overlaps += 1;
            "Overlap or out of order"
        } else {
            ""
        };
        last = last.max(b);
        field(
            fields,
            &format!("Cue {:04}", i + 1),
            &format!("{a}–{b} ms · {s}"),
        );
        rows.push(StringRecord::from(vec![
            (i + 1).to_string(),
            a.to_string(),
            b.to_string(),
            (b - a).to_string(),
            s,
            warning.to_owned(),
        ]));
    }
    field(
        fields,
        "Overlapping or unordered cues",
        &overlaps.to_string(),
    );
    Some(Plot::Table(grid::Table {
        headers: StringRecord::from(vec![
            "Cue",
            "Start ms",
            "End ms",
            "Duration ms",
            "Dialogue",
            "Timing",
        ]),
        rows,
        keyed: true,
    }))
}
pub(super) fn log(text: &str, ext: &str) -> Plot {
    let rows = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(2048)
        .enumerate()
        .map(|(n, line)| {
            let json = if ext != "log" {
                bounded::json(line.as_bytes())
            } else {
                None
            };
            let get = |key: &str| {
                json.as_ref()
                    .and_then(|j| j.get(key))
                    .and_then(|v| v.as_str())
            };
            let level = get("level")
                .or_else(|| {
                    line.split_whitespace()
                        .find(|s| matches!(*s, "ERROR" | "WARN" | "INFO" | "DEBUG" | "TRACE"))
                })
                .unwrap_or("");
            let time = get("timestamp").or_else(|| get("time")).unwrap_or_else(|| {
                line.split_whitespace()
                    .next()
                    .filter(|s| s.contains(':'))
                    .unwrap_or("")
            });
            StringRecord::from(vec![
                (n + 1).to_string(),
                time.chars().take(128).collect(),
                level.chars().take(64).collect(),
                get("message").unwrap_or(line).chars().take(2048).collect(),
                timestamp(time).map(|v| v.to_string()).unwrap_or_default(),
            ])
        })
        .collect();
    Plot::Table(grid::Table {
        headers: StringRecord::from(vec!["Event", "Time", "Severity", "Message", "UTC ms"]),
        rows,
        keyed: true,
    })
}
pub(super) fn har(v: &serde_json::Value, fields: &mut Fields) -> Option<Plot> {
    let mut rows = vec![];
    let mut total = 0.;
    for (i, r) in v["log"]["entries"]
        .as_array()?
        .iter()
        .take(2048)
        .enumerate()
    {
        let time = r["time"].as_f64().filter(|n| *n >= 0.).unwrap_or(0.);
        total += time;
        let url = r["request"]["url"].as_str().unwrap_or("");
        let path = url.split(['?', '#']).next().unwrap_or("");
        let path = path.rsplit('@').next().unwrap_or("");
        let method = r["request"]["method"].as_str().unwrap_or("");
        let status = r["response"]["status"].as_u64().unwrap_or(0);
        field(
            fields,
            &format!("Request {i:04}"),
            &format!("{method} {path} · {status} · {time:.2} ms"),
        );
        rows.push(StringRecord::from(vec![
            (i + 1).to_string(),
            method.into(),
            status.to_string(),
            time.to_string(),
            path.into(),
        ]));
    }
    field(fields, "Sum of request times", &format!("{total:.2} ms"));
    Some(Plot::Table(grid::Table {
        headers: StringRecord::from(vec!["Request", "Method", "Status", "Time ms", "Location"]),
        rows,
        keyed: true,
    }))
}
#[test]
fn cue_parsing() {
    assert_eq!(clock("0:01:00.25"), Some(60250));
    let mut fields = Fields::new();
    let Plot::Table(t) = subtitles(
        "00:00:01,000 --> 00:00:02,500\nA\n\n00:00:02,000 --> 00:00:04,000\nB",
        &mut fields,
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(&t.rows[0][3], "1500");
    assert_eq!(fields["Overlapping or unordered cues"], "1");
}

fn interval(row: &StringRecord) -> Option<(u64, u64)> {
    let a = row.get(1)?.parse().ok()?;
    let b = row.get(2)?.parse().ok()?;
    (a < b).then_some((a, b))
}
pub(super) fn timeline(ui: &mut Ui, tables: [Option<&grid::Table>; 2]) {
    let end = tables
        .iter()
        .flatten()
        .flat_map(|t| t.rows.iter())
        .filter_map(interval)
        .map(|(_, b)| b)
        .max()
        .unwrap_or(1);
    ui.label(format!(
        "Cue timing · Before / After · {:.2} s",
        end as f64 / 1000.
    ));
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().max(1.), 42.),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2., ui.visuals().extreme_bg_color);
    let x = |n: u64| rect.left() + rect.width() * (n as f64 / end as f64) as f32;
    for (i, t) in tables.into_iter().enumerate() {
        let Some(t) = t else { continue };
        for row in &t.rows {
            let Some((a, b)) = interval(row) else {
                continue;
            };
            let r = egui::Rect::from_min_size(
                egui::pos2(x(a), rect.top() + 2. + 20. * i as f32),
                egui::vec2((x(b) - x(a)).max(1.), 17.),
            );
            painter.rect_filled(
                r,
                1.,
                if row.get(5).unwrap_or("").is_empty() {
                    ui.visuals().hyperlink_color
                } else {
                    ui.visuals().warn_fg_color
                },
            );
            if response.hover_pos().is_some_and(|p| r.contains(p)) {
                response
                    .clone()
                    .on_hover_text(format!("{a}–{b} ms  {}", row.get(4).unwrap_or("")));
            }
        }
    }
}
#[test]
fn timeline_excludes_invalid_intervals() {
    assert_eq!(
        interval(&StringRecord::from(vec!["1", "1", "50"])),
        Some((1, 50))
    );
    assert_eq!(interval(&StringRecord::from(vec!["1", "50", "1"])), None);
}

fn timestamp(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s.trim_matches(['[', ']']))
        .ok()
        .map(|t| t.timestamp_millis())
}
pub(super) fn histogram(ui: &mut Ui, tables: [Option<&grid::Table>; 2]) {
    ui.collapsing("Event timeline", |ui| {
        let rows = tables.map(|table| {
            table
                .into_iter()
                .flat_map(|t| t.rows.iter())
                .filter_map(|row| Some((row.get(4)?.parse::<i64>().ok()?, row.get(2)?)))
                .collect::<Vec<_>>()
        });
        let Some(min) = rows.iter().flatten().map(|p| p.0).min() else {
            ui.weak("No RFC 3339 timestamps");
            return;
        };
        let max = rows.iter().flatten().map(|p| p.0).max().unwrap_or(min);
        ui.weak(format!(
            "All timestamped events · {:.3} s · 48 time bins",
            (max - min) as f64 / 1000.
        ));
        for (i, events) in rows.iter().enumerate() {
            let mut bars = [0usize; 48];
            let mut levels = BTreeMap::new();
            for &(time, level) in events {
                bars[((time - min) * 48 / (max - min + 1)) as usize] += 1;
                *levels.entry(level.to_ascii_uppercase()).or_insert(0usize) += 1;
            }
            ui.label(["Before", "After"][i]);
            ui.horizontal_wrapped(|ui| {
                for (k, n) in levels.iter().take(12) {
                    ui.label(format!("{k} {n}"));
                }
            });
            let (r, response) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.), egui::Sense::hover());
            let step = r.width() / 48.;
            let peak = bars.iter().copied().max().unwrap_or(0).max(1) as f32;
            for (j, n) in bars.into_iter().enumerate() {
                let x = r.left() + step * j as f32;
                let bar = egui::Rect::from_min_max(
                    egui::pos2(x, r.bottom() - r.height() * n as f32 / peak),
                    egui::pos2(x + step * 0.9, r.bottom()),
                );
                ui.painter().rect_filled(bar, 0., interface::accent(ui));
                if response.hover_pos().is_some_and(|p| bar.contains(p)) {
                    response.clone().on_hover_text(format!("{n} events"));
                }
            }
        }
    });
}
#[test]
fn offset_equivalence() {
    assert_eq!(
        timestamp("2024-01-01T03:00:00+03:00"),
        timestamp("2024-01-01T00:00:00Z")
    );
    assert!(timestamp("2024-01-01T00:00:00Z").is_some());
    assert!(timestamp("pending").is_none());
}

#[derive(Default)]
pub(super) struct Captions {
    filename: String,
    active: Option<(Source, HistoryLoad<grid::Table>)>,
}
impl Captions {
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        root: &Path,
        sources: &[Source; 2],
        time: f64,
    ) {
        tools.menu_button("Subtitles", |ui| {
            ui.label("Subtitle file relative to the video");
            ui.add(chrome::field(&mut self.filename).hint_text("captions.vtt"));
            for (i, src) in sources.iter().enumerate() {
                let Some(path) = src.related(self.filename.trim()).filter(|p| {
                    matches!(
                        registry::extension(p.name()).as_str(),
                        "srt" | "vtt" | "ass" | "ssa"
                    )
                }) else {
                    continue;
                };
                if ui
                    .button(["Load Before track", "Load After track"][i])
                    .clicked()
                {
                    self.active = Some((path, Default::default()));
                    ui.close_menu();
                }
            }
            if ui.button("Off").clicked() {
                self.active = None;
                ui.close_menu();
            }
        });
        if let Some((src, load)) = &mut self.active {
            let path = root.to_owned();
            let source = src.clone();
            if let Some(table) = load.get(ui, move || {
                let text = source.read(&path)?;
                let Some(Plot::Table(table)) = subtitles(&text, &mut Fields::new()) else {
                    return Err("No valid subtitle cues found".into());
                };
                Ok(table)
            }) {
                let caption = cue_text(table, time as u64);
                ui.add(egui::Label::new(RichText::new(&caption).strong()).truncate())
                    .on_hover_text(caption);
            }
        }
    }
}
fn cue_text(table: &grid::Table, ms: u64) -> String {
    table
        .rows
        .iter()
        .filter_map(|row| {
            let (a, b) = interval(row)?;
            (a <= ms && ms < b).then(|| row.get(4)).flatten()
        })
        .take(3)
        .collect::<Vec<_>>()
        .join(" · ")
}
#[test]
fn captions_end_at_exclusive_boundary() {
    let Plot::Table(t) = subtitles("00:01.000 --> 00:02.000\nExample", &mut Fields::new()).unwrap()
    else {
        panic!()
    };
    assert_eq!(cue_text(&t, 999), "");
    assert_eq!(cue_text(&t, 1000), "Example");
    assert_eq!(cue_text(&t, 2000), "");
}
