use super::*;
use image::GenericImageView;
use std::{
    io::Cursor,
    sync::mpsc::{self, Receiver},
};

type Frame = (egui::ColorImage, String);
enum Side {
    Suspended(String, std::sync::Arc<egui::ColorImage>),
    Missing,
    Loading(Receiver<Result<(Frame, bool), String>>, std::sync::Arc<u64>),
    Ready(
        egui::TextureHandle,
        String,
        std::sync::Arc<egui::ColorImage>,
        bool,
    ),
    Failed(String),
}
#[derive(Clone, Copy, Default, PartialEq)]
struct Selection {
    tile: Option<[u32; 2]>,
    mip: usize,
    layer: usize,
    face: usize,
    icon: usize,
    ev: i32,
    linear: bool,
}
impl Selection {
    fn key(self) -> usize {
        if let Some([x, y]) = self.tile {
            return (1 << 26) + (y * 16 + x) as usize;
        }
        if self.icon > 0 {
            return (1 << 25) + self.icon;
        }
        if self.ev != 0 || self.linear {
            return (1 << 24) + ((self.ev + 12) as usize) * 2 + usize::from(self.linear);
        }
        (1 << 23) | self.mip | (self.layer << 4) | (self.face << 16)
    }
}
pub(super) struct Images {
    selection: Selection,
    inputs: Option<(PathBuf, [Source; 2])>,
    pub(super) animated: bool,
    pixel: bool,
    actual: bool,
    grid: bool,
    background: Option<Color32>,
    pan: egui::Vec2,
    linked: bool,
    channel: usize,
    repeat: usize,
    packed: usize,
    channels: [HistoryLoad<std::sync::Arc<egui::ColorImage>>; 2],
    filtered: [Option<egui::TextureHandle>; 2],
    fit_width: bool,
    #[cfg(feature = "pdf-preview")]
    page_previews: HistoryLoad<Vec<(usize, egui::ColorImage)>>,
    #[cfg(feature = "pdf-preview")]
    page_textures: Vec<(usize, egui::TextureHandle)>,
    pages: Option<(PathBuf, [Source; 2], usize)>,
    sides: [Side; 2],
    zoom: f32,
    single: Option<usize>,
    compare: usize,
    amount: f32,
    difference: HistoryLoad<(std::sync::Arc<egui::ColorImage>, String)>,
    texture: Option<egui::TextureHandle>,
    threshold: u8,
    gain: u8,
    heat: bool,
    histograms: [HistoryLoad<[[u32; 64]; 4]>; 2],
    manual_after: bool,
    metric: Metric,
    displayed_zoom: f32,
}

#[cfg(test)]
fn decode(bytes: Vec<u8>) -> Result<Frame, String> {
    decode_format(bytes, false)
}
fn source_frame(src: &Source, bytes: Vec<u8>, page: usize) -> Result<Frame, String> {
    selected_frame(src, bytes, page, Selection::default())
}
fn selected_frame(
    src: &Source,
    bytes: Vec<u8>,
    page: usize,
    selection: Selection,
) -> Result<Frame, String> {
    thread_local! {
       static PAGES:std::cell::RefCell<cache::Cache<Frame>>=std::cell::RefCell::new(cache::Cache::new(32*1024*1024));
    }
    let selection = match registry::extension(src.name()).as_str() {
        "icns" => Selection {
            icon: selection.icon,
            ..Default::default()
        },
        "ktx" | "ktx2" => Selection {
            mip: selection.mip,
            layer: selection.layer,
            face: selection.face,
            ..Default::default()
        },
        "hdr" | "exr" => Selection {
            ev: selection.ev,
            linear: selection.linear,
            ..Default::default()
        },
        ext if tiled(ext) => Selection {
            tile: selection.tile,
            ..Default::default()
        },
        _ => Selection::default(),
    };
    let key = cache::Key::new(
        &bytes,
        src.name(),
        if selection == Selection::default() {
            page
        } else {
            selection.key()
        },
    );
    if let Some(frame) = PAGES.with(|store| store.borrow_mut().get(&key)) {
        return Ok(frame);
    }
    let size = bytes.len();
    let mut result = decode_source(src, bytes, page, selection)?;
    result.1 += &format!(" · {size} B");
    PAGES.with(|store| {
        store
            .borrow_mut()
            .put(key, &result, result.0.pixels.len() * 4 + result.1.len())
    });
    Ok(result)
}
fn decode_source(
    src: &Source,
    bytes: Vec<u8>,
    page: usize,
    selection: Selection,
) -> Result<Frame, String> {
    let kind = registry::detect(src.name(), &bytes);
    #[cfg(target_os = "macos")]
    if matches!(kind.as_str(), "avif" | "heic" | "heif") {
        return apple_image(&bytes);
    }
    if registry::camera(&kind) {
        let jpeg = assets::image_info::camera_preview(&bytes)
            .ok_or("No supported embedded JPEG found. RAW development is unavailable.")?;
        let (img, desc) = decode_format(jpeg.to_vec(), false)?;
        return Ok((img, format!("{desc} · embedded JPEG only")));
    }
    if kind == "psd" || kind == "psb" {
        let image=raster::photoshop(&bytes).ok_or("Unsupported composite · requires 8/16-bit RGB or gray, raw or PackBits, up to 16 megapixels")?;
        return Ok(to_frame(image::DynamicImage::ImageRgba8(image)));
    }
    if kind == "icns" {
        return decode_format(
            raster::icon(&bytes, selection.icon).ok_or("No embedded PNG icon")?,
            false,
        );
    }
    if kind == "ktx" || kind == "ktx2" {
        return Ok(to_frame(image::DynamicImage::ImageRgba8(
            raster::texture(&bytes, selection.mip, selection.layer, selection.face).ok_or(
                "Missing mip, layer or face, or unsupported format · requires uncompressed RGB(A)",
            )?,
        )));
    }
    if kind == "pdf" {
        return pdf::render(bytes, page);
    }
    if kind == "svg" || kind == "svgz" {
        return vector::render(&bytes);
    }
    if kind == "ora" || kind == "kra" {
        let png = composite::png(&bytes)
            .ok_or("Saved composite missing, invalid or larger than 16 MiB.")?;
        let (picture, info) = decode_format(png, false)?;
        return Ok((picture, format!("{info} · saved composite")));
    }
    decode_selected(bytes, kind == "tga", selection)
}
pub(super) fn decode_format(bytes: Vec<u8>, tga: bool) -> Result<Frame, String> {
    decode_selected(bytes, tga, Selection::default())
}
fn tiled(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "webp" | "tga" | "qoi"
    )
}
fn decode_selected(bytes: Vec<u8>, tga: bool, selection: Selection) -> Result<Frame, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if tga && reader.format().is_none() {
        reader.set_format(image::ImageFormat::Tga)
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(settings::current().raster_limit());
    reader.limits(limits);
    use image::ImageDecoder as _;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    if decoder.total_bytes() > settings::current().raster_limit() {
        return Err("Decoded image exceeds memory budget".into());
    }
    let orientation = decoder.orientation().ok();
    let mut decoded = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| format!("Cannot preview this image · {e}"))?;
    if let Some(orientation) = orientation {
        decoded.apply_orientation(orientation)
    }
    if let image::DynamicImage::ImageRgb32F(ref mut buf) = decoded {
        for v in buf.as_mut() {
            *v = tone(*v, selection);
        }
    }
    if let image::DynamicImage::ImageRgba32F(ref mut buf) = decoded {
        for p in buf.pixels_mut() {
            for v in &mut p.0[..3] {
                *v = tone(*v, selection)
            }
        }
    }
    if let Some([col, row]) = selection.tile {
        let (x, y) = (col * 1024, row * 1024);
        let (w, h) = decoded.dimensions();
        if x >= w || y >= h {
            return Err(format!(
                "Tile outside {w} × {h} image. Choose another tile or Reset selection."
            ));
        }
        let tile = decoded.crop_imm(x, y, (w - x).min(1024), (h - y).min(1024));
        let (image, _) = to_frame(tile);
        return Ok((
            image,
            format!("Origin {x}, {y} · original {w} × {h} · native pixels"),
        ));
    }
    Ok(to_frame(decoded))
}
fn tone(value: f32, selection: Selection) -> f32 {
    let v = value.max(0.) * 2f32.powi(selection.ev);
    if !v.is_finite() {
        return 1.;
    }
    let n = if selection.linear {
        v.min(1.)
    } else {
        v / (1. + v)
    };
    if n <= 0.0031308 {
        n * 12.92
    } else {
        1.055 * n.powf(1. / 2.4) - 0.055
    }
}
fn to_frame(decoded: image::DynamicImage) -> Frame {
    let (w, h) = decoded.dimensions();
    let thumb = if w.max(h) > 1600 {
        decoded.thumbnail(1600, 1600)
    } else {
        decoded
    };
    let rgba = thumb.into_rgba8();
    (
        egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            &rgba,
        ),
        format!("{w} × {h} px"),
    )
}
fn gesture_zoom(response: &egui::Response, zoom: &mut f32, actual: &mut bool, fit: f32) {
    if let Some(factor) = gesture::factor(response) {
        let base = if *actual {
            1. / (response.ctx.pixels_per_point() * fit.max(0.0001))
        } else {
            *zoom
        };
        *zoom = (base * factor).clamp(0.125, 16.);
        *actual = false;
    }
}
fn image_scale(fit: f32, zoom: f32, pixels_per_point: f32, pixel: bool) -> f32 {
    let scale = fit * zoom;
    if pixel && scale * pixels_per_point >= 1. {
        (scale * pixels_per_point).floor() / pixels_per_point
    } else {
        scale
    }
}
impl Images {
    pub fn supported(sources: &[Source; 2]) -> bool {
        sources.iter().any(|src| registry::lookup(src.name()).image)
    }
    pub fn load(p: &Path, sources: &[Source; 2], ctx: &egui::Context) -> Self {
        Self::page(p, sources, ctx, 1)
    }
    fn page(p: &Path, sources: &[Source; 2], ctx: &egui::Context, page: usize) -> Self {
        Self::selected(p, sources, ctx, page, Selection::default())
    }
    fn selected(
        p: &Path,
        sources: &[Source; 2],
        ctx: &egui::Context,
        page: usize,
        selection: Selection,
    ) -> Self {
        let sides = sources.clone().map(|src| {
            if matches!(src, Source::Absent) {
                return Side::Missing;
            }
            let (tx, rx) = mpsc::channel();
            let p = p.to_owned();
            let ctx = ctx.clone();
            let ticket = generation();
            let pending = std::sync::Arc::downgrade(&ticket);
            schedule(false, &ticket, move || {
                if pending.upgrade().is_none() {
                    return;
                }
                let sent = tx.send(assets::content(&src, &p).and_then(|(bytes, _)| {
                    if pending.strong_count() == 0 {
                        return Err("Image cancelled".into());
                    }
                    if assets::pointer(&bytes).is_some() {
                        return Err(
                            "Git LFS pointer only · open Preview for object details.".into()
                        );
                    }
                    let animated = animated_header(&bytes);
                    selected_frame(&src, bytes, page, selection).map(|frame| (frame, animated))
                }));
                if sent.is_ok() {
                    ctx.request_repaint();
                }
            });
            Side::Loading(rx, ticket)
        });
        let prefs = options(ctx);
        let single = match prefs.layout {
            1 if !matches!(sources[0], Source::Absent) => Some(0),
            2 if !matches!(sources[1], Source::Absent) => Some(1),
            _ => None,
        };
        Self {
            selection,
            inputs: sources
                .iter()
                .any(|s| {
                    tiled(&registry::extension(s.name()))
                        || matches!(
                            registry::extension(s.name()).as_str(),
                            "icns" | "ktx" | "ktx2" | "hdr" | "exr"
                        )
                })
                .then(|| (p.to_owned(), sources.clone())),
            animated: false,
            pixel: defaults(ctx).0,
            actual: false,
            grid: defaults(ctx).3,
            background: match prefs.background {
                1 => Some(Color32::BLACK),
                2 => Some(Color32::WHITE),
                _ => None,
            },
            pan: egui::Vec2::ZERO,
            linked: !defaults(ctx).4,
            channel: 0,
            repeat: 1,
            packed: 0,
            channels: Default::default(),
            filtered: Default::default(),
            fit_width: false,
            #[cfg(feature = "pdf-preview")]
            page_previews: Default::default(),
            #[cfg(feature = "pdf-preview")]
            page_textures: Vec::new(),
            pages: (cfg!(feature = "pdf-preview")
                && sources
                    .iter()
                    .any(|s| s.name().to_ascii_lowercase().ends_with(".pdf")))
            .then(|| (p.to_owned(), sources.clone(), page)),
            sides,
            zoom: 1.,
            single,
            compare: single.map_or(0, |i| i + 1),
            amount: 0.5,
            difference: Default::default(),
            texture: None,
            threshold: 0,
            gain: 1,
            heat: false,
            histograms: Default::default(),
            manual_after: false,
            metric: Metric::Channels,
            displayed_zoom: 1.,
        }
    }
    // Keep the CPU image and navigation while another viewer is selected.
    // A still pending decode is dropped by the owner so its ticket expires.
    pub(super) fn suspend(view: &mut Option<Self>) {
        let Some(images) = view else { return };
        if images.sides.iter().any(|s| matches!(s, Side::Loading(..))) {
            *view = None;
            return;
        }
        for side in &mut images.sides {
            if let Side::Ready(_, info, pixels, _) = side {
                *side = Side::Suspended(std::mem::take(info), pixels.clone());
            }
        }
        images.texture = None;
        images.filtered = Default::default();
        images.channels = Default::default();
        images.difference = Default::default();
        #[cfg(feature = "pdf-preview")]
        {
            images.page_previews = Default::default();
            images.page_textures.clear();
        }
    }

    #[cfg(test)]
    pub fn draw(&mut self, ui: &mut Ui, labels: [&str; 2], height: f32) {
        chrome::workspace(ui, height, |ui, tools| {
            self.draw_with(ui, tools, labels, height)
        })
    }
    pub fn draw_with(&mut self, ui: &mut Ui, tools: &mut Ui, labels: [&str; 2], height: f32) {
        for (i, side) in self.sides.iter_mut().enumerate() {
            if let Side::Suspended(info, pixels) = side {
                if upload_fits(ui.ctx(), pixels.size, None) {
                    let options = if self.pixel {
                        egui::TextureOptions::NEAREST
                    } else {
                        egui::TextureOptions::LINEAR
                    };
                    let tex =
                        ui.ctx()
                            .load_texture(format!("image-resume-{i}"), pixels.clone(), options);
                    *side = Side::Ready(tex, std::mem::take(info), pixels.clone(), self.pixel)
                } else {
                    *side = Side::Failed("Image exceeds the available texture limit".into())
                }
            }
        }
        if let Some((root, sources, page)) = &self.pages {
            let mut next = *page;
            chrome::heading(tools, "Pages");
            chrome::bar(tools, |ui| {
                if ui
                    .add_enabled(next > 1, egui::Button::new("Previous"))
                    .clicked()
                {
                    next -= 1
                }
                ui.label("Page");
                ui.add(egui::DragValue::new(&mut next).range(1..=100000));
                if ui.button("Next").clicked() {
                    next += 1
                }
            });
            #[cfg(feature = "pdf-preview")]
            tools.collapsing("Page thumbnails", |ui| {
                let side = if matches!(sources[1], Source::Absent) {
                    0
                } else {
                    1
                };
                ui.weak(["Before", "After"][side]);
                let source = sources[side].clone();
                let path = root.clone();
                let first = page.saturating_sub(2).max(1);
                if let Some(pages) = self.page_previews.request(ui, true, move |cancelled| {
                    let (bytes, _) = assets::content(&source, &path)?;
                    pdf::thumbnails(bytes, first, cancelled)
                }) {
                    for (number, image) in pages.drain(..) {
                        self.page_textures.push((
                            number,
                            ui.ctx()
                                .load_texture("page thumbnail", image, Default::default()),
                        ));
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (number, tex) in &self.page_textures {
                            if ui
                                .add(egui::ImageButton::new(tex).selected(*number == *page))
                                .on_hover_text(format!("Page {number}"))
                                .clicked()
                            {
                                next = *number;
                            }
                        }
                    });
                }
            });
            if next != *page {
                let mut view = Self::page(root, sources, ui.ctx(), next);
                view.fit_width = self.fit_width;
                view.zoom = self.zoom;
                view.displayed_zoom = self.displayed_zoom;
                view.metric = self.metric;
                view.pixel = self.pixel;
                *self = view;
            }
        }
        let mut pixel = self.pixel;
        chrome::heading(tools, "Comparison");
        tools.vertical(|ui| {
            let labels = [
                "Split",
                "Before",
                "After",
                "Wipe",
                "Overlay",
                "Difference",
                "Blink",
            ];
            let count = if self.sides.iter().all(|s| matches!(s, Side::Ready(..))) {
                labels.len()
            } else {
                3
            };
            let previous = self.compare;
            chrome::combo(ui, "image comparison")
                .width(ui.available_width())
                .selected_text(labels[self.compare])
                .show_ui(ui, |ui| {
                    for (i, label) in labels.iter().take(count).enumerate() {
                        ui.selectable_value(&mut self.compare, i, *label);
                    }
                });
            if previous != self.compare {
                self.single = match self.compare {
                    1 => Some(0),
                    2 => Some(1),
                    _ => None,
                };
            }
            if matches!(self.compare, 3 | 4) {
                let name = if self.compare == 3 {
                    "Wipe position"
                } else {
                    "Overlay opacity"
                };
                chrome::detail(ui, name, &format!("{:.0}%", self.amount * 100.));
                ui.spacing_mut().slider_width = ui.available_width();
                ui.add(egui::Slider::new(&mut self.amount, 0.0..=1.0).show_value(false))
                    .named(name);
            }
        });
        chrome::heading(tools, "Image settings");
        tools.vertical(|ui| {
            if ui
                .checkbox(&mut pixel, "Pixel perfect")
                .on_hover_text("Keep sprite edges sharp at whole physical pixel multiples")
                .changed()
            {
                self.pixel = pixel;
            }
        });
        if let Some((root, sources)) = self.inputs.as_ref().filter(|(_, sources)| {
            sources.iter().any(|source| {
                let ext = registry::extension(source.name());
                matches!(ext.as_str(), "ktx" | "ktx2" | "icns" | "hdr" | "exr") || tiled(&ext)
            })
        }) {
            let has = |kind: &str| {
                sources
                    .iter()
                    .any(|s| registry::extension(s.name()) == kind)
            };
            let mut next = self.selection;
            tools.collapsing("Source and tile settings", |ui| {
                ui.horizontal_wrapped(|ui| {
                    if has("ktx") || has("ktx2") {
                        ui.add(
                            egui::DragValue::new(&mut next.mip)
                                .range(0..=14)
                                .prefix("Mip "),
                        );
                    }
                    if has("ktx2") {
                        ui.add(
                            egui::DragValue::new(&mut next.layer)
                                .range(0..=4095)
                                .prefix("Layer "),
                        );
                        let faces = ["+X", "−X", "+Y", "−Y", "+Z", "−Z","Environment"];
                        chrome::combo(ui, "cube face")
                            .selected_text(faces[next.face])
                            .show_ui(ui, |ui| {
                                for (i, name) in faces.iter().enumerate() {
                                    ui.selectable_value(&mut next.face, i, *name);
                                }
                            });
                    }
                    if has("icns") {
                        ui.add(
                            egui::DragValue::new(&mut next.icon)
                                .range(0..=512)
                                .prefix("PNG "),
                        )
                        .on_hover_text("0 selects the largest embedded PNG");
                    }
                    if has("hdr") || has("exr") {
                        ui.add(
                            egui::DragValue::new(&mut next.ev)
                                .range(-12..=12)
                                .suffix(" EV"),
                        );
                        ui.checkbox(&mut next.linear, "Clip highlights")
                            .on_hover_text("Off uses Reinhard tone mapping");
                    }
                    if sources.iter().any(|src|tiled(&registry::extension(src.name()))){
                        let mut enabled=next.tile.is_some();
                        if ui.checkbox(&mut enabled,"Native tile").on_hover_text("Inspect 1024 × 1024 source pixels at a time. Coordinates start at 0. The full decoder memory limit still applies.").changed(){next.tile=enabled.then_some([0,0]);}
                        if let Some([col,row])=&mut next.tile{
                            ui.add(egui::DragValue::new(col).range(0..=15).prefix("Column "));
                            ui.add(egui::DragValue::new(row).range(0..=15).prefix("Row "));
                        }
                    }
                    if next!=Selection::default() && ui.button("Reset selection").clicked() {
                        next = Selection::default();
                    }
                });
            });
            if next != self.selection {
                let mut view = Self::selected(root, sources, ui.ctx(), 1, next);
                view.fit_width = self.fit_width;
                view.zoom = self.zoom;
                view.displayed_zoom = self.displayed_zoom;
                view.metric = self.metric;
                view.pixel = self.pixel;
                view.compare = self.compare;
                view.single = self.single;
                *self = view;
            }
        }
        tools.push_id("image-stats", |ui| {
            ui.collapsing("Image details and histograms", |ui| {
                for (i, side) in self.sides.iter().enumerate() {
                    if let Side::Ready(_, info, pixels, _) = side {
                        ui.label(format!(
                            "{} · {info} · preview {} × {}",
                            ["Before", "After"][i],
                            pixels.width(),
                            pixels.height()
                        ));
                        ui.weak(format!(
                            "Estimated preview texture · {} KiB RGBA8",
                            pixels.pixels.len() * 4 / 1024
                        ));
                        let input = pixels.clone();
                        if let Some(bins) =
                            self.histograms[i].get(ui, move || Ok(histogram(&input)))
                        {
                            draw_histogram(ui, bins);
                        }
                    }
                }
            });
        });
        tools.collapsing("Background and channels", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.menu_button("Background", |ui| {
                    ui.selectable_value(&mut self.background, None, "Checkerboard");
                    ui.selectable_value(&mut self.background, Some(Color32::BLACK), "Black");
                    ui.selectable_value(&mut self.background, Some(Color32::WHITE), "White");
                    let mut color = self.background.unwrap_or(Color32::GRAY);
                    if ui.color_edit_button_srgba(&mut color).changed() {
                        self.background = Some(color)
                    }
                });
                if self.compare == 0 {
                    ui.checkbox(&mut self.linked, "Link pan");
                }
            });
            if self.compare < 3 {
                let old = self.channel;
                ui.horizontal_wrapped(|ui| {
                    let names = match self.packed {
                        1 => ["RGBA", "Occlusion", "Roughness", "Metallic", "Alpha"],
                        2 => ["RGBA", "Roughness", "Metallic", "Occlusion", "Alpha"],
                        _ => ["RGBA", "R", "G", "B", "Alpha"],
                    };
                    for (i, name) in names.iter().enumerate() {
                        ui.choose(&mut self.channel, i, *name);
                    }
                    ui.menu_button("Texture", |ui| {
                        for (i, title) in ["Channels", "ORM", "RMA"].iter().enumerate() {
                            ui.selectable_value(&mut self.packed, i, *title);
                        }
                        ui.separator();
                        for (i, title) in [
                            "Normal light +Y",
                            "Normal light −Y",
                            "sRGB to linear values",
                            "Linear values to sRGB",
                        ]
                        .iter()
                        .enumerate()
                        {
                            ui.selectable_value(&mut self.channel, i + 5, *title);
                        }
                        ui.separator();
                        ui.add(egui::Slider::new(&mut self.repeat, 1..=8).text("Tiles per edge"));
                        ui.weak("Sampling and difference use the original preview.");
                    });
                    if self.channel >= 5 {
                        ui.weak(
                            ["Normal +Y", "Normal −Y", "Linear values", "sRGB values"]
                                [self.channel - 5],
                        );
                    }
                    ui.checkbox(&mut self.grid, "Grid")
                        .on_hover_text("Visible at 8 points per pixel or larger");
                });
                if old != self.channel {
                    self.channels = Default::default();
                    self.filtered = Default::default()
                }
            }
        });
        chrome::heading(tools, "File details");
        for (i, side) in self.sides.iter().enumerate() {
            if let Side::Ready(_, _, image, _) = side {
                chrome::detail(
                    tools,
                    ["Before", "After"][i],
                    &format!("{} × {}", image.width(), image.height()),
                );
            }
        }
        let old = (self.zoom, self.actual, self.fit_width, self.manual_after);
        egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .corner_radius(9)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.canvas(ui, tools, labels, height, pixel)
            });
        chrome::bar(ui, |ui| {
            ui.strong("Zoom");
            ui.spacing_mut().slider_width = (ui.available_width() * 0.3).clamp(70., 145.);
            let step = zoom_step(ui);
            if step != 0. {
                self.zoom = (self.zoom * step.exp2()).clamp(0.125, 16.);
                self.actual = false;
            }
            if self.compare == 6 && reduced_motion(ui.ctx()) {
                ui.switch(&mut self.manual_after, "Show After")
                    .on_hover_text("Reduced motion · switch manually");
            }
            if ui
                .button("Fit")
                .on_hover_text("Fit (F). Pinch or Ctrl-scroll over the image to zoom.")
                .clicked()
                || shortcut(ui, egui::Key::F)
            {
                self.pan = egui::Vec2::ZERO;
                self.fit_width = false;
                self.zoom = 1.;
                self.actual = false;
            }
            if ui
                .choice(self.fit_width && !self.actual, "Fit width")
                .clicked()
            {
                self.fit_width = true;
                self.actual = false;
                self.zoom = 1.;
                self.pan = egui::Vec2::ZERO;
            }
            if ui
                .choice(self.actual, "1:1")
                .on_hover_text("One display pixel per preview pixel (1)")
                .clicked()
                || shortcut(ui, egui::Key::Num1)
            {
                self.actual = true
            }
            if ui.available_size_before_wrap().x < 200. {
                ui.end_row();
            }
            if ui
                .add(
                    egui::Slider::new(&mut self.zoom, 0.125..=16.0)
                        .logarithmic(true)
                        .suffix("×")
                        .fixed_decimals(1),
                )
                .changed()
            {
                self.actual = false
            }
        });
        if old != (self.zoom, self.actual, self.fit_width, self.manual_after) {
            ui.ctx().request_repaint();
        }
    }
    fn canvas(&mut self, ui: &mut Ui, tools: &mut Ui, labels: [&str; 2], height: f32, pixel: bool) {
        self.displayed_zoom = if pixel || self.actual || reduced_motion(ui.ctx()) {
            self.zoom
        } else {
            smooth_zoom(self.displayed_zoom, self.zoom, ui.input(|i| i.stable_dt))
        };
        if self.displayed_zoom != self.zoom {
            ui.ctx().request_repaint();
        }
        let options = if pixel {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };
        for (i, side) in self.sides.iter_mut().enumerate() {
            if let Side::Loading(rx, ticket) = side {
                match rx.try_recv() {
                    Ok(Ok(((image, info), animated))) => {
                        ui.ctx().request_repaint();
                        if !upload_fits(ui.ctx(), image.size, None) {
                            *side =
                                Side::Failed("Image exceeds the available texture limit".into());
                            continue;
                        }
                        self.animated |= animated;
                        let image = std::sync::Arc::new(image);
                        *side = Side::Ready(
                            ui.ctx().load_texture(
                                format!("image-{ticket}-{i}"),
                                image.clone(),
                                options,
                            ),
                            info,
                            image,
                            pixel,
                        )
                    }
                    Ok(Err(e)) => *side = Side::Failed(e),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        *side = Side::Failed("Image unavailable".into())
                    }
                    _ => (),
                }
            }
        }
        if self.compare != 5 {
            self.texture = None;
            self.difference = HistoryLoad::Idle;
        }
        if self.compare >= 3 && !self.sides.iter().all(|s| matches!(s, Side::Ready(..))) {
            if self.sides.iter().any(|s| matches!(s, Side::Loading(..))) {
                ui.spinner();
                return;
            }
            self.compare = 0;
            self.single = None;
        }
        if self.compare >= 3 {
            self.filtered = Default::default();
            self.channels = Default::default();
            if self.compare == 5 {
                let previous = (self.threshold, self.gain, self.heat, self.metric);
                chrome::heading(tools, "Difference");
                chrome::bar(tools, |ui| {
                    ui.label("Threshold");
                    ui.add(egui::DragValue::new(&mut self.threshold).range(0..=255));
                    ui.label("Gain");
                    ui.add(
                        egui::DragValue::new(&mut self.gain)
                            .range(1..=16)
                            .suffix("×"),
                    );
                    ui.checkbox(&mut self.heat, "Heatmap");
                    ui.choose(&mut self.metric, Metric::Channels, "RGBA")
                        .on_hover_text("Largest channel difference");
                    ui.choose(&mut self.metric, Metric::Luma, "Luma").on_hover_text("Compare Rec. 709 weighted brightness and alpha. Equal brightness can hide hue changes.");
                    ui.choose(&mut self.metric, Metric::Oklab, "Oklab").on_hover_text("Perceptual color distance on black, scaled to 0–255, or the alpha difference if larger");
                });
                if previous != (self.threshold, self.gain, self.heat, self.metric) {
                    self.difference = HistoryLoad::Idle;
                    self.texture = None;
                }
            }
            for side in &mut self.sides {
                if let Side::Ready(tex, _, image, was_pixel) = side {
                    if *was_pixel != pixel {
                        tex.set(image.clone(), options);
                        self.filtered = Default::default();
                        self.texture = None;
                        *was_pixel = pixel;
                    }
                }
            }
            if let [Side::Ready(a, _, aa, _), Side::Ready(b, _, bb, _)] = &self.sides {
                let size = a.size_vec2().max(b.size_vec2());
                let fit = (ui.available_width() / size.x).min(if self.fit_width {
                    f32::INFINITY
                } else {
                    height / size.y
                });
                let scale = if self.actual {
                    1. / ui.ctx().pixels_per_point()
                } else {
                    image_scale(fit, self.displayed_zoom, ui.ctx().pixels_per_point(), pixel)
                };
                let mut summary = if self.compare == 3 {
                    "Drag across the image to move the wipe"
                } else {
                    "Before → After · top-left aligned previews"
                };
                if self.compare == 5 {
                    let (old, new) = (aa.clone(), bb.clone());
                    let (threshold, gain, heat, metric) =
                        (self.threshold, self.gain, self.heat, self.metric);
                    let Some((img, msg)) = self.difference.request(ui, false, move |cancelled| {
                        measure(&old, &new, threshold, gain, heat, metric, cancelled)
                            .map(|(image, text)| (std::sync::Arc::new(image), text))
                    }) else {
                        return;
                    };
                    if !upload_fits(ui.ctx(), img.size, self.texture.as_ref()) {
                        ui.weak("Difference exceeds the available texture limit");
                        return;
                    }
                    summary = msg;
                    self.texture.get_or_insert_with(|| {
                        ui.ctx().load_texture("difference", img.clone(), options)
                    });
                }
                ui.weak(summary);
                let available = egui::vec2(ui.available_width(), height.max(1.));
                ScrollArea::both()
                    .id_salt("combined")
                    .max_height(height)
                    .show(ui, |ui| {
                        let (view, _) = ui
                            .allocate_exact_size(available.max(size * scale), egui::Sense::hover());
                        let rect = chrome::image_rect(view, size * scale);
                        let response = ui.interact(
                            rect,
                            ui.id().with("combined-image"),
                            if self.compare == 3 {
                                egui::Sense::click_and_drag()
                            } else {
                                egui::Sense::hover()
                            },
                        );
                        response.ctx.accesskit_node_builder(response.id, |n| {
                            n.set_role(egui::accesskit::Role::Image);
                            n.set_label(
                                [
                                    "Split",
                                    "Before",
                                    "After",
                                    "Wipe",
                                    "Overlay",
                                    "Difference",
                                    "Blink",
                                ][self.compare],
                            );
                            n.set_description(summary);
                        });
                        gesture_zoom(&response, &mut self.zoom, &mut self.actual, fit);
                        if self.compare == 3 && (response.clicked() || response.dragged()) {
                            if let Some(pos) = response.interact_pointer_pos() {
                                self.amount =
                                    ((pos.x - rect.left()) / rect.width().max(1.)).clamp(0., 1.);
                            }
                        }
                        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                        let p = ui.painter_at(rect);
                        if let Some(color) = self.background {
                            p.rect_filled(rect, 0., color);
                        }
                        if self.compare == 6 {
                            let after = if reduced_motion(ui.ctx()) {
                                self.manual_after
                            } else {
                                let phase = ui.input(|i| i.time) * 1.5;
                                let delay = ((1. - phase.fract()) / 1.5).max(0.008);
                                ui.ctx()
                                    .request_repaint_after(std::time::Duration::from_secs_f64(
                                        delay,
                                    ));
                                phase as usize % 2 != 0
                            };
                            let tex = if after { b } else { a };
                            p.image(
                                tex.id(),
                                egui::Rect::from_min_size(rect.min, tex.size_vec2() * scale),
                                uv,
                                Color32::WHITE,
                            );
                        } else if self.compare == 5 {
                            if let Some(t) = &self.texture {
                                p.image(t.id(), rect, uv, Color32::WHITE);
                            }
                        } else {
                            let mut left = rect;
                            if self.compare == 3 {
                                left.max.x = rect.left() + rect.width() * self.amount;
                            }
                            p.with_clip_rect(left).image(
                                a.id(),
                                egui::Rect::from_min_size(rect.min, a.size_vec2() * scale),
                                uv,
                                Color32::WHITE,
                            );
                            let mut clip = rect;
                            let tint = if self.compare == 3 {
                                clip.min.x += rect.width() * self.amount;

                                Color32::WHITE
                            } else {
                                Color32::from_white_alpha((self.amount * 255.) as u8)
                            };
                            p.with_clip_rect(clip).image(
                                b.id(),
                                egui::Rect::from_min_size(rect.min, b.size_vec2() * scale),
                                uv,
                                tint,
                            );
                            if self.compare == 3 {
                                let middle = egui::pos2(clip.left(), rect.center().y);
                                p.vline(
                                    middle.x,
                                    rect.y_range(),
                                    (3., Color32::from_black_alpha(110)),
                                );
                                p.vline(middle.x, rect.y_range(), (1.5, Color32::WHITE));
                                if rect.width() > 60. && rect.height() > 48. {
                                    let handle = egui::pos2(
                                        middle.x.clamp(rect.left() + 11., rect.right() - 11.),
                                        middle.y,
                                    );
                                    p.circle_filled(handle, 11., Color32::WHITE);
                                    for sign in [-1., 1.] {
                                        let point = handle + egui::vec2(sign * 6., 0.);
                                        for y in [-3., 3.] {
                                            p.line_segment(
                                                [point, handle + egui::vec2(sign * 3., y)],
                                                (1.5, Color32::from_gray(40)),
                                            );
                                        }
                                    }
                                }
                                response
                                    .clone()
                                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                            }
                        }
                        if let Some(pos) = response.hover_pos() {
                            let pt = (pos - rect.min) / scale;
                            let (x, y) = (pt.x as usize, pt.y as usize);
                            response.on_hover_text(format!(
                                "{x}, {y} · RGBA\nBefore {}\nAfter {}",
                                sample(aa, x, y),
                                sample(bb, x, y)
                            ));
                        }
                    });
            }
            return;
        }
        let height = if stacked(ui, self.single) {
            (height * 0.5 - 57.).max(72.)
        } else {
            (height - 52.).max(96.)
        };
        comparison(ui, self.single, |ui, i| {
            let side = &mut self.sides[i];
            let title = format!("{} · {}", ["Before", "After"][i], labels[i]);
            ui.add(egui::Label::new(RichText::new(&title).strong()).truncate())
                .on_hover_text(title);
            match side {
                Side::Missing => {
                    ui.weak(if i == 0 { "New image" } else { "Image removed" });
                }
                Side::Loading(..) | Side::Suspended(..) => {
                    ui.spinner();
                }
                Side::Failed(e) => {
                    ui.weak(e.as_str());
                }
                Side::Ready(tex, info, image, was_pixel) => {
                    if *was_pixel != pixel {
                        tex.set(image.clone(), options);
                        self.filtered = Default::default();
                        *was_pixel = pixel;
                    }
                    let texture = if self.channel > 0 {
                        let input = image.clone();
                        let ch = self.channel - 1;
                        let Some(gray) = self.channels[i].get(ui, move || {
                            Ok(std::sync::Arc::new(channel_image(&input, ch)))
                        }) else {
                            return;
                        };
                        if self.filtered[i].is_none() && !upload_fits(ui.ctx(), gray.size, None) {
                            ui.weak("Channel exceeds the texture budget.");
                            return;
                        }
                        self.filtered[i]
                            .get_or_insert_with(|| {
                                ui.ctx().load_texture("channel", gray.clone(), options)
                            })
                            .id()
                    } else {
                        tex.id()
                    };
                    ui.weak(
                        info.split_once(" · ")
                            .map_or(info.as_str(), |(dims, _)| dims),
                    )
                    .on_hover_text(info.as_str());
                    let size = tex.size_vec2();
                    let repeat = self.repeat as f32;
                    let available = egui::vec2(
                        (ui.available_width() - ui.spacing().scroll.floating_allocated_width)
                            .max(1.),
                        height.max(1.),
                    );
                    let fit = chrome::fit(
                        size,
                        egui::vec2(
                            available.x,
                            if self.fit_width {
                                f32::INFINITY
                            } else {
                                available.y
                            },
                        ),
                    ) / repeat;
                    let scale = if self.actual {
                        1. / ui.ctx().pixels_per_point()
                    } else {
                        image_scale(fit, self.displayed_zoom, ui.ctx().pixels_per_point(), pixel)
                    };
                    let target = size * scale * repeat;
                    let mut scroll = ScrollArea::both().id_salt(("picture", i));
                    if self.linked {
                        scroll = scroll.scroll_offset(self.pan);
                    }
                    let old = self.pan;
                    let output =
                        scroll
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let (view, _) = ui.allocate_exact_size(
                                    available.max(target),
                                    egui::Sense::hover(),
                                );
                                let rect = chrome::image_rect(view, target);
                                let response =
                                    ui.interact(rect, ui.id().with("pixels"), egui::Sense::click());
                                response.ctx.accesskit_node_builder(response.id, |n| {
                                    n.set_role(egui::accesskit::Role::Image);
                                    n.set_label(format!(
                                        "{} image, {} by {} pixels",
                                        ["Before", "After"][i],
                                        image.width(),
                                        image.height()
                                    ));
                                });
                                gesture_zoom(&response, &mut self.zoom, &mut self.actual, fit);
                                if let Some(pos) = response.hover_pos() {
                                    let pt = (pos - rect.min) / scale;
                                    let pt = egui::vec2(
                                        pt.x.rem_euclid(size.x),
                                        pt.y.rem_euclid(size.y),
                                    );
                                    if response.clicked() {
                                        ui.ctx().copy_text(sample(
                                            image,
                                            pt.x as usize,
                                            pt.y as usize,
                                        ));
                                    }
                                    response.on_hover_text(format!(
                                        "{}, {} · RGBA {}",
                                        pt.x as usize,
                                        pt.y as usize,
                                        sample(image, pt.x as usize, pt.y as usize)
                                    ));
                                }
                                let visible = rect.intersect(ui.clip_rect());
                                let painter = ui.painter().with_clip_rect(visible);
                                if let Some(color) = self.background {
                                    painter.rect_filled(visible, 0., color);
                                } else {
                                    for y in ((visible.top() - rect.top()) / 10.) as i32
                                        ..((visible.bottom() - rect.top()) / 10.).ceil() as i32
                                    {
                                        for x in ((visible.left() - rect.left()) / 10.) as i32
                                            ..((visible.right() - rect.left()) / 10.).ceil() as i32
                                        {
                                            let pos = rect.min
                                                + egui::vec2(x as f32 * 10., y as f32 * 10.);
                                            painter.rect_filled(
                                                egui::Rect::from_min_size(
                                                    pos,
                                                    egui::vec2(10., 10.),
                                                ),
                                                0.,
                                                Color32::from_gray(if (x + y) % 2 == 0 {
                                                    180
                                                } else {
                                                    215
                                                }),
                                            );
                                        }
                                    }
                                }
                                for y in 0..self.repeat {
                                    for x in 0..self.repeat {
                                        let tile = egui::Rect::from_min_size(
                                            rect.min
                                                + egui::vec2(x as f32, y as f32) * size * scale,
                                            size * scale,
                                        );
                                        if tile.intersects(visible) {
                                            painter.image(
                                                texture,
                                                tile,
                                                egui::Rect::from_min_max(
                                                    egui::Pos2::ZERO,
                                                    egui::pos2(1., 1.),
                                                ),
                                                Color32::WHITE,
                                            );
                                        }
                                    }
                                }
                                if self.grid && scale >= 8. {
                                    let stroke = (1., Color32::from_black_alpha(105));
                                    for x in ((visible.left() - rect.left()) / scale).floor()
                                        as usize
                                        ..=((visible.right() - rect.left()) / scale).ceil() as usize
                                    {
                                        painter.vline(
                                            rect.left() + x as f32 * scale,
                                            visible.y_range(),
                                            stroke,
                                        );
                                    }
                                    for y in ((visible.top() - rect.top()) / scale).floor() as usize
                                        ..=((visible.bottom() - rect.top()) / scale).ceil() as usize
                                    {
                                        painter.hline(
                                            visible.x_range(),
                                            rect.top() + y as f32 * scale,
                                            stroke,
                                        );
                                    }
                                }
                            });
                    if self.linked
                        && old != output.state.offset
                        && ui.rect_contains_pointer(output.inner_rect)
                    {
                        self.pan = output.state.offset;
                        ui.ctx().request_repaint();
                    }
                }
            }
        });
    }
}

fn animated_header(data: &[u8]) -> bool {
    if data.starts_with(b"RIFF") && data.get(8..16) == Some(b"WEBPVP8X") {
        return data.get(20).is_some_and(|flags| flags & 2 != 0);
    }
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let mut chunks = &data[8..];
    for _ in 0..1024 {
        if chunks.len() < 12 {
            return false;
        }
        match &chunks[4..8] {
            b"acTL" => return true,
            b"IDAT" => return false,
            _ => {}
        }
        let size = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
        let Some(rest) = chunks[12..].get(size..) else {
            return false;
        };
        chunks = rest;
    }
    false
}
#[test]
fn animation_detection() {
    assert!(animated_header(b"RIFF0000WEBPVP8X0000\x02"));
    assert!(animated_header(b"\x89PNG\r\n\x1a\n\0\0\0\x08acTL0000"));
    assert!(!animated_header(b"\x89PNG\r\n\x1a\n\0\0\0\x08IDATacTL"));
}
pub(super) fn thumbnail(root: &Path, src: Source) -> Result<(egui::ColorImage, bool), String> {
    let (bytes, lfs) = assets::content(&src, root)?;
    if assets::pointer(&bytes).is_some() {
        return Err("Git LFS pointer only".into());
    }
    thread_local! {
        static THUMBS:std::cell::RefCell<cache::Cache<egui::ColorImage>>=std::cell::RefCell::new(cache::Cache::new(3*1024*1024));
    }
    let key = cache::Key::new(&bytes, src.name(), 80);
    if let Some(hit) = THUMBS.with(|c| c.borrow_mut().get(&key)) {
        return Ok((hit, lfs.is_some()));
    }
    let (img, _) = source_frame(&src, bytes, 1).map_err(|_| "Unavailable")?;
    let step = img.width().max(img.height()).div_ceil(80);
    let mut out = egui::ColorImage::new(
        [img.width().div_ceil(step), img.height().div_ceil(step)],
        Color32::TRANSPARENT,
    );
    for y in 0..out.height() {
        for x in 0..out.width() {
            out[(x, y)] = img[(x * step, y * step)];
        }
    }
    THUMBS.with(|c| c.borrow_mut().put(key, &out, out.pixels.len() * 4));
    Ok((out, lfs.is_some()))
}

fn histogram(image: &egui::ColorImage) -> [[u32; 64]; 4] {
    let mut bins = [[0; 64]; 4];
    for p in &image.pixels {
        for (channel, value) in bins.iter_mut().zip(p.to_srgba_unmultiplied()) {
            channel[usize::from(value) / 4] += 1;
        }
    }
    bins
}
fn draw_histogram(ui: &mut Ui, bins: &[[u32; 64]; 4]) {
    let peak = bins.iter().flatten().max().copied().unwrap_or(1).max(1) as f32;
    for (name, row, ink) in [
        ("R", &bins[0], Color32::from_rgb(215, 80, 68)),
        ("G", &bins[1], Color32::from_rgb(40, 165, 97)),
        ("B", &bins[2], Color32::from_rgb(65, 133, 226)),
        ("A", &bins[3], ui.visuals().text_color()),
    ] {
        ui.horizontal(|ui| {
            ui.monospace(name);
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().max(1.), 18.),
                egui::Sense::hover(),
            );
            let dx = rect.width() / 64.;
            for (idx, &count) in row.iter().enumerate() {
                let x = rect.left() + idx as f32 * dx;
                let h = rect.height() * count as f32 / peak;
                if count > 0 {
                    ui.painter().rect_filled(
                        egui::Rect::from_min_max(
                            egui::pos2(x, rect.bottom() - h.max(1.)),
                            egui::pos2(x + dx, rect.bottom()),
                        ),
                        0.,
                        ink,
                    );
                }
            }
            if let Some(pos) = response.hover_pos() {
                let i = (((pos.x - rect.left()) / dx) as usize).min(63);
                response.on_hover_text(format!(
                    "{name} {}–{} · {} pixels",
                    i * 4,
                    i * 4 + 3,
                    row[i]
                ));
            }
        });
    }
}
fn channel_image(image: &egui::ColorImage, ch: usize) -> egui::ColorImage {
    let mut out = image.clone();
    for color in &mut out.pixels {
        let rgba = color.to_srgba_unmultiplied();
        *color = match ch {
            0..=3 => Color32::from_gray(rgba[ch]),
            4 | 5 => {
                let [x, y, z, _] = rgba.map(|v| v as f32 / 127.5 - 1.);
                let length = (x * x + y * y + z * z).sqrt().max(1e-5);
                let dot =
                    (-0.4 * x + if ch == 4 { 0.6 * y } else { -0.6 * y } + 0.693 * z) / length;
                Color32::from_gray((255. * dot.clamp(0., 1.)) as u8)
            }
            6 | 7 => {
                let [r, g, b, _] = rgba.map(|v| {
                    let f = v as f32 / 255.;
                    let value = if ch == 6 {
                        if f <= 0.04045 {
                            f / 12.92
                        } else {
                            ((f + 0.055) / 1.055).powf(2.4)
                        }
                    } else if f <= 0.0031308 {
                        f * 12.92
                    } else {
                        1.055 * f.powf(1. / 2.4) - 0.055
                    };
                    (value * 255.).round() as u8
                });
                Color32::from_rgba_unmultiplied(r, g, b, rgba[3])
            }
            _ => *color,
        };
    }
    return out;
}
#[test]
fn alpha_channel() {
    let a = egui::ColorImage::new([1, 1], Color32::from_black_alpha(92));
    assert_eq!(channel_image(&a, 3).pixels[0], Color32::from_gray(92));
}
fn sample(image: &egui::ColorImage, x: usize, y: usize) -> String {
    if x >= image.width() || y >= image.height() {
        return "outside".into();
    }
    let [r, g, b, a] = image[(x, y)].to_srgba_unmultiplied();
    format!("[{r}, {g}, {b}, {a}] #{r:02X}{g:02X}{b:02X}{a:02X}")
}
pub(super) fn difference(
    a: &egui::ColorImage,
    b: &egui::ColorImage,
    threshold: u8,
    gain: u8,
    heat: bool,
) -> Result<Frame, String> {
    measure(a, b, threshold, gain, heat, Metric::Channels, &|| false)
}
#[derive(Clone, Copy, PartialEq)]
enum Metric {
    Channels,
    Luma,
    Oklab,
}

// Premultiplied sRGB is the displayed color over black. Keep opacity
// separate so transparent black and opaque black still compare differently.
fn perceptual_distance(a: [u8; 4], b: [u8; 4]) -> u8 {
    if a == b {
        return 0;
    }
    fn lab([r, g, b, _]: [u8; 4]) -> [f32; 3] {
        let [r, g, b] = [r, g, b].map(egui::ecolor::linear_f32_from_gamma_u8);
        let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
        let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
        let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
        [
            0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
            1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
            0.025904037 * l + 0.78277177 * m - 0.80867577 * s,
        ]
    }
    let squared = lab(a)
        .into_iter()
        .zip(lab(b))
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f32>();
    ((255. * squared.sqrt()).round() as u8).max(a[3].abs_diff(b[3]))
}

fn smooth_zoom(current: f32, target: f32, dt: f32) -> f32 {
    let remaining = (current / target).ln() * (-30. * dt).exp();
    if remaining.abs() < 0.001 {
        target
    } else {
        target * remaining.exp()
    }
}

fn measure(
    a: &egui::ColorImage,
    b: &egui::ColorImage,
    threshold: u8,
    gain: u8,
    heat: bool,
    metric: Metric,
    cancelled: &dyn Fn() -> bool,
) -> Result<Frame, String> {
    let size = [a.width().max(b.width()), a.height().max(b.height())];
    let bytes = size[0]
        .checked_mul(size[1])
        .and_then(|n| n.checked_mul(4))
        .filter(|&n| n as u64 <= settings::current().raster_limit())
        .ok_or("Combined image exceeds the raster budget")?;
    thread_local! {
        static RESULTS:std::cell::RefCell<cache::Cache<Frame>>=std::cell::RefCell::new(cache::Cache::new(8*1024*1024));
    }
    let key = if bytes < 4 * 1024 * 1024 - 1024 && settings::current().cache_percent > 0 {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update([threshold, gain, heat as u8, metric as u8]);
        let mut block = [0u8; 4096];
        for image in [a, b] {
            hash.update(image.width().to_le_bytes());
            hash.update(image.height().to_le_bytes());
            for pixels in image.pixels.chunks(1024) {
                if cancelled() {
                    return Err("Comparison cancelled".into());
                }
                for (dst, src) in block.chunks_exact_mut(4).zip(pixels) {
                    dst.copy_from_slice(&src.to_array());
                }
                hash.update(&block[..pixels.len() * 4]);
            }
        }
        let key = cache::Key::new(&hash.finalize(), "image difference", 1);
        if let Some(hit) = RESULTS.with(|c| c.borrow_mut().get(&key)) {
            return Ok(hit);
        }
        Some(key)
    } else {
        None
    };
    let mut out = egui::ColorImage::new(size, Color32::BLACK);
    let mut changed = 0;
    let mut total = 0;
    let mut bounds = [size[0], size[1], 0, 0];
    for y in 0..size[1] {
        if cancelled() {
            return Err("Comparison cancelled".into());
        }
        for x in 0..size[0] {
            let get = |im: &egui::ColorImage| {
                if x < im.width() && y < im.height() {
                    Some(im[(x, y)].to_array())
                } else {
                    None
                }
            };
            let d = match (get(a), get(b)) {
                (Some(l), Some(r)) if metric == Metric::Luma => {
                    let y = |v: [u8; 4]| {
                        ((2126 * u32::from(v[0])
                            + 7152 * u32::from(v[1])
                            + 722 * u32::from(v[2])
                            + 5000)
                            / 10000) as u8
                    };
                    y(l).abs_diff(y(r)).max(l[3].abs_diff(r[3]))
                }
                (Some(l), Some(r)) if metric == Metric::Oklab => perceptual_distance(l, r),
                (Some(l), Some(r)) => l
                    .into_iter()
                    .zip(r)
                    .map(|(x, y)| x.abs_diff(y))
                    .max()
                    .unwrap(),
                (None, None) => continue,
                _ => 255,
            };
            total += 1;
            if d > threshold {
                changed += 1;
                bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x),
                    bounds[3].max(y),
                ];
                let value = d.saturating_mul(gain);
                out[(x, y)] = if heat {
                    Color32::from_rgb(255, value, 0)
                } else {
                    Color32::from_gray(value)
                };
            }
        }
    }
    let total = total.max(1);
    let mut summary = format!(
        "{changed} of {total} preview pixels changed · {:.2}% · top-left aligned",
        changed as f64 * 100. / total as f64
    );
    if metric == Metric::Oklab {
        summary += " · Oklab and alpha";
    } else if metric == Metric::Luma {
        summary += " · luma and alpha";
    }
    if changed > 0 {
        let [x, y, right, bottom] = bounds;
        summary += &format!(" · bounds ({x}, {y})–({right}, {bottom})");
    }
    let result = (out, summary);
    if let Some(key) = key {
        RESULTS.with(|c| c.borrow_mut().put(key, &result, bytes + result.1.len()));
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixel_zoom_respects_display_scale_and_fit() {
        assert_eq!(image_scale(3.5, 1., 1., true), 3.);
        assert_eq!(image_scale(3.5, 2., 1.5, true) * 1.5, 10.);
        assert_eq!(image_scale(0.25, 1., 2., true), 0.25);
        assert_eq!(image_scale(3.5, 1., 1., false), 3.5);
    }
    #[test]
    fn png_versions_and_alpha() {
        let root = std::env::temp_dir().join(format!("gd-pictures-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| output(&root, args).unwrap();
        git(&["init"]);
        let save = |v: u8| {
            image::RgbaImage::from_pixel(4, 2, image::Rgba([v, 0, 0, 128]))
                .save(root.join("tile.PNG"))
                .unwrap();
            git(&["add", "-A"]);
            git(&[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "commit",
                "--no-gpg-sign",
                "-m",
                "tile",
            ]);
        };
        save(15);
        save(180);
        let mut c = Commit::load(&root, &git(&["rev-parse", "HEAD"])).unwrap();
        let view = c.preview(&root).unwrap();
        assert!(Images::supported(&view.sources));
        let pixels = |s: &Source| decode(s.bytes(&root, 32).unwrap()).unwrap().0.pixels;
        let a = pixels(&view.sources[0]);
        let b = pixels(&view.sources[1]);
        assert_eq!(a.len(), 8);
        assert_eq!(a[0].a(), 128);
        assert_ne!(a, b);
        assert_eq!(b, pixels(&Source::Blob(":0:tile.PNG".into())));
        assert_eq!(b, pixels(&Source::Disk("tile.PNG".into())));
        assert!(decode(vec![0, 1, 2]).is_err());
        // History must keep the parent and commit available in both layouts.
        let ctx = egui::Context::default();
        let mut mode = Mode::Split;
        for mut expanded in [false, true] {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let frame = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        c.show(ui, &root, &mut mode, &mut expanded);
                    });
                });
                let labels: Vec<_> = frame
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect();
                assert!(labels.contains(&if expanded {
                    "Show commits"
                } else {
                    "Expand preview"
                }));
                // Fit appears before the two Git readers have released the checkout.
                if labels.iter().filter(|s| **s == "4 × 2 px").count() == 2 {
                    assert!(labels.contains(&"Fit"));
                    assert!(labels.contains(&"Inspector"));
                    assert!(labels.contains(&"Comparison"));
                    assert!(labels.iter().any(|s| s.contains("Parent ·")));
                    assert!(labels.iter().any(|s| s.contains("Commit ·")));
                    break;
                }
                assert!(std::time::Instant::now() < deadline, "{labels:?}");
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn preview_difference_includes_alpha_and_extent() {
    let a = egui::ColorImage::new([1, 1], Color32::TRANSPARENT);
    let b = egui::ColorImage::new([2, 1], Color32::BLACK);
    let (out, summary) = difference(&a, &b, 0, 1, false).unwrap();
    assert!(difference(&a, &b, 255, 4, true)
        .unwrap()
        .1
        .starts_with("0 of"));
    assert_eq!(out.pixels, [Color32::WHITE; 2]);
    assert!(summary.contains("100.00%"));
}

#[test]
fn histogram_and_union_coverage() {
    let a = egui::ColorImage::new([2, 1], Color32::RED);
    let b = egui::ColorImage::new([1, 2], Color32::RED);
    let bins = histogram(&a);
    assert_eq!(bins[0][63], 2);
    assert_eq!(bins[1][0], 2);
    assert_eq!(bins[3][63], 2);
    assert!(difference(&a, &b, 0, 1, false)
        .unwrap()
        .1
        .contains("2 of 3"));
    let black = egui::ColorImage::new([2, 1], Color32::BLACK);
    assert!(measure(&a, &black, 55, 1, false, Metric::Luma, &|| false)
        .unwrap()
        .1
        .contains("0 of 2"));
    assert!(difference(&a, &black, 55, 1, false)
        .unwrap()
        .1
        .contains("2 of 2"));
}

#[test]
fn thumbnail_tracks_content_at_same_path() {
    let dir = tempfile::tempdir().unwrap();
    for color in [[250, 0, 0, 255], [0, 70, 0, 255]] {
        image::RgbaImage::from_pixel(200, 120, image::Rgba(color))
            .save(dir.path().join("image.png"))
            .unwrap();
        let (thumb, _) = thumbnail(dir.path(), Source::Disk("image.png".into())).unwrap();
        assert!(thumb.width() <= 80 && thumb.height() <= 80);
        assert_eq!(thumb[(0, 0)].to_array(), color);
    }
}

#[test]
fn texture_inspection() {
    let normal = egui::ColorImage::new([1, 1], Color32::from_rgb(128, 255, 128));
    assert!(channel_image(&normal, 4).pixels[0].r() > 140);
    assert_eq!(channel_image(&normal, 5).pixels[0].r(), 0);
    let gray = egui::ColorImage::new([1, 1], Color32::from_gray(128));
    let linear = channel_image(&gray, 6);
    assert_eq!(linear.pixels[0].r(), 55);
    assert_eq!(channel_image(&linear, 7).pixels[0].r(), 128);
}

#[test]
fn hdr_display_mapping() {
    let s = Selection::default();
    let mut encoded = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb32F(image::Rgb32FImage::from_pixel(
        2,
        1,
        image::Rgb([1., 2., 0.]),
    ))
    .write_to(&mut encoded, image::ImageFormat::OpenExr)
    .unwrap();
    let (frame, _) = decode_selected(encoded.into_inner(), false, s).unwrap();
    assert_eq!(frame.size, [2, 1]);
    let pixel = frame.pixels[0];
    assert!((186..=189).contains(&pixel.r()) && pixel.g() > pixel.r() && pixel.b() == 0);
    assert_eq!(tone(-1., s), 0.);
    assert!(tone(1., s) > 0.7 && tone(1., s) < 0.8);
    assert!(tone(1., Selection { ev: 1, ..s }) > tone(1., s));
    assert_ne!(s.key(), Selection { mip: 1, ..s }.key());
}

#[test]
fn perceptual_color_and_cancellation() {
    let red = [255, 0, 0, 255];
    let green = [0, 76, 0, 255];
    assert_eq!(perceptual_distance(red, red), 0);
    assert_eq!(perceptual_distance([0; 4], [0, 0, 0, 180]), 180);
    assert_eq!(perceptual_distance([0, 0, 0, 255], [255; 4]), 255);
    let a = egui::ColorImage::new([2, 2], Color32::RED);
    let b = egui::ColorImage::new([2, 2], Color32::from_rgb(0, 76, 0));
    let run = |metric, threshold| {
        measure(&a, &b, threshold, 1, false, metric, &|| false)
            .unwrap()
            .1
    };
    assert!(run(Metric::Luma, 0).contains("0 of 4"));
    assert!(run(Metric::Oklab, 0).contains("4 of 4"));
    assert!(run(Metric::Oklab, perceptual_distance(red, green)).contains("0 of 4"));
    assert!(measure(&a, &b, 0, 1, false, Metric::Oklab, &|| true).is_err());
}

#[test]
fn zoom_converges_without_overshoot() {
    for target in [0.125, 16.] {
        let mut zoom = 1.;
        for _ in 0..60 {
            let next = smooth_zoom(zoom, target, 1. / 60.);
            assert!((next - target).abs() <= (zoom - target).abs());
            zoom = next;
        }
        assert_eq!(zoom, target);
    }
}

#[test]
fn original_pixel_tile_clips_at_edge() {
    let image = image::RgbaImage::from_fn(2049, 2, |x, _| {
        image::Rgba([if x == 2048 { 255 } else { 0 }, 0, 0, 255])
    });
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    let tile = |x| {
        decode_selected(
            bytes.get_ref().clone(),
            false,
            Selection {
                tile: Some([x, 0]),
                ..Default::default()
            },
        )
    };
    let (edge, _) = tile(2).unwrap();
    assert_eq!(edge.size, [1, 2]);
    assert_eq!(edge[(0, 0)], Color32::RED);
    assert!(tile(3).is_err());
}

#[test]
fn reject_crossed_extents_before_allocating_difference() {
    let a = egui::ColorImage::new([16384, 1], Color32::WHITE);
    let b = egui::ColorImage::new([1, 16384], Color32::WHITE);
    assert!(difference(&a, &b, 0, 1, false).is_err());
}

#[cfg(target_os = "macos")]
fn apple_image(data: &[u8]) -> Result<Frame, String> {
    unsafe extern "C" {
        fn ilmek_imageio(
            input: *const u8,
            len: usize,
            limit: usize,
            out: *mut u8,
            capacity: usize,
            width: *mut usize,
            height: *mut usize,
        ) -> bool;
    }
    if data.get(4..8) != Some(b"ftyp") {
        return Err("Invalid image container".into());
    }
    let limit = settings::current().raster_limit() as usize;
    let mut pixels = vec![0u8; limit.min(2048 * 2048 * 4)];
    let (mut w, mut h) = (0, 0);
    // The bridge borrows both slices for this synchronous call. Its bitmap context
    // writes at most capacity bytes with a four-byte premultiplied RGBA pixel.
    let ok = unsafe {
        ilmek_imageio(
            data.as_ptr(),
            data.len(),
            limit,
            pixels.as_mut_ptr(),
            pixels.len(),
            &mut w,
            &mut h,
        )
    };
    if !ok || w.min(h) == 0 || w.max(h) > 2048 || w * h > pixels.len() / 4 {
        return Err("ImageIO cannot decode this format within the raster limits. Inspect container properties in Preview.".into());
    }
    Ok((
        egui::ColorImage::from_rgba_premultiplied([w, h], &pixels[..w * h * 4]),
        format!("{w} × {h} · macOS ImageIO preview"),
    ))
}
#[cfg(all(test, target_os = "macos"))]
#[test]
fn imageio_rejects_incomplete_containers() {
    assert!(apple_image(b"\0\0\0\x10ftypavif\0\0\0\0").is_err());
    assert!(registry::lookup("demo.heic").image);
}

#[test]
fn hiding_image_releases_texture_and_preserves_navigation() {
    let ctx = egui::Context::default();
    let sources = [Source::Absent, Source::Absent];
    let mut images = Images::load(Path::new("."), &sources, &ctx);
    let pixels = std::sync::Arc::new(egui::ColorImage::new([8, 4], Color32::WHITE));
    let tex = ctx.load_texture("sample", pixels.clone(), Default::default());
    let id = tex.id();
    images.sides[1] = Side::Ready(tex, "8 × 4".into(), pixels.clone(), false);
    images.zoom = 2.;
    let mut view = Some(images);
    Images::suspend(&mut view);
    assert!(ctx.tex_manager().read().meta(id).is_none());
    let images = view.as_mut().unwrap();
    assert!(matches!(&images.sides[1],Side::Suspended(_,p) if std::sync::Arc::ptr_eq(p,&pixels)));
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| images.draw(ui, ["A", "B"], 240.));
    });
    assert_eq!(images.zoom, 2.);
    assert!(matches!(&images.sides[1],Side::Ready(_,_,p,_) if std::sync::Arc::ptr_eq(p,&pixels)));
}

#[test]
fn wipe_drag_and_pinch_follow_the_image_rect() {
    let ctx = egui::Context::default();
    let mut view = Images::load(Path::new("."), &[Source::Absent, Source::Absent], &ctx);
    let pixels = std::sync::Arc::new(egui::ColorImage::new([100, 100], Color32::LIGHT_BLUE));
    let mut id = None;
    for side in &mut view.sides {
        let tex = ctx.load_texture("test wipe", pixels.clone(), Default::default());
        id = Some(tex.id());
        *side = Side::Ready(tex, "100 × 100".into(), pixels.clone(), false);
    }
    view.compare = 3;
    view.amount = 0.5;
    let mut draw = |events| {
        let frame = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(740., 640.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| view.draw(ui, ["Index", "Local"], 220.));
            },
        );
        let rect = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if Some(m.texture_id) == id => Some(m.calc_bounds()),
                _ => None,
            })
            .unwrap();
        (rect, view.amount, view.zoom)
    };
    let rect = draw(vec![]).0;
    let center = rect.center();
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    draw(vec![
        egui::Event::PointerMoved(center),
        button(center, true),
    ]);
    let next = center + egui::vec2(rect.width() * 0.25, 0.);
    assert!((draw(vec![egui::Event::PointerMoved(next)]).1 - 0.75).abs() < 0.01);
    draw(vec![button(next, false)]);
    assert_eq!(draw(vec![egui::Event::Zoom(2.)]).2, 2.);
}

#[test]
fn comparison_toolbar_fits_narrow_panes() {
    let ctx = egui::Context::default();
    let mut view = Images::load(Path::new("."), &[Source::Absent, Source::Absent], &ctx);
    for side in &mut view.sides {
        let pixels = std::sync::Arc::new(egui::ColorImage::new([36, 24], Color32::LIGHT_BLUE));
        *side = Side::Ready(
            ctx.load_texture("sample", pixels.clone(), Default::default()),
            "sample".into(),
            pixels,
            false,
        );
    }
    for width in [320., 376., 480., 740.] {
        for mode in [3, 4] {
            view.compare = mode;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 780.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        chrome::configure(ui);
                        let right = ui.max_rect().right();
                        view.draw(ui, ["Index", "Local"], 230.);
                        assert!(
                            ui.min_rect().right() <= right + 1.,
                            "width {width} mode {mode}: {:?}",
                            ui.min_rect()
                        );
                    });
                },
            );
        }
    }
}

#[test]
fn split_renders_each_texture_at_its_own_aspect_ratio() {
    let ctx = egui::Context::default();
    let mut images = Images::load(Path::new("."), &[Source::Absent, Source::Absent], &ctx);
    let sizes = [[200, 80], [65, 195]];
    let mut ids = vec![];
    for (side, size) in images.sides.iter_mut().zip(sizes) {
        let pixels = std::sync::Arc::new(egui::ColorImage::new(size, Color32::LIGHT_BLUE));
        let texture = ctx.load_texture("split sample", pixels.clone(), Default::default());
        ids.push(texture.id());
        *side = Side::Ready(texture, String::new(), pixels, false);
    }
    images.single = None;
    images.compare = 0;
    for width in [376., 980.] {
        for open in [true, false] {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("review-inspector-open"), open));
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 920.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        chrome::configure(ui);
                        images.draw(ui, ["Parent", "Commit"], 380.);
                    });
                },
            );
            let mut rects = vec![];
            for (id, [w, h]) in ids.iter().zip(sizes) {
                let rect = frame
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Mesh(mesh) if mesh.texture_id == *id => {
                            Some(mesh.calc_bounds())
                        }
                        _ => None,
                    })
                    .expect("revision is painted");
                assert!(
                    (rect.aspect_ratio() - w as f32 / h as f32).abs() < 0.001,
                    "{rect:?}"
                );
                rects.push(rect);
            }
            if width > 900. {
                assert!(rects[0].right() <= rects[1].left());
            } else {
                assert!(rects[0].bottom() <= rects[1].top());
            }
        }
    }
}
