use super::*;

fn browse_index(current: usize, len: usize, cols: usize, key: egui::Key) -> usize {
    use egui::Key::*;
    let last = len.saturating_sub(1);
    match key {
        Home => 0,
        End => last,
        ArrowUp => current.saturating_sub(cols),
        ArrowDown => current.saturating_add(cols).min(last),
        ArrowLeft => current.saturating_sub(1),
        ArrowRight => current.saturating_add(1).min(last),
        _ => current,
    }
}
#[test]
fn gallery_moves_by_visual_row_and_clamps_short_final_row() {
    use egui::Key::*;
    for (from, key, to) in [
        (1, ArrowDown, 5),
        (5, ArrowUp, 1),
        (3, ArrowDown, 6),
        (6, ArrowRight, 6),
        (5, Home, 0),
        (0, End, 6),
    ] {
        assert_eq!(browse_index(from, 7, 4, key), to);
    }
    assert_eq!(browse_index(2, 7, 1, ArrowDown), 3);
}

#[derive(Default)]
struct Tile {
    image: HistoryLoad<(egui::ColorImage, assets::thumb::Status)>,
    status: assets::thumb::Status,
    texture: Option<egui::TextureHandle>,
}
impl Tile {
    fn update(&mut self, ui: &mut Ui, root: &Path, src: &Source) {
        if self.texture.is_some() {
            return;
        }
        if let HistoryLoad::Ready(Err(reason)) = &self.image {
            if ui
                .small_button("Retry")
                .on_hover_text(format!("{} · {reason}", src.name()))
                .clicked()
            {
                self.image = HistoryLoad::Idle;
            } else {
                return;
            }
        }
        let p = root.to_owned();
        let src = src.clone();
        if let Some((img, _)) = self
            .image
            .thumbnail(ui, move || assets::thumb::preview(&p, src))
        {
            if img.width().max(img.height()) > 80 || img.width().min(img.height()) == 0 {
                self.image = HistoryLoad::Ready(Err("Invalid thumbnail size".into()));
                return;
            }
            // Transfer ownership instead of keeping a second CPU copy per tile.
            let HistoryLoad::Ready(Ok((image, status))) = std::mem::take(&mut self.image) else {
                unreachable!()
            };
            self.status = status;
            self.texture = Some(ui.ctx().load_texture("gallery", image, Default::default()));
        }
    }
}

#[derive(Default)]
pub(crate) struct Gallery {
    enabled: bool,
    compact: bool,
    order: usize,
    sizes: HistoryLoad<Vec<Option<u64>>>,
    size_sources: Vec<Source>,
    cursor: usize,
    filter: String,
    scale: usize,
    root: PathBuf,
    tiles: BTreeMap<(usize, Source), Tile>,
}
impl Gallery {
    pub fn toggle(&mut self, ui: &mut Ui, root: &Path) {
        if self.root != root {
            self.sizes = Default::default();
            self.tiles.clear();
            self.filter.clear();
            self.scale = options(ui.ctx()).thumbnails.min(2);
            self.root = root.to_owned()
        }
        ui.horizontal_wrapped(|ui| {
            chrome::configure(ui);
            if ui.switch(&mut self.enabled, "Asset gallery").clicked() {
                self.sizes = Default::default();
                self.tiles.clear()
            }
            if self.enabled {
                ui.switch(&mut self.compact, "Compact list");
                egui::ComboBox::from_id_salt("gallery order")
                    .selected_text(["File order", "Name", "Type", "Status", "Size ↓"][self.order])
                    .show_ui(ui, |ui| {
                        for (i, label) in ["File order", "Name", "Type", "Status", "Size ↓"]
                            .into_iter()
                            .enumerate()
                        {
                            ui.selectable_value(&mut self.order, i, label);
                        }
                    });
                if ui
                    .small_button(["Medium", "Large", "Small"][self.scale])
                    .on_hover_text("Change thumbnail size")
                    .clicked()
                {
                    self.scale = (self.scale + 1) % 3;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .desired_width(82.)
                        .hint_text("Find asset"),
                );
            }
            if self.enabled && ui.small_button("Refresh thumbnails").clicked() {
                self.sizes = Default::default();
                self.tiles.clear()
            }
        });
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn grid(
        &mut self,
        ui: &mut Ui,
        entries: Vec<(usize, String, Source)>,
        height: f32,
    ) -> Option<usize> {
        self.interactive(ui, entries, height, |_, _| {})
    }
    pub fn interactive(
        &mut self,
        ui: &mut Ui,
        mut entries: Vec<(usize, String, Source)>,
        height: f32,
        mut actions: impl FnMut(&mut Ui, usize),
    ) -> Option<usize> {
        let mut menu = |ui: &mut Ui, index: usize, src: &Source| {
            actions(ui, index);
            if ui.button("Copy repository path").clicked() {
                ui.ctx().copy_text(src.name().to_owned());
                ui.close_menu();
            }
        };
        if self.order == 4 {
            if !self.size_sources.iter().eq(entries.iter().map(|e| &e.2)) {
                self.size_sources = entries.iter().map(|e| e.2.clone()).collect();
                self.sizes = Default::default();
            }
            let inputs = matches!(self.sizes, HistoryLoad::Idle)
                .then(|| (self.root.clone(), self.size_sources.clone()));
            if let Some(sizes) = self.sizes.request(ui, false, move |cancelled| {
                let (root, sources) = inputs.unwrap();
                summary::stored_sizes(&root, sources.iter(), cancelled)
            }) {
                let mut ranked = entries
                    .into_iter()
                    .zip(sizes.iter().copied())
                    .collect::<Vec<_>>();
                ranked.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
                entries = ranked
                    .into_iter()
                    .map(|(mut entry, size)| {
                        if let Some(n) = size {
                            entry.1 = format!("{n} B · {}", entry.1);
                        }
                        entry
                    })
                    .collect();
            }
        } else {
            self.sizes = Default::default();
            self.size_sources.clear();
        }
        if !self.filter.is_empty() {
            let q = self.filter.to_lowercase();
            entries.retain(|e| e.2.name().to_lowercase().contains(&q));
        }
        match self.order {
            1 => entries.sort_by_cached_key(|e| e.2.name().to_lowercase()),
            2 => entries
                .sort_by_cached_key(|e| e.2.name().rsplit('.').next().unwrap_or("").to_lowercase()),
            3 => entries
                .sort_by_cached_key(|e| e.1.strip_suffix(e.2.name()).unwrap_or(&e.1).to_owned()),
            _ => {}
        }
        let compact = self.compact || options(ui.ctx()).no_thumbnails;
        let size = [64_f32, 112., 42.][self.scale];
        let cols = if compact {
            1
        } else {
            (ui.available_width() / (size * 1.65)).floor().max(1.) as usize
        };
        let mut focused = false;
        let mut reveal = false;
        if !entries.is_empty() {
            self.cursor = self.cursor.min(entries.len() - 1);
            let mut select = false;
            ui.horizontal_wrapped(|ui| {
                let response = ui
                    .button("Browse")
                    .on_hover_text("Arrows move by item or row. Home and End jump. Enter opens.");
                if response.clicked() {
                    response.request_focus();
                }
                if response.has_focus() {
                    focused = true;
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            response.id,
                            egui::EventFilter {
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                ..Default::default()
                            },
                        )
                    });
                    ui.input_mut(|input| {
                        use egui::Key::*;
                        for key in [ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Home, End] {
                            if input.consume_key(egui::Modifiers::NONE, key) {
                                self.cursor = browse_index(self.cursor, entries.len(), cols, key);
                                reveal = true;
                            }
                        }
                        select = input.consume_key(egui::Modifiers::NONE, Enter);
                    });
                }
                ui.label(format!("{}/{}", self.cursor + 1, entries.len()));
                let title = &entries[self.cursor].1;
                ui.add(egui::Label::new(title).truncate())
                    .on_hover_text(title);
            });
            if select {
                return Some(entries[self.cursor].0);
            }
        }
        let gap = ui.spacing().item_spacing.y;
        let tile_height = size + gap + button_row_height(ui);
        let scroll = |id, row_height: f32| {
            let area = ScrollArea::vertical().id_salt(id);
            if reveal {
                let y = (self.cursor / cols) as f32 * (row_height + gap);
                area.vertical_scroll_offset((y - (height - row_height).max(0.) * 0.5).max(0.))
            } else {
                area
            }
        };
        if compact {
            self.tiles.clear();
            if entries.is_empty() {
                ui.weak("No matching assets");
            }
            let mut selected = None;
            scroll("gallery rows", 22.).max_height(height).show_rows(
                ui,
                22.,
                entries.len(),
                |ui, range| {
                    for row in range {
                        let (index, label, source) = &entries[row];
                        let response = ui
                            .add_sized(
                                [ui.available_width(), 21.],
                                egui::Button::new(label)
                                    .truncate()
                                    .frame(false)
                                    .selected(focused && row == self.cursor),
                            )
                            .on_hover_text(source.name());
                        if response.clicked() {
                            selected = Some(*index);
                        }
                        response.context_menu(|ui| menu(ui, *index, source));
                    }
                },
            );
            return selected;
        }
        let mut selected = None;
        let mut visible = BTreeSet::new();
        if entries.is_empty() {
            ui.weak("No matching assets");
        }
        scroll("gallery", tile_height)
            .max_height(height.max(tile_height))
            .show_rows(
                ui,
                tile_height,
                entries.len().div_ceil(cols),
                |ui, range| {
                    for row in range {
                        ui.columns(cols, |columns| {
                            for (col, ui) in columns.iter_mut().enumerate() {
                                let Some((index, label, src)) = entries.get(row * cols + col)
                                else {
                                    continue;
                                };
                                let key = (*index, src.clone());
                                // Up to 128 visible 80×80 RGBA textures (3.125 MiB).
                                if visible.len() >= 128 {
                                    if ui
                                        .add(egui::Button::new(label).truncate())
                                        .on_hover_text(label)
                                        .clicked()
                                    {
                                        selected = Some(*index);
                                    }
                                    continue;
                                }
                                visible.insert(key.clone());
                                let tile = self.tiles.entry(key).or_default();
                                ui.push_id(index, |ui| {
                                    ui.allocate_ui(egui::vec2(ui.available_width(), size), |ui| {
                                        tile.update(ui, &self.root, src);
                                        if let Some(tex) = &tile.texture {
                                            let response = ui
                                                .add(
                                                    egui::Image::new(tex)
                                                        .fit_to_exact_size(
                                                            tex.size_vec2()
                                                                * (size / tex.size_vec2().y).min(
                                                                    ui.available_width()
                                                                        / tex.size_vec2().x,
                                                                ),
                                                        )
                                                        .max_width(ui.available_width())
                                                        .sense(egui::Sense::click()),
                                                )
                                                .on_hover_text(label);
                                            response.widget_info(|| {
                                                egui::WidgetInfo::labeled(
                                                    egui::WidgetType::Button,
                                                    true,
                                                    format!("Preview {label}"),
                                                )
                                            });
                                            if response.has_focus() {
                                                ui.painter().rect_stroke(
                                                    response.rect,
                                                    3.,
                                                    (2., interface::accent(ui)),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            response.context_menu(|ui| menu(ui, *index, src));
                                            if response.clicked() {
                                                selected = Some(*index)
                                            }
                                        }
                                    });
                                    let badge = match &tile.image {
                                        HistoryLoad::Ready(Err(reason))
                                            if reason.contains("LFS") =>
                                        {
                                            "LFS unavailable"
                                        }
                                        HistoryLoad::Ready(Err(reason))
                                            if reason.contains("dependency") =>
                                        {
                                            "Check dependencies"
                                        }
                                        _ => tile.status.label(),
                                    };
                                    let title = if badge.is_empty() {
                                        label.clone()
                                    } else {
                                        format!("{badge} · {label}")
                                    };
                                    let response = ui
                                        .add(
                                            egui::Button::new(&title).truncate().selected(
                                                focused && row * cols + col == self.cursor,
                                            ),
                                        )
                                        .on_hover_text(title);
                                    response.context_menu(|ui| menu(ui, *index, src));
                                    if response.clicked() {
                                        selected = Some(*index)
                                    }
                                });
                            }
                        });
                    }
                },
            );
        self.tiles.retain(|k, _| visible.contains(k));
        selected
    }
}
pub(crate) fn picture(src: &Source) -> bool {
    registry::lookup(src.name()).thumbnail
}

#[test]
fn gallery_releases_pixels_and_expires_old_revision() {
    egui::__run_test_ui(|ui| {
        let old = Source::Blob("a:art.png".into());
        let new = Source::Blob("b:art.png".into());
        let mut gallery = Gallery::default();
        for src in [&old, &new] {
            gallery.tiles.insert(
                (0, src.clone()),
                Tile {
                    image: HistoryLoad::Ready(Ok((
                        egui::ColorImage::new([8, 8], Color32::RED),
                        Default::default(),
                    ))),
                    status: Default::default(),
                    texture: None,
                },
            );
        }
        gallery.grid(ui, vec![(0, "art.png".into(), new.clone())], 112.);
        assert_eq!(gallery.tiles.len(), 1);
        let tile = &gallery.tiles[&(0, new)];
        assert!(tile.texture.is_some());
        assert!(matches!(tile.image, HistoryLoad::Idle));
        gallery.compact = true;
        gallery.grid(ui, vec![(0, "art.png".into(), old)], 112.);
        assert!(gallery.tiles.is_empty());
    });
}
