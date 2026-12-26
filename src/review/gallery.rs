use super::*;

#[derive(Default)]
struct Tile {
    image: HistoryLoad<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
}
#[derive(Default)]
pub(crate) struct Gallery {
    enabled: bool,
    compact: bool,
    order: usize,
    cursor: usize,
    filter: String,
    scale: usize,
    root: PathBuf,
    tiles: BTreeMap<(usize, String), Tile>,
}
impl Gallery {
    pub fn toggle(&mut self, ui: &mut Ui, root: &Path) {
        if self.root != root {
            self.tiles.clear();
            self.filter.clear();
            self.scale = options(ui.ctx()).thumbnails.min(2);
            self.root = root.to_owned()
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .toggle_value(&mut self.enabled, "Asset gallery")
                .clicked()
            {
                self.tiles.clear()
            }
            if self.enabled {
                ui.toggle_value(&mut self.compact, "Compact list");
                egui::ComboBox::from_id_salt("gallery order")
                    .selected_text(["File order", "Name", "Type", "Status"][self.order])
                    .show_ui(ui, |ui| {
                        for (i, label) in ["File order", "Name", "Type", "Status"]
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
        mut entries: Vec<(usize, String, Source)>,
        height: f32,
    ) -> Option<usize> {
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
        if !entries.is_empty() {
            self.cursor = self.cursor.min(entries.len() - 1);
            let mut select = false;
            ui.horizontal_wrapped(|ui| {
                let response = ui
                    .button(format!("Browse {}/{}", self.cursor + 1, entries.len()))
                    .on_hover_text(
                        "Focus with Tab or click. Use arrow keys to move, Enter to open.",
                    );
                if response.clicked() {
                    response.request_focus();
                }
                if response.has_focus() {
                    let delta = ui.input(|i| {
                        if i.key_pressed(egui::Key::ArrowRight)
                            || i.key_pressed(egui::Key::ArrowDown)
                        {
                            1
                        } else if i.key_pressed(egui::Key::ArrowLeft)
                            || i.key_pressed(egui::Key::ArrowUp)
                        {
                            -1
                        } else {
                            0
                        }
                    });
                    self.cursor = self
                        .cursor
                        .saturating_add_signed(delta)
                        .min(entries.len() - 1);
                    select = ui.input(|i| i.key_pressed(egui::Key::Enter));
                }
                ui.add(egui::Label::new(&entries[self.cursor].1).truncate());
            });
            if select {
                return Some(entries[self.cursor].0);
            }
        }
        if self.compact || options(ui.ctx()).no_thumbnails {
            self.tiles.clear();
            if entries.is_empty() {
                ui.weak("No matching assets");
            }
            let mut selected = None;
            ScrollArea::vertical()
                .id_salt("gallery rows")
                .max_height(height)
                .show_rows(ui, 22., entries.len(), |ui, range| {
                    for row in range {
                        let (index, label, source) = &entries[row];
                        let response = ui
                            .add_sized(
                                [ui.available_width(), 21.],
                                egui::Button::new(label).truncate().frame(false),
                            )
                            .on_hover_text(source.name());
                        if response.clicked() {
                            selected = Some(*index);
                        }
                        response.context_menu(|ui| {
                            if ui.button("Copy repository path").clicked() {
                                ui.ctx().copy_text(source.name().to_owned());
                                ui.close_menu();
                            }
                        });
                    }
                });
            return selected;
        }
        let size = [64_f32, 112., 42.][self.scale];
        let cols = (ui.available_width() / (size * 1.65)).floor().max(1.) as usize;
        let mut selected = None;
        let mut visible = BTreeSet::new();
        if entries.is_empty() {
            ui.weak("No matching assets");
        }
        ScrollArea::vertical()
            .id_salt("gallery")
            .max_height(height.max(size + 32.))
            .show_rows(ui, size + 28., entries.len().div_ceil(cols), |ui, range| {
                for row in range {
                    ui.columns(cols, |columns| {
                        for (col, ui) in columns.iter_mut().enumerate() {
                            let Some((index, label, src)) = entries.get(row * cols + col) else {
                                continue;
                            };
                            let key = (*index, label.clone());
                            visible.insert(key.clone());
                            let tile = self.tiles.entry(key).or_default();
                            ui.push_id(index, |ui| {
                                ui.allocate_ui(egui::vec2(ui.available_width(), size), |ui| {
                                    if tile.texture.is_none() {
                                        let p = self.root.clone();
                                        let src = src.clone();
                                        if let Some(img) = tile.image.thumbnail(ui, move || {
                                            assets::thumb::thumbnail(&p, src)
                                        }) {
                                            tile.texture = Some(ui.ctx().load_texture(
                                                "gallery",
                                                img.clone(),
                                                Default::default(),
                                            ));
                                        }
                                    }
                                    if let Some(tex) = &tile.texture {
                                        if ui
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
                                            .on_hover_text(label)
                                            .clicked()
                                        {
                                            selected = Some(*index)
                                        }
                                    }
                                });
                                if ui
                                    .add(egui::Button::new(label).truncate())
                                    .on_hover_text(label)
                                    .clicked()
                                {
                                    selected = Some(*index)
                                }
                            });
                        }
                    });
                }
            });
        self.tiles.retain(|k, _| visible.contains(k));
        selected
    }
}
pub(crate) fn picture(src: &Source) -> bool {
    registry::lookup(src.name()).thumbnail
}
