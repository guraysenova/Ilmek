use super::*;
use csv::StringRecord;
#[derive(Clone)]
pub(super) struct Table {
    pub headers: StringRecord,
    pub rows: Vec<StringRecord>,
    pub keyed: bool,
}
#[derive(Default)]
pub(super) struct Grid {
    midi: media::Roll,
    key: Option<usize>,
    sheet: usize,
    table: String,
    initialized: bool,
    sort: Option<usize>,
    reverse: bool,
    filter: usize,
    query: String,
    severity: String,
    measure: usize,
    width: f32,
    manual_width: bool,
    visible_lines: Vec<(usize, usize)>,
    hidden: BTreeSet<usize>,
    rows: Vec<[Option<usize>; 2]>,
    stats: String,
    tolerance: f64,
    distribution: Option<[usize; 16]>,
    dirty: bool,
}
fn keyable(t: &Table, col: usize) -> bool {
    let mut seen = BTreeSet::new();
    t.rows.iter().all(|r| {
        r.get(col)
            .is_some_and(|v| !v.is_empty() && v.len() <= 256 && seen.insert(v))
    })
}
fn align(tables: [Option<&Table>; 2], key: Option<usize>) -> Vec<[Option<usize>; 2]> {
    let mut pairs = Vec::new();
    let mut lookup = BTreeMap::new();
    for (side, table) in tables.into_iter().enumerate() {
        if let Some(table) = table {
            for (i, r) in table.rows.iter().enumerate() {
                let id = key
                    .and_then(|col| r.get(col))
                    .map(str::to_owned)
                    .unwrap_or_else(|| i.to_string());
                let n = *lookup.entry(id).or_insert_with(|| {
                    pairs.push([None; 2]);
                    pairs.len() - 1
                });
                pairs[n][side] = Some(i)
            }
        }
    }
    pairs
}
fn rows<'a>(
    tables: [Option<&'a Table>; 2],
    pair: [Option<usize>; 2],
) -> [Option<&'a StringRecord>; 2] {
    std::array::from_fn(|i| tables[i]?.rows.get(pair[i]?))
}
fn equal(a: Option<&str>, b: Option<&str>, tolerance: f64) -> bool {
    a == b
        || (tolerance > 0.
            && a.and_then(number)
                .zip(b.and_then(number))
                .is_some_and(|(x, y)| (x - y).abs() <= tolerance))
}
fn status(r: [Option<&StringRecord>; 2], tolerance: f64) -> usize {
    match r {
        [None, Some(_)] => 2,
        [Some(_), None] => 3,
        [Some(a), Some(b)]
            if a.len() != b.len()
                || a.iter()
                    .zip(b)
                    .any(|(x, y)| !equal(Some(x), Some(y), tolerance)) =>
        {
            1
        }
        _ => 0,
    }
}
fn number(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}
fn column_width(preferred: f32, manual: bool, available: f32, spacing: f32, cols: usize) -> f32 {
    if manual || cols == 0 {
        return preferred;
    }
    ((available - 70.) / cols as f32 - spacing).clamp(70., preferred.max(70.))
}
impl Grid {
    fn rebuild(&mut self, tables: [Option<&Table>; 2]) {
        self.rows = align(tables, self.key);
        self.rows.retain(|&pair| {
            let r = rows(tables, pair);
            (self.filter == 0 || status(r, self.tolerance) == self.filter)
                && (self.severity.is_empty()
                    || r.iter().flatten().any(|v| {
                        v.get(2)
                            .is_some_and(|s| s.eq_ignore_ascii_case(&self.severity))
                    }))
                && (self.query.is_empty()
                    || r.into_iter()
                        .flatten()
                        .any(|v| v.iter().any(|s| s.contains(&self.query))))
        });
        self.stats.clear();
        self.distribution = None;
        if let Some(col) = self.sort {
            let value = |p: [Option<usize>; 2]| {
                let [a, b] = rows(tables, p);
                b.or(a).and_then(|r| r.get(col)).unwrap_or("")
            };
            let numeric = self.rows.iter().all(|&p| number(value(p)).is_some());
            self.rows.sort_by(|&p, &q| {
                let (a, b) = (value(p), value(q));
                let ord = if numeric {
                    number(a).unwrap().total_cmp(&number(b).unwrap())
                } else {
                    a.cmp(b)
                };
                if self.reverse {
                    ord.reverse()
                } else {
                    ord
                }
            });
            if numeric && !self.rows.is_empty() {
                let (mut min, mut max, mut avg) = (f64::INFINITY, f64::NEG_INFINITY, 0.);
                for &p in &self.rows {
                    let n = number(value(p)).unwrap();
                    min = min.min(n);
                    max = max.max(n);
                    avg += n / self.rows.len() as f64;
                }
                let mut bins = [0; 16];
                if (max - min).is_finite() {
                    for &pair in &self.rows {
                        let n = number(value(pair)).unwrap();
                        let index = if min == max {
                            0
                        } else {
                            (((n - min) / (max - min) * 16.) as usize).min(15)
                        };
                        bins[index] += 1;
                    }
                    self.distribution = Some(bins);
                }
                self.stats = format!("Numeric · min {min} · mean {avg:.4} · max {max}");
            } else {
                self.stats = "Text order".into()
            }
        }
        self.visible_lines.clear();
        for (index, pair) in self.rows.iter().enumerate() {
            for (side, row) in pair.iter().enumerate() {
                if row.is_some() {
                    self.visible_lines.push((index, side))
                }
            }
        }
        self.dirty = false
    }
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        sides: &[Asset; 2],
        height: f32,
    ) -> f32 {
        let sheets = sides
            .iter()
            .filter_map(|s| {
                if let plot::Plot::Sheets(t) = &s.plot {
                    Some(t.keys().copied())
                } else {
                    None
                }
            })
            .flatten()
            .collect::<BTreeSet<_>>();
        if !sheets.is_empty() {
            if !sheets.contains(&self.sheet) {
                self.sheet = *sheets.first().unwrap()
            }
            let old = self.sheet;
            chrome::combo(tools, "sheet")
                .selected_text(format!("Sheet {}", self.sheet))
                .show_ui(tools, |ui| {
                    for n in sheets {
                        ui.selectable_value(&mut self.sheet, n, format!("Sheet {n}"));
                    }
                });
            if old != self.sheet {
                *self = Self {
                    sheet: self.sheet,
                    ..Default::default()
                };
            }
        }
        let names = sides
            .iter()
            .filter_map(|side| match &side.plot {
                plot::Plot::Database(map) => Some(map.keys()),
                _ => None,
            })
            .flatten()
            .collect::<BTreeSet<_>>();
        if let Some(first) = names.first() {
            let before = self.table.clone();
            if !names.contains(&self.table) {
                self.table = (*first).clone();
            }
            chrome::combo(tools, "sqlite-table")
                .selected_text(&self.table)
                .show_ui(tools, |ui| {
                    for name in names {
                        ui.selectable_value(&mut self.table, name.clone(), name);
                    }
                });
            if self.table != before {
                *self = Self {
                    table: self.table.clone(),
                    ..Default::default()
                };
            }
            if sides
                .iter()
                .any(|s| s.bytes.starts_with(b"SQLite format 3"))
            {
                ui.weak(
                    "SQLite sample · up to 100 records per table · physical field order · no WAL",
                );
            } else if sides
                .iter()
                .any(|s| s.fields.contains_key("DuckDB preview"))
            {
                ui.weak("DuckDB · physical storage only, first 512 blocks. No logical rows, WAL or checksum validation.");
            } else if sides.iter().any(|s| s.fields.contains_key("HDF5 preview")) {
                ui.weak("HDF5 · up to 1024 values per array and 8192 total");
            } else {
                if !sides.iter().any(|s| {
                    s.fields.contains_key("Score parts") || s.fields.contains_key("NetCDF")
                }) {
                    ui.weak("Spreadsheet sample · repeated cells and rows are bounded");
                }
            }
        }
        let tables = sides.each_ref().map(|s| match &s.plot {
            plot::Plot::Database(t) => t.get(&self.table),
            plot::Plot::Table(t) => Some(t),
            plot::Plot::Sheets(t) => t.get(&self.sheet),
            _ => None,
        });
        if tables
            .iter()
            .flatten()
            .any(|t| t.headers.get(2) == Some("Severity") && t.headers.get(0) == Some("Event"))
        {
            events::histogram(ui, tables);
            tools.horizontal_wrapped(|ui| {
                ui.label("Severity");
                for level in ["", "TRACE", "DEBUG", "INFO", "WARN", "ERROR", "FATAL"] {
                    self.dirty |= ui
                        .selectable_value(
                            &mut self.severity,
                            level.into(),
                            if level.is_empty() { "All" } else { level },
                        )
                        .changed();
                }
            });
        }
        if tables
            .iter()
            .flatten()
            .any(|t| t.headers.get(0) == Some("Cue") && t.headers.get(1) == Some("Start ms"))
        {
            events::timeline(ui, tables);
        }
        if sides.iter().any(|s| s.fields.contains_key("Score parts")) {
            score::draw(ui, tools, tables, &mut self.measure);
        }
        if sides.iter().any(|s| s.fields.contains_key("MIDI format")) {
            self.midi.show(ui, tools, sides);
        }
        let count = tables
            .iter()
            .flatten()
            .map(|t| t.headers.len())
            .max()
            .unwrap_or(0);
        if count == 0 {
            return 0.;
        }
        let title = |j: usize| {
            tables
                .iter()
                .rev()
                .flatten()
                .find_map(|t| t.headers.get(j))
                .unwrap_or("")
                .chars()
                .take(48)
                .collect::<String>()
        };
        if !self.initialized {
            self.width = 125.;
            self.initialized = true;
            self.key = tables.iter().flatten().all(|t| t.keyed).then_some(0);
            if sides
                .iter()
                .any(|s| s.bytes.starts_with(b"SQLite format 3"))
            {
                for i in 1..count {
                    let label = title(i);
                    if label.starts_with("PK · ")
                        && tables.iter().flatten().all(|t| {
                            t.headers.get(i) == Some(label.as_str())
                                && keyable(t, i)
                                && t.rows.iter().all(|r| r.get(i) != Some("NULL"))
                        })
                    {
                        self.key = Some(i);
                        break;
                    }
                }
            }
            self.dirty = true;
        }
        chrome::heading(tools, "Table");
        chrome::bar(tools, |ui| {
            self.dirty |= ui
                .add(
                    chrome::field(&mut self.query)
                        .desired_width(105.)
                        .hint_text("Find cell")
                        .char_limit(512),
                )
                .named("Find table cell")
                .changed();
            let old = self.key;
            chrome::combo(ui, "grid key")
                .selected_text(
                    self.key
                        .map_or("Row number".into(), |j| format!("Key · {}", title(j))),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.key, None, "Row number");
                    for j in 0..count {
                        ui.add_enabled_ui(tables.iter().flatten().all(|t| keyable(t, j)), |ui| {
                            ui.selectable_value(&mut self.key, Some(j), title(j));
                        });
                    }
                });
            self.dirty |= old != self.key;
            for (i, name) in ["All", "Modified", "Added", "Removed"].iter().enumerate() {
                self.dirty |= ui.choose(&mut self.filter, i, *name).changed();
            }
            ui.menu_button("Columns", |ui| {
                self.dirty|=ui.add(egui::DragValue::new(&mut self.tolerance).speed(0.001).range(0.0..=1e12).prefix("Absolute tolerance ")).on_hover_text("Zero compares exact text. Positive values ignore small numeric differences in the grid, preserving keys and raw properties.").changed();
                if ui.add(egui::Slider::new(&mut self.width, 70.0..=320.).text("Width")).changed(){self.manual_width=true}
                if self.manual_width && ui.button("Fit columns").clicked(){self.manual_width=false;self.width=125.}
                ScrollArea::vertical().max_height(200.).show(ui, |ui| {
                    for j in 0..count {
                        let mut visible = !self.hidden.contains(&j);
                        if ui.checkbox(&mut visible, title(j)).changed() {
                            if visible {
                                self.hidden.remove(&j);
                            } else {
                                self.hidden.insert(j);
                            }
                        }
                    }
                });
            });
        });
        if self.dirty {
            self.rebuild(tables)
        }
        ui.label(format!(
            "{} rows · − Before / + After  {}",
            self.rows.len(),
            self.stats
        ))
        .on_hover_text("Click a header to sort, or a cell or row number to copy.");
        if let Some(bins) = self.distribution {
            let peak = bins.iter().max().copied().unwrap_or(1).max(1);
            let (response, p) =
                ui.allocate_painter(egui::vec2(ui.available_width(), 32.), egui::Sense::hover());
            let r = response.rect;
            for (index, n) in bins.iter().enumerate() {
                let dx = r.width() / 16.;
                let x = r.left() + dx * index as f32;
                let bar = egui::Rect::from_min_max(
                    egui::pos2(x, r.bottom() - r.height() * (*n as f32 / peak as f32)),
                    egui::pos2(x + dx * 0.94, r.bottom()),
                );
                p.rect_filled(bar, 0., interface::accent(ui));
                if response
                    .hover_pos()
                    .is_some_and(|pt| pt.x >= x && pt.x < x + dx)
                {
                    response
                        .clone()
                        .on_hover_text(format!("Bin {} of 16 · {n} values", index + 1));
                }
            }
        }
        let cols = (0..count)
            .filter(|j| !self.hidden.contains(j))
            .collect::<Vec<_>>();
        let gap = ui.spacing().item_spacing.y;
        let line = button_row_height(ui).max(20.);
        let pitch_y = line + gap;
        let max_lines = ((height * 0.4).clamp(90., 340.) / pitch_y).floor().max(3.) as usize;
        let h = pitch_y * max_lines.min(self.visible_lines.len().max(1)) as f32 - gap;
        let width = column_width(
            self.width,
            self.manual_width,
            ui.available_width(),
            ui.spacing().item_spacing.x,
            cols.len(),
        );
        ScrollArea::horizontal().id_salt("table x").show(ui, |ui| {
            ui.set_min_width(70. + (width + ui.spacing().item_spacing.x) * cols.len() as f32);
            let pitch = width + ui.spacing().item_spacing.x;
            let x = ui.cursor().left() + 60. + ui.spacing().item_spacing.x;
            let start = (((ui.clip_rect().left() - x) / pitch).floor() as usize).min(cols.len());
            let end =
                (((ui.clip_rect().right() - x) / pitch).ceil() as usize).clamp(start, cols.len());
            let cols = &cols[start..end];
            let skip = |ui: &mut Ui| {
                if start > 0 {
                    ui.add_space(start as f32 * pitch);
                }
            };
            ui.horizontal(|ui| {
                ui.add_sized([60., line], egui::Label::new("Row"));
                skip(ui);
                for &j in cols {
                    let arrow = if self.sort == Some(j) {
                        if self.reverse {
                            " ↓"
                        } else {
                            " ↑"
                        }
                    } else {
                        ""
                    };
                    if ui
                        .add_sized(
                            [width, line],
                            egui::Button::new(format!("{}{arrow}", title(j))).truncate(),
                        )
                        .on_hover_text(format!("Sort by {}", title(j)))
                        .clicked()
                    {
                        self.reverse = self.sort == Some(j) && !self.reverse;
                        self.sort = Some(j);
                        self.dirty = true;
                    }
                }
            });
            ScrollArea::vertical()
                .id_salt("table y")
                .max_height(h)
                .show_rows(ui, line, self.visible_lines.len(), |ui, range| {
                    for &(i, side) in &self.visible_lines[range] {
                        let pair = self.rows[i];
                        let r = rows(tables, pair);
                        if let Some(row) = r[side] {
                            ui.horizontal(|ui| {
                                let label =
                                    format!("{} {}", ["−", "+"][side], pair[side].unwrap() + 1);
                                let revision = ["Before", "After"][side];
                                let number = pair[side].unwrap() + 1;
                                let copy = ui.add_sized([60., line], egui::Button::new(label));
                                copy.ctx.accesskit_node_builder(copy.id, |n| {
                                    n.set_label(format!("Copy {revision} row {number}"))
                                });
                                if copy
                                    .on_hover_text("Copy row as tab-separated text")
                                    .clicked()
                                {
                                    ui.ctx()
                                        .copy_text(row.iter().collect::<Vec<_>>().join("\t"))
                                }
                                skip(ui);
                                for &j in cols {
                                    let v = row.get(j).unwrap_or("");
                                    let mut text =
                                        egui::RichText::new(v.chars().take(96).collect::<String>());
                                    let changed = !equal(
                                        r[1 - side].and_then(|s| s.get(j)),
                                        row.get(j),
                                        self.tolerance,
                                    );
                                    if changed {
                                        text = text.strong().color(layout::readable_ink(
                                            ui.visuals().panel_fill,
                                            interface::accent(ui),
                                        ))
                                    }
                                    let response = ui.add_sized(
                                        [width, line],
                                        egui::Label::new(text)
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                    );
                                    response.ctx.accesskit_node_builder(response.id, |node| {
                                        let state = if changed { "changed" } else { "unchanged" };
                                        node.set_role(egui::accesskit::Role::Button);
                                        node.set_label(format!(
                                            "{revision} row {number}, {}, {state}, {}",
                                            title(j),
                                            v.chars().take(256).collect::<String>()
                                        ));
                                        node.set_description("Copy cell value");
                                    });
                                    if response.clicked() {
                                        ui.ctx().copy_text(v.to_owned())
                                    }
                                    response.on_hover_ui(|ui| {
                                        ui.label(v.chars().take(2048).collect::<String>());
                                    });
                                }
                            });
                        }
                    }
                });
        });
        h + 112.
    }
}
#[test]
fn keyed_rows_and_filters() {
    let read = |s: &str| data::table(s.as_bytes(), b',', &mut Fields::new()).unwrap();
    let a = read("id,n\na,1\nb,3\nc,2");
    let b = read("id,n\nb,3\na,10\nd,0");
    let tables = [Some(&a), Some(&b)];
    let mut grid = Grid {
        key: Some(0),
        sort: Some(1),
        ..Default::default()
    };
    grid.rebuild(tables);
    assert_eq!(grid.rows.len(), 4);
    assert_eq!(grid.rows[0], [None, Some(2)]);
    grid.filter = 1;
    grid.rebuild(tables);
    assert_eq!(grid.rows, [[Some(0), Some(1)]]);
    assert!(!keyable(&read("id\na\na"), 0));
}

#[test]
fn numeric_tolerance_and_schema() {
    let mut fields = Fields::new();
    let a = data::table(b"id,x\na,2\nb,3\n", b',', &mut fields).unwrap();
    assert_eq!(fields["Column 001"], "number · x");
    let b = data::table(b"id,x\na,2.001\nb,3\n", b',', &mut Fields::new()).unwrap();
    let mut view = Grid {
        sort: Some(1),
        filter: 1,
        ..Default::default()
    };
    view.rebuild([Some(&a), Some(&b)]);
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.distribution.unwrap().iter().sum::<usize>(), 1);
    view.tolerance = 0.01;
    view.rebuild([Some(&a), Some(&b)]);
    assert!(view.rows.is_empty());
    assert!(!equal(Some(""), None, 1.));
}

#[test]
fn narrow_grid_fits_short_tables_and_skips_absent_sides() {
    let width = column_width(125., false, 350., 8., 3);
    assert!(70. + (width + 8.) * 3. <= 350.01);
    assert_eq!(column_width(125., false, 350., 8., 20), 70.);
    assert_eq!(column_width(125., true, 350., 8., 3), 125.);
    let t = data::table(b"id,name\n1,a\n2,b\n", b',', &mut Fields::new()).unwrap();
    let mut grid = Grid::default();
    grid.rebuild([None, Some(&t)]);
    assert_eq!(grid.visible_lines, [(0, 1), (1, 1)]);
    grid.rebuild([Some(&t), None]);
    assert_eq!(grid.visible_lines, [(0, 0), (1, 0)]);
}
