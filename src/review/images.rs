use super::*;
use image::GenericImageView;
use std::{
    io::Cursor,
    sync::mpsc::{self, Receiver},
};

type Frame = (egui::ColorImage, String);
enum Side {
    Missing,
    Loading(Receiver<Result<(Frame, bool), String>>, std::sync::Arc<()>),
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
    mip: usize,
    layer: usize,
    face: usize,
    icon: usize,
    ev: i32,
    linear: bool,
}
impl Selection {
    fn key(self) -> usize {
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
    channels: [HistoryLoad<egui::ColorImage>; 2],
    filtered: [Option<egui::TextureHandle>; 2],
    pages: Option<(PathBuf, [Source; 2], usize)>,
    sides: [Side; 2],
    zoom: f32,
    single: Option<usize>,
    compare: usize,
    amount: f32,
    difference: HistoryLoad<(egui::ColorImage, String)>,
    texture: Option<egui::TextureHandle>,
    threshold: u8,
    gain: u8,
    heat: bool,
    histograms: [HistoryLoad<[[u32; 64]; 4]>; 2],
    manual_after: bool,
    perceptual: bool,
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
            let ticket = std::sync::Arc::new(());
            let pending = std::sync::Arc::downgrade(&ticket);
            enqueue(move || {
                if pending.upgrade().is_none() {
                    return;
                }
                let _ = tx.send(assets::content(&src, &p).and_then(|(bytes, _)| {
                    if assets::pointer(&bytes).is_some() {
                        return Err(
                            "Git LFS pointer only · open Preview for object details.".into()
                        );
                    }
                    let animated = animated_header(&bytes);
                    selected_frame(&src, bytes, page, selection).map(|frame| (frame, animated))
                }));
                ctx.request_repaint();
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
                    matches!(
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
            perceptual: false,
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, labels: [&str; 2], height: f32) {
        if let Some((root, sources, page)) = &self.pages {
            let mut next = *page;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(next > 1, egui::Button::new("Previous"))
                    .clicked()
                {
                    next -= 1
                }
                ui.label("Page");
                ui.add(egui::DragValue::new(&mut next).range(1..=100000));
                if ui.small_button("Next").clicked() {
                    next += 1
                }
            });
            if next != *page {
                let mut view = Self::page(root, sources, ui.ctx(), next);
                view.zoom = self.zoom;
                view.pixel = self.pixel;
                *self = view;
            }
        }
        if let Some((root, sources)) = &self.inputs {
            let has = |kind: &str| {
                sources
                    .iter()
                    .any(|s| registry::extension(s.name()) == kind)
            };
            let mut next = self.selection;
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
                    let faces = ["+X", "−X", "+Y", "−Y", "+Z", "−Z"];
                    egui::ComboBox::from_id_salt("cube face")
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
                if ui.small_button("Reset selection").clicked() {
                    next = Selection::default();
                }
            });
            if next != self.selection {
                let mut view = Self::selected(root, sources, ui.ctx(), 1, next);
                view.zoom = self.zoom;
                view.pixel = self.pixel;
                view.compare = self.compare;
                view.single = self.single;
                *self = view;
            }
        }
        let mut pixel = self.pixel;
        ui.push_id("image-stats", |ui| {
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
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                "Split",
                "Before",
                "After",
                "Wipe",
                "Overlay",
                "Difference",
                "Blink",
            ]
            .iter()
            .enumerate()
            {
                if i >= 3 && !self.sides.iter().all(|s| matches!(s, Side::Ready(..))) {
                    break;
                }
                if ui.selectable_value(&mut self.compare, i, *label).clicked() {
                    self.single = match i {
                        1 => Some(0),
                        2 => Some(1),
                        _ => None,
                    };
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() * 0.25).clamp(45., 105.);
            if matches!(self.compare, 3 | 4) {
                ui.add(egui::Slider::new(&mut self.amount, 0.0..=1.0).show_value(false));
            }
            let step = zoom_step(ui);
            if step != 0. {
                self.zoom = (self.zoom * step.exp2()).clamp(0.125, 16.);
                self.actual = false;
            }
            if self.compare == 6 && reduced_motion(ui.ctx()) {
                ui.toggle_value(&mut self.manual_after, "Show After")
                    .on_hover_text("Reduced motion · switch manually");
            }
            if ui.small_button("Fit").on_hover_text("Fit (F)").clicked()
                || shortcut(ui, egui::Key::F)
            {
                self.pan = egui::Vec2::ZERO;
                self.zoom = 1.;
                self.actual = false;
            }
            if ui
                .selectable_label(self.actual, "1:1")
                .on_hover_text("One display pixel per preview pixel (1)")
                .clicked()
                || shortcut(ui, egui::Key::Num1)
            {
                self.actual = true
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
            if ui
                .checkbox(&mut pixel, "Pixel perfect")
                .on_hover_text("Keep sprite edges sharp at whole physical pixel multiples")
                .changed()
            {
                self.pixel = pixel;
            }
        });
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
                    ui.selectable_value(&mut self.channel, i, *name);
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
        let options = if pixel {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };
        ui.separator();
        if self.compare >= 3 {
            if self.compare == 5 {
                let previous = (self.threshold, self.gain, self.heat, self.perceptual);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Threshold");
                    ui.add(egui::DragValue::new(&mut self.threshold).range(0..=255));
                    ui.label("Gain");
                    ui.add(
                        egui::DragValue::new(&mut self.gain)
                            .range(1..=16)
                            .suffix("×"),
                    );
                    ui.checkbox(&mut self.heat, "Heatmap");
                    ui.checkbox(&mut self.perceptual,"Luma").on_hover_text("Compare Rec. 709 weighted brightness and alpha. Equal brightness can hide hue changes.");
                });
                if previous != (self.threshold, self.gain, self.heat, self.perceptual) {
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
                let scale = if self.actual {
                    1. / ui.ctx().pixels_per_point()
                } else {
                    image_scale(
                        (ui.available_width() / size.x).min(height / size.y),
                        self.zoom,
                        ui.ctx().pixels_per_point(),
                        pixel,
                    )
                };
                let mut summary = "Before → After · top-left aligned previews";
                if self.compare == 5 {
                    let (old, new) = (aa.clone(), bb.clone());
                    let (threshold, gain, heat, luma) =
                        (self.threshold, self.gain, self.heat, self.perceptual);
                    let Some((img, msg)) = self
                        .difference
                        .get(ui, move || measure(&old, &new, threshold, gain, heat, luma))
                    else {
                        return;
                    };
                    summary = msg;
                    self.texture.get_or_insert_with(|| {
                        ui.ctx().load_texture("difference", img.clone(), options)
                    });
                }
                ui.weak(summary);
                ScrollArea::both()
                    .id_salt("combined")
                    .max_height(height)
                    .show(ui, |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(size * scale, egui::Sense::hover());
                        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                        let p = ui.painter_at(rect);
                        if let Some(color) = self.background {
                            p.rect_filled(rect, 0., color);
                        }
                        if self.compare == 6 {
                            let after = if reduced_motion(ui.ctx()) {
                                self.manual_after
                            } else {
                                ui.ctx()
                                    .request_repaint_after(std::time::Duration::from_millis(100));
                                (ui.input(|i| i.time) * 1.5) as usize % 2 != 0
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
                                p.vline(clip.left(), rect.y_range(), (1., Color32::WHITE));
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
        ui.columns(if self.single.is_some() { 1 } else { 2 }, |cols| {
            for (column, ui) in cols.iter_mut().enumerate() {
                let i = self.single.unwrap_or(column);
                let side = &mut self.sides[i];
                if let Side::Loading(rx, _ticket) = side {
                    match rx.try_recv() {
                        Ok(Ok(((image, info), animated))) => {
                            self.animated |= animated;
                            let image = std::sync::Arc::new(image);
                            *side = Side::Ready(
                                ui.ctx()
                                    .load_texture(format!("image-{i}"), image.clone(), options),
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
                ui.strong(format!("{} · {}", ["Before", "After"][i], labels[i]));
                match side {
                    Side::Missing => {
                        ui.weak(if i == 0 { "New image" } else { "Image removed" });
                    }
                    Side::Loading(..) => {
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
                            let Some(gray) =
                                self.channels[i].get(ui, move || Ok(channel_image(&input, ch)))
                            else {
                                continue;
                            };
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
                        let fit = (ui.available_width() / size.x).min(height / size.y) / repeat;
                        let scale = if self.actual {
                            1. / ui.ctx().pixels_per_point()
                        } else {
                            image_scale(fit, self.zoom, ui.ctx().pixels_per_point(), pixel)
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
                                    let (rect, response) =
                                        ui.allocate_exact_size(target, egui::Sense::click());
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
                                                ..((visible.right() - rect.left()) / 10.).ceil()
                                                    as i32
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
                                            ..=((visible.right() - rect.left()) / scale).ceil()
                                                as usize
                                        {
                                            painter.vline(
                                                rect.left() + x as f32 * scale,
                                                visible.y_range(),
                                                stroke,
                                            );
                                        }
                                        for y in ((visible.top() - rect.top()) / scale).floor()
                                            as usize
                                            ..=((visible.bottom() - rect.top()) / scale).ceil()
                                                as usize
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
pub(super) fn thumbnail(root: &Path, src: Source) -> Result<egui::ColorImage, String> {
    let (bytes, _) = assets::content(&src, root).map_err(|_| "Unavailable")?;
    thread_local! {
        static THUMBS:std::cell::RefCell<cache::Cache<egui::ColorImage>>=std::cell::RefCell::new(cache::Cache::new(3*1024*1024));
    }
    let key = cache::Key::new(&bytes, src.name(), 80);
    if let Some(hit) = THUMBS.with(|c| c.borrow_mut().get(&key)) {
        return Ok(hit);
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
    Ok(out)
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
    measure(a, b, threshold, gain, heat, false)
}
fn measure(
    a: &egui::ColorImage,
    b: &egui::ColorImage,
    threshold: u8,
    gain: u8,
    heat: bool,
    luma: bool,
) -> Result<Frame, String> {
    let size = [a.width().max(b.width()), a.height().max(b.height())];
    let mut out = egui::ColorImage::new(size, Color32::BLACK);
    let mut changed = 0;
    let mut total = 0;
    let mut bounds = [size[0], size[1], 0, 0];
    for y in 0..size[1] {
        for x in 0..size[0] {
            let get = |im: &egui::ColorImage| {
                if x < im.width() && y < im.height() {
                    Some(im[(x, y)].to_array())
                } else {
                    None
                }
            };
            let d = match (get(a), get(b)) {
                (Some(l), Some(r)) if luma => {
                    let y = |v: [u8; 4]| {
                        ((2126 * u32::from(v[0])
                            + 7152 * u32::from(v[1])
                            + 722 * u32::from(v[2])
                            + 5000)
                            / 10000) as u8
                    };
                    y(l).abs_diff(y(r)).max(l[3].abs_diff(r[3]))
                }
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
    if luma {
        summary += " · luma and alpha";
    }
    if changed > 0 {
        let [x, y, right, bottom] = bounds;
        summary += &format!(" · bounds ({x}, {y})–({right}, {bottom})");
    }
    Ok((out, summary))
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
    assert!(measure(&a, &black, 55, 1, false, true)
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
        let thumb = thumbnail(dir.path(), Source::Disk("image.png".into())).unwrap();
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
