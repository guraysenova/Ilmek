use super::*;
use image::GenericImageView;
use std::{
    io::Cursor,
    sync::mpsc::{self, Receiver},
};

type Frame = (egui::ColorImage, String);
enum Side {
    Missing,
    Loading(Receiver<Result<Frame, String>>),
    Ready(
        egui::TextureHandle,
        String,
        std::sync::Arc<egui::ColorImage>,
        bool,
    ),
    Failed(String),
}
pub(super) struct Images {
    sides: [Side; 2],
    zoom: f32,
    single: Option<usize>,
}

fn decode(bytes: Vec<u8>) -> Result<Frame, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|e| format!("Cannot preview this image · {e}"))?;
    let (w, h) = decoded.dimensions();
    let thumb = if w.max(h) > 1600 {
        decoded.thumbnail(1600, 1600)
    } else {
        decoded
    };
    let rgba = thumb.into_rgba8();
    Ok((
        egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            &rgba,
        ),
        format!("{w} × {h} px"),
    ))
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
        sources.iter().any(|src| {
            let (Source::Blob(name) | Source::Disk(name)) = src else {
                return false;
            };
            name.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "webp"
                        | "bmp"
                        | "ico"
                        | "tif"
                        | "tiff"
                        | "apng"
                )
            })
        })
    }
    pub fn load(p: &Path, sources: &[Source; 2], ctx: &egui::Context) -> Self {
        let sides = sources.clone().map(|src| {
            if matches!(src, Source::Absent) {
                return Side::Missing;
            }
            let (tx, rx) = mpsc::channel();
            let p = p.to_owned();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let _ = tx.send(src.bytes(&p, 32).and_then(decode));
                ctx.request_repaint();
            });
            Side::Loading(rx)
        });
        Self {
            sides,
            zoom: 1.,
            single: None,
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, labels: [&str; 2], height: f32) {
        let key = egui::Id::new("image_pixel_perfect");
        let mut pixel = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.single, None, "Split");
            ui.selectable_value(&mut self.single, Some(0), "Before");
            ui.selectable_value(&mut self.single, Some(1), "After");
            if ui.small_button("Fit").clicked() {
                self.zoom = 1.;
            }
            ui.add(
                egui::Slider::new(&mut self.zoom, 1.0..=4.0)
                    .suffix("×")
                    .fixed_decimals(1),
            );
            if ui
                .checkbox(&mut pixel, "Pixel perfect")
                .on_hover_text("Keep sprite edges sharp at whole physical pixel multiples")
                .changed()
            {
                ui.ctx().data_mut(|d| d.insert_temp(key, pixel));
            }
        });
        let options = if pixel {
            egui::TextureOptions::NEAREST
        } else {
            egui::TextureOptions::LINEAR
        };
        ui.separator();
        ui.columns(if self.single.is_some() { 1 } else { 2 }, |cols| {
            for (column, ui) in cols.iter_mut().enumerate() {
                let i = self.single.unwrap_or(column);
                let side = &mut self.sides[i];
                if let Side::Loading(rx) = side {
                    match rx.try_recv() {
                        Ok(Ok((image, info))) => {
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
                    Side::Loading(_) => {
                        ui.spinner();
                    }
                    Side::Failed(e) => {
                        ui.weak(e.as_str());
                    }
                    Side::Ready(tex, info, image, was_pixel) => {
                        if *was_pixel != pixel {
                            tex.set(image.clone(), options);
                            *was_pixel = pixel;
                        }
                        ui.weak(info.as_str());
                        let size = tex.size_vec2();
                        let fit = (ui.available_width() / size.x).min(height / size.y);
                        let target =
                            size * image_scale(fit, self.zoom, ui.ctx().pixels_per_point(), pixel);
                        ScrollArea::both()
                            .id_salt(("picture", i))
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(target, egui::Sense::hover());
                                let visible = rect.intersect(ui.clip_rect());
                                let painter = ui.painter().with_clip_rect(visible);
                                for y in ((visible.top() - rect.top()) / 10.) as i32
                                    ..((visible.bottom() - rect.top()) / 10.).ceil() as i32
                                {
                                    for x in ((visible.left() - rect.left()) / 10.) as i32
                                        ..((visible.right() - rect.left()) / 10.).ceil() as i32
                                    {
                                        let pos =
                                            rect.min + egui::vec2(x as f32 * 10., y as f32 * 10.);
                                        painter.rect_filled(
                                            egui::Rect::from_min_size(pos, egui::vec2(10., 10.)),
                                            0.,
                                            Color32::from_gray(if (x + y) % 2 == 0 {
                                                180
                                            } else {
                                                215
                                            }),
                                        );
                                    }
                                }
                                painter.image(
                                    tex.id(),
                                    rect,
                                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                            });
                    }
                }
            }
        });
    }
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
