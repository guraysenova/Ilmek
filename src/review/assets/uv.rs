use super::*;
use std::sync::Arc;
type Triangle = [egui::Pos2; 3];
#[derive(Default, Clone)]
pub(super) struct Mapping {
    pub coords: Vec<Option<Triangle>>,
    pub sets: [Vec<Option<Triangle>>; 2],
    pub materials: Vec<usize>,
    pub names: Vec<String>,
    pub maps: BTreeMap<usize, Arc<egui::ColorImage>>,
}
impl Mapping {
    pub fn material(&mut self, name: &str) -> usize {
        if let Some(index) = self.names.iter().position(|n| n == name) {
            return index;
        }
        if self.names.len() >= 512 {
            return usize::MAX;
        }
        self.names.push(name.into());
        self.names.len() - 1
    }
    pub fn texture(
        &mut self,
        root: &Path,
        source: &Source,
        path: &str,
        name: &str,
        fields: &mut Fields,
    ) -> Option<()> {
        let id = self.material(name);
        if id == usize::MAX || self.maps.len() >= 4 {
            return None;
        }
        if path.contains([':', '?', '#']) {
            return None;
        }
        let key = format!("Resource · {path}");
        formats::field(fields, &key, "Blocked path");
        let src = source.related(path)?;
        formats::field(fields, &key, "Missing or over 4 MiB");
        let bytes = src.bytes(root, 4).ok()?;
        formats::field(
            fields,
            &key,
            &format!("{} B · {:x}", bytes.len(), Sha256::digest(&bytes)),
        );
        self.decode(id, bytes, path, name, fields)
    }
    pub fn decode(
        &mut self,
        id: usize,
        bytes: Vec<u8>,
        path: &str,
        name: &str,
        fields: &mut Fields,
    ) -> Option<()> {
        if self.maps.len() >= 4 || bytes.len() > 4194304 || id == usize::MAX {
            return None;
        }
        type Texture = (u32, u32, Arc<egui::ColorImage>);
        thread_local! {static CACHE:std::cell::RefCell<cache::Cache<Texture>>=std::cell::RefCell::new(cache::Cache::new(10*1024*1024));}
        let key = cache::Key::new(&bytes, "texture", 1024);
        let hit = CACHE.with(|c| c.borrow_mut().get(&key));
        let (width, height, pixels) = if let Some(hit) = hit {
            hit
        } else {
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .ok()?;
            let mut limits = image::Limits::default();
            limits.max_image_height = Some(4096);
            limits.max_image_width = Some(4096);
            limits.max_alloc = Some(settings::current().raster_limit().min(80 * 1024 * 1024));
            reader.limits(limits);
            let image = reader.decode().ok()?;
            let (width, height) = (image.width(), image.height());
            let image = if image.width().max(image.height()) > 1024 {
                image.thumbnail(1024, 1024)
            } else {
                image
            }
            .into_rgba8();
            let len = image.len();
            let item = (
                width,
                height,
                Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    &image,
                )),
            );
            CACHE.with(|c| c.borrow_mut().put(key, &item, len));
            item
        };
        formats::field(
            fields,
            &format!("Texture · {name}"),
            &format!("{} × {} · {path}", width, height),
        );
        formats::field(
            fields,
            &format!("Texture RGBA8 bytes · {name}"),
            &(width as u64 * height as u64 * 4).to_string(),
        );
        self.maps.insert(id, pixels);
        Some(())
    }
}
pub(super) fn coordinate(token: &str, uv: &[Option<egui::Pos2>]) -> Option<egui::Pos2> {
    let n = token.split('/').nth(1)?.parse::<isize>().ok()?;
    let id = if n < 0 {
        uv.len().checked_add_signed(n)?
    } else {
        (n as usize).checked_sub(1)?
    };
    *uv.get(id)?
}
#[derive(Default)]
pub(super) struct View {
    pub mode: usize,
    set: Option<usize>,
    islands: bool,
    regions: [Option<Vec<usize>>; 2],
    pub selected: Option<String>,
    pub hidden: BTreeSet<String>,
    textures: [BTreeMap<usize, egui::TextureHandle>; 2],
    checker: Option<egui::TextureHandle>,
    refused: [BTreeSet<usize>; 2],
}
impl View {
    pub fn suspend(&mut self) {
        self.textures = Default::default();
        self.checker = None;
        self.refused = Default::default();
    }
    pub fn coords<'a>(&self, m: &'a Mapping) -> &'a [Option<Triangle>] {
        self.set.map_or(&m.coords, |i| &m.sets[i])
    }
    pub fn controls(&mut self, ui: &mut Ui, sides: &[Asset; 2]) {
        let maps = sides
            .iter()
            .filter_map(|s| {
                if let plot::Plot::Mapped(_, _, m) = &s.plot {
                    Some(m)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        if maps.is_empty() {
            return;
        }
        if self.refused.iter().any(|ids| !ids.is_empty()) {
            ui.weak("Texture budget reached. Some surfaces use solid colors.");
            for ids in &mut self.refused {
                ids.clear();
            }
        }
        ui.menu_button("UV / materials", |ui| {
            for (i, title) in ["Diffuse", "UV layout", "Checker", "Solid"]
                .into_iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.mode, i, title);
            }
            let previous = self.set;
            if maps.iter().any(|m| m.sets.iter().any(|s| !s.is_empty())) {
                ui.separator();
                ui.selectable_value(&mut self.set, None, "Material UVs");
                for i in 0..2 {
                    if maps.iter().any(|m| !m.sets[i].is_empty()) {
                        ui.selectable_value(&mut self.set, Some(i), format!("UV set {i}"));
                    }
                }
            }
            if self.set != previous {
                self.regions = Default::default();
            }
            if self.mode == 1 {
                ui.checkbox(&mut self.islands, "Color UV islands");
            }
            ui.separator();
            if ui.button("Show all materials").clicked() {
                self.selected = None;
                self.hidden.clear();
            }
            let names = maps.iter().flat_map(|m| &m.names).collect::<BTreeSet<_>>();
            ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                for name in names {
                    ui.horizontal(|ui| {
                        let mut visible = !self.hidden.contains(name);
                        if ui
                            .checkbox(&mut visible, if name.is_empty() { "Default" } else { name })
                            .changed()
                        {
                            self.selected = None;
                            if visible {
                                self.hidden.remove(name);
                            } else {
                                self.hidden.insert(name.clone());
                            }
                        }
                        if ui.button("Solo").clicked() {
                            self.selected = Some(name.clone());
                            self.hidden.remove(name);
                        }
                    });
                }
            });
        });
    }
    pub fn visible(&self, m: &Mapping, index: usize) -> bool {
        let Some(name) = m.materials.get(index).and_then(|i| m.names.get(*i)) else {
            return true;
        };
        !self.hidden.contains(name) && self.selected.as_ref().is_none_or(|n| n == name)
    }
    pub fn texture(
        &mut self,
        p: &egui::Painter,
        m: &Mapping,
        side: usize,
        index: usize,
    ) -> Option<egui::TextureId> {
        let id = *m.materials.get(index)?;
        if self.mode == 2 {
            return Some(
                self.checker
                    .get_or_insert_with(|| {
                        let mut image = egui::ColorImage::new([16, 16], Color32::WHITE);
                        for y in 0..16 {
                            for x in 0..16 {
                                if (x + y) % 2 == 1 {
                                    image[(x, y)] = Color32::from_gray(56)
                                }
                            }
                        }
                        p.ctx().load_texture(
                            "UV checker",
                            image,
                            egui::TextureOptions::NEAREST_REPEAT,
                        )
                    })
                    .id(),
            );
        }
        if self.mode == 3 {
            return None;
        }
        let image = m.maps.get(&id)?;
        if self.refused[side].contains(&id) {
            return None;
        }
        if !self.textures[side].contains_key(&id) && !upload_fits(p.ctx(), image.size, None) {
            self.refused[side].insert(id);
            return None;
        }
        Some(
            self.textures[side]
                .entry(id)
                .or_insert_with(|| {
                    p.ctx().load_texture(
                        "Diffuse",
                        image.clone(),
                        egui::TextureOptions::LINEAR_REPEAT,
                    )
                })
                .id(),
        )
    }
    pub fn layout(
        &mut self,
        p: &egui::Painter,
        r: egui::Rect,
        m: &Mapping,
        side: usize,
        resp: &egui::Response,
    ) {
        let texture = (0..m.coords.len()).find_map(|i| {
            if !self.visible(m, i) {
                return None;
            }
            let id = self.texture(p, m, side, i)?;
            let size = if self.mode == 2 {
                egui::Vec2::splat(16.)
            } else {
                m.maps
                    .get(m.materials.get(i)?)?
                    .size
                    .map(|n| n as f32)
                    .into()
            };
            Some((id, size))
        });
        let size = texture.map_or(egui::Vec2::splat(1.), |(_, size)| size);
        let rect = chrome::image_rect(r, size * chrome::fit(size, r.size()));
        p.rect_filled(rect, 0., Color32::from_gray(45));
        if let Some((id, _)) = texture {
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
            p.image(id, rect, uv, Color32::from_gray(150));
        }
        let coords = self.coords(m);
        if self.islands && self.regions[side].is_none() {
            self.regions[side] = Some(islands(coords));
        }
        for (i, t) in coords.iter().enumerate() {
            let Some(t) = t else { continue };
            if !self.visible(m, i) {
                continue;
            }
            let v = t.map(|q| rect.min + q.to_vec2() * rect.size());
            for j in 0..3 {
                let color = if self.islands {
                    let id = self.regions[side].as_ref().unwrap()[i];
                    [
                        Color32::LIGHT_GREEN,
                        Color32::GOLD,
                        Color32::LIGHT_BLUE,
                        Color32::LIGHT_RED,
                        Color32::WHITE,
                    ][id % 5]
                } else {
                    Color32::LIGHT_GREEN
                };
                p.line_segment([v[j], v[(j + 1) % 3]], (1., color));
            }
        }
        if let Some(pt) = resp.hover_pos().filter(|pt| rect.contains(*pt)) {
            let q = (pt - rect.min) / rect.size();
            resp.clone()
                .on_hover_text(format!("U {:.4} · V {:.4}", q.x, 1. - q.y));
        }
    }
}
#[test]
fn negative_indices() {
    let coords = [Some(egui::pos2(0., 1.)), None];
    assert_eq!(coordinate("1/-2/1", &coords), coords[0]);
    assert!(coordinate("1/0", &coords).is_none());
}

// Adjacency requires a whole matching UV edge. A single shared corner
// does not join charts.
fn islands(coords: &[Option<Triangle>]) -> Vec<usize> {
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut parents = (0..coords.len()).collect::<Vec<_>>();
    let mut edges = BTreeMap::new();
    for (i, t) in coords.iter().enumerate() {
        let Some(t) = t else { continue };
        let pts = t.map(|v| [v.x.to_bits(), v.y.to_bits()]);
        for j in 0..3 {
            let mut key = [pts[j], pts[(j + 1) % 3]];
            if key[0] == key[1] {
                continue;
            }
            key.sort_unstable();
            if let Some(other) = edges.insert(key, i) {
                let a = root(&mut parents, i);
                let b = root(&mut parents, other);
                parents[a.max(b)] = a.min(b);
            }
        }
    }
    (0..coords.len()).map(|i| root(&mut parents, i)).collect()
}

#[test]
fn uv_islands_share_edges_only() {
    let p = egui::pos2;
    let ids = islands(&[
        Some([p(0., 0.), p(1., 0.), p(1., 1.)]),
        Some([p(1., 1.), p(1., 0.), p(2., 1.)]),
        Some([p(2., 1.), p(3., 1.), p(3., 2.)]),
    ]);
    assert_eq!(ids, [0, 0, 2]);
}

#[test]
fn texture_reuse_follows_dependency_content() {
    use image::ImageEncoder;
    let mut mapping = Mapping::default();
    let mut fields = Fields::default();
    for (i, r) in [50, 50, 140].into_iter().enumerate() {
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[r, 10, 10, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        mapping
            .decode(i, png, "albedo.png", "wall", &mut fields)
            .unwrap();
    }
    assert!(Arc::ptr_eq(&mapping.maps[&0], &mapping.maps[&1]));
    assert_ne!(mapping.maps[&1].pixels, mapping.maps[&2].pixels);
}
