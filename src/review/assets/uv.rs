use super::*;
use std::sync::Arc;
type Triangle = [egui::Pos2; 3];
#[derive(Default, Clone)]
pub(super) struct Mapping {
    pub coords: Vec<Option<Triangle>>,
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
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_height = Some(4096);
        limits.max_image_width = Some(4096);
        limits.max_alloc = Some(80 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().ok()?;
        formats::field(
            fields,
            &format!("Texture · {name}"),
            &format!("{} × {} · {path}", image.width(), image.height()),
        );
        formats::field(
            fields,
            &format!("Texture RGBA8 bytes · {name}"),
            &(image.width() as u64 * image.height() as u64 * 4).to_string(),
        );
        let image = if image.width().max(image.height()) > 1024 {
            image.thumbnail(1024, 1024)
        } else {
            image
        }
        .into_rgba8();
        self.maps.insert(
            id,
            Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                &image,
            )),
        );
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
    pub selected: Option<String>,
    pub hidden: BTreeSet<String>,
    textures: [BTreeMap<usize, egui::TextureHandle>; 2],
    checker: Option<egui::TextureHandle>,
}
impl View {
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
        ui.menu_button("UV / materials", |ui| {
            for (i, title) in ["Diffuse", "UV layout", "Checker", "Solid"]
                .into_iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.mode, i, title);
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
                        if ui.small_button("Solo").clicked() {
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
        let rect =
            egui::Rect::from_center_size(r.center(), egui::Vec2::splat(r.width().min(r.height())));
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
        p.rect_filled(rect, 0., Color32::from_gray(45));
        for i in 0..m.coords.len() {
            if self.visible(m, i) {
                if let Some(id) = self.texture(p, m, side, i) {
                    p.image(id, rect, uv, Color32::from_gray(150));
                    break;
                }
            }
        }
        for (i, t) in m.coords.iter().enumerate() {
            let Some(t) = t else { continue };
            if !self.visible(m, i) {
                continue;
            }
            let v = t.map(|q| rect.min + q.to_vec2() * rect.size());
            for j in 0..3 {
                p.line_segment([v[j], v[(j + 1) % 3]], (1., Color32::LIGHT_GREEN));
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
