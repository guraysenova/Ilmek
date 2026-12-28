use super::*;

#[derive(Default)]
pub(super) struct Controls {
    query: String,
    hex: bool,
    encoding: usize,
    pub(super) align: bool,
    before: bool,
    big: bool,
    width: usize,
    count: usize,
    search: Option<HistoryLoad<Option<usize>>>,
    message: String,
}
#[cfg(test)]
fn needle(query: &str, hex: bool) -> Option<Vec<u8>> {
    encoded(query, hex, 0)
}
fn encoded(query: &str, hex: bool, encoding: usize) -> Option<Vec<u8>> {
    if query.is_empty() || query.len() > 2048 {
        return None;
    }
    if !hex {
        return Some(match encoding {
            1 => query.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            2 => query.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            3 => query
                .chars()
                .map(|c| u8::try_from(c as u32).ok())
                .collect::<Option<Vec<_>>>()?,
            _ => query.as_bytes().to_vec(),
        });
    }
    let s: String = query.split_whitespace().collect();
    if s.is_empty() || s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
// Linear even when long runs of a single byte match almost the whole pattern.
fn find(data: &[u8], pattern: &[u8], offset: usize) -> Option<usize> {
    if pattern.is_empty() || pattern.len() > data.len() {
        return None;
    }
    let mut table = vec![0; pattern.len()];
    let mut j = 0;
    for i in 1..pattern.len() {
        while j > 0 && pattern[i] != pattern[j] {
            j = table[j - 1]
        }
        if pattern[i] == pattern[j] {
            j += 1
        }
        table[i] = j;
    }
    j = 0;
    let mut first = None;
    for (i, &b) in data.iter().enumerate() {
        while j > 0 && b != pattern[j] {
            j = table[j - 1]
        }
        if b == pattern[j] {
            j += 1
        }
        if j == pattern.len() {
            let start = i + 1 - j;
            if start >= offset {
                return Some(start);
            }
            first.get_or_insert(start);
            j = table[j - 1];
        }
    }
    first
}
pub(super) fn shift(a: &[u8], b: &[u8], at: usize) -> Option<String> {
    let n = a.len().abs_diff(b.len());
    if n == 0 {
        return None;
    }
    let (short, long, label) = if a.len() < b.len() {
        (a, b, "Added")
    } else {
        (b, a, "Removed")
    };
    (short[at..] == long[at + n..])
        .then(|| format!("{label} {n} bytes at {at} · remaining bytes match"))
}
#[derive(Clone, Copy)]
pub(super) struct Gap {
    at: usize,
    len: usize,
}
impl Gap {
    pub fn real(self, n: usize) -> Option<usize> {
        if n < self.at {
            Some(n)
        } else if n - self.at < self.len {
            None
        } else {
            Some(n - self.len)
        }
    }
    fn display(self, n: usize) -> usize {
        if n < self.at {
            n
        } else {
            n + self.len
        }
    }
}
pub(super) fn region(regions: &[usize], offset: usize, back: bool) -> Option<usize> {
    if back {
        let end = regions.partition_point(|&n| n < offset);
        regions[..end].last().or_else(|| regions.last()).copied()
    } else {
        let start = regions.partition_point(|&n| n <= offset);
        regions.get(start).or_else(|| regions.first()).copied()
    }
}
impl Controls {
    pub(super) fn cancel_search(&mut self) {
        self.search = None;
        self.message.clear();
    }
    pub(super) fn mapping(&self, pair: &Pair, side: usize) -> Gap {
        let len = if self.align && pair.shift.is_some() {
            pair.sides[1 - side]
                .bytes
                .len()
                .saturating_sub(pair.sides[side].bytes.len())
        } else {
            0
        };
        Gap {
            at: pair.first.unwrap_or(0),
            len,
        }
    }
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        pair: &Pair,
        offset: &mut usize,
        auto: usize,
    ) -> usize {
        ui.horizontal_wrapped(|ui| {
            ui.label("Bytes per row");
            ui.end_row();
            for n in [0, 8, 16, 32] {
                ui.choose(
                    &mut self.width,
                    n,
                    if n == 0 { "Auto".into() } else { n.to_string() },
                );
            }
            ui.end_row();
            let old = self.before;
            let present = pair.sides.each_ref().map(|s| !s.bytes.is_empty());
            if let Some(index) = only_present(present) {
                self.before = index == 0;
            }
            for (i, title) in ["Before", "After"].into_iter().enumerate() {
                ui.add_enabled_ui(present[i], |ui| {
                    ui.choose(&mut self.before, i == 0, title);
                });
            }
            if old != self.before {
                self.search = None;
                self.message.clear()
            }
        });
        if let Some(label) = &pair.shift {
            ui.weak(label);
            if ui
                .checkbox(&mut self.align, "Align common suffix")
                .on_hover_text(
                    "Single insertion or deletion. Navigation uses the longer file’s offsets.",
                )
                .changed()
            {
                self.search = None;
            }
        }
        let find_id = ui.make_persistent_id("find-bytes");
        let data = &pair.sides[usize::from(!self.before)].bytes;
        chrome::heading(ui, "Search");
        chrome::bar(ui, |ui| {
            let previous = self.encoding;
            if !self.hex {
                let encodings = ["UTF-8", "UTF-16 LE", "UTF-16 BE", "Latin-1"];
                chrome::combo(ui, "byte encoding")
                    .selected_text(encodings[self.encoding])
                    .show_ui(ui, |ui| {
                        for (i, title) in encodings.iter().enumerate() {
                            ui.selectable_value(&mut self.encoding, i, *title);
                        }
                    });
            }
            let input = ui
                .add(
                    chrome::field(&mut self.query)
                        .id(find_id)
                        .hint_text(if self.hex {
                            "Hex pairs, e.g. FF 00"
                        } else {
                            "Find text"
                        })
                        .char_limit(2048)
                        .desired_width(135.),
                )
                .named(if self.hex {
                    "Find hexadecimal bytes"
                } else {
                    "Find text in bytes"
                });
            if (previous != self.encoding || input.changed())
                | ui.checkbox(&mut self.hex, "Hex bytes").changed()
            {
                self.search = None;
                self.message.clear()
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter {
                input.request_focus();
            }
            if ui
                .button("Find next")
                .on_hover_text("Enter repeats the search and wraps at the end")
                .clicked()
                || enter
            {
                self.search = Some(HistoryLoad::Idle);
                self.message.clear();
            }
            let mapped = self.mapping(pair, usize::from(!self.before));
            if let Some(job) = &mut self.search {
                let data = data.clone();
                let start = mapped.real(*offset).map_or(mapped.at, |n| n + 1);
                let bytes = encoded(&self.query, self.hex, self.encoding);
                if let Some(hit) = job.get(ui, move || {
                    Ok(find(
                        &data,
                        &bytes.ok_or("Enter encodable text or complete hexadecimal byte pairs.")?,
                        start,
                    ))
                }) {
                    if let Some(n) = *hit {
                        *offset = mapped.display(n);
                    } else {
                        self.message = "No match".into()
                    }
                    self.search = None;
                }
            }
            if !self.message.is_empty() {
                ui.weak(&self.message);
            }
        });
        let mapped = self.mapping(pair, usize::from(!self.before));
        let tail = mapped
            .real(*offset)
            .and_then(|pos| data.get(pos..))
            .unwrap_or_default();
        if !tail.is_empty() {
            ui.collapsing("Copy and interpret bytes", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Byte count");
                    self.count = self.count.clamp(1, tail.len().min(4096));
                    ui.add(egui::DragValue::new(&mut self.count).range(1..=tail.len().min(4096)));
                    let selected = &tail[..self.count];
                    if ui.button("Copy hex").clicked() {
                        ui.ctx().copy_text(
                            selected
                                .iter()
                                .map(|b| format!("{b:02X}"))
                                .collect::<Vec<_>>()
                                .join(" "),
                        );
                    }
                    if let Ok(text) = std::str::from_utf8(selected) {
                        if ui.button("Copy UTF-8").clicked() {
                            ui.ctx().copy_text(text.into());
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.big, "Big endian");
                    for size in [1, 2, 4, 8] {
                        if tail.len() < size {
                            break;
                        }
                        let mut n = 0u64;
                        for i in 0..size {
                            n |= (tail[i] as u64) << (8 * if self.big { size - 1 - i } else { i });
                        }
                        ui.add(egui::Label::new(format!("u{} {n}", size * 8)).wrap());
                    }
                });
            });
        }
        if self.width == 0 {
            auto
        } else {
            self.width
        }
    }
}
#[test]
fn patterns_and_shifts() {
    assert_eq!(find(b"aaaa", b"aaa", 1), Some(1));
    assert_eq!(find(b"aaaa", b"aaa", 2), Some(0));
    assert_eq!(needle("00 ff", true), Some(vec![0, 255]));
    assert!(needle("f", true).is_none());
    assert!(shift(b"abcdef", b"abZZcdef", 2).is_some());
    assert!(shift(b"abZZcdef", b"abcdef", 2).is_some());
    assert!(shift(b"abcdef", b"abZZcdeg", 2).is_none());
}

#[test]
fn aligned_offsets_and_encodings() {
    let map = Gap { at: 1, len: 2 };
    assert_eq!(
        [0, 1, 2, 3, 4].map(|i| map.real(i)),
        [Some(0), None, None, Some(1), Some(2)]
    );
    for i in 0..10 {
        assert_eq!(map.real(map.display(i)), Some(i))
    }
    assert_eq!(encoded("İ", false, 1), Some(vec![48, 1]));
    assert_eq!(encoded("İ", false, 2), Some(vec![1, 48]));
    assert!(encoded("İ", false, 3).is_none());
}

#[test]
fn deleted_file_search_keeps_focus_on_enter() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("old.bin"), b"old").unwrap();
    let pair = Pair::load(
        root.path(),
        [Source::Disk("old.bin".into()), Source::Absent],
    );
    let mut controls = Controls::default();
    controls.query = "old".into();
    let ctx = egui::Context::default();
    let mut offset = 0;
    for frame in 0..3 {
        let mut input = egui::RawInput::default();
        if frame == 2 {
            input.events.push(egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            });
        }
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                controls.draw(ui, &pair, &mut offset, 8);
                let id = ui.make_persistent_id("find-bytes");
                if frame == 0 {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                assert!(ui.memory(|m| m.has_focus(id)));
            });
        });
        assert!(controls.before);
    }
    assert_eq!(find(b"old", b"", 0), None);
}

#[test]
fn region_navigation_wraps_both_ways() {
    let ranges = [2, 8, 20];
    for (at, back, next) in [
        (0, 20, 2),
        (2, 20, 8),
        (6, 2, 8),
        (8, 2, 20),
        (20, 8, 2),
        (99, 20, 2),
    ] {
        assert_eq!(region(&ranges, at, true), Some(back));
        assert_eq!(region(&ranges, at, false), Some(next));
    }
    assert_eq!(region(&[], 0, true), None);
}
