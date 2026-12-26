use super::*;
use plot::Plot;
pub(in crate::review) fn thumbnail(root: &Path, src: Source) -> Result<egui::ColorImage, String> {
    if images::Images::supported(&[Source::Absent, src.clone()]) {
        return images::thumbnail(root, src);
    }
    let asset = inspect(root, &src);
    if let Some(library) = &asset.material {
        return Ok(library.thumbnail());
    }
    if asset.bytes.starts_with(b"PK\x03\x04") && matches!(asset.plot, Plot::None) {
        let mut image = egui::ColorImage::new([80, 60], Color32::TRANSPARENT);
        for (n, k) in asset
            .fields
            .keys()
            .filter_map(|k| k.strip_prefix("Entry · "))
            .take(24)
            .enumerate()
        {
            let caps = registry::lookup(k);
            let color = if k.ends_with('/') {
                Color32::GOLD
            } else if caps.image {
                Color32::from_rgb(24, 160, 108)
            } else if caps.audio {
                Color32::from_rgb(167, 93, 202)
            } else if caps.inspect {
                Color32::from_rgb(40, 148, 218)
            } else {
                Color32::GRAY
            };
            for x in 0..10 {
                for y in 0..10 {
                    image[(n % 6 * 13 + x + 1, n / 6 * 14 + y + 2)] = color
                }
            }
        }
        return Ok(image);
    }
    raster(&asset.plot).ok_or_else(|| "Unavailable".into())
}
fn raster(plot: &Plot) -> Option<egui::ColorImage> {
    let ink = Color32::from_rgb(40, 148, 218);
    let mut image = egui::ColorImage::new([80, 60], Color32::TRANSPARENT);
    match plot {
        Plot::Animation(frames) => {
            let src = &frames.first()?.pixels;
            let step = src.width().max(src.height()).div_ceil(80).max(1);
            image = egui::ColorImage::new(
                [src.width().div_ceil(step), src.height().div_ceil(step)],
                Color32::TRANSPARENT,
            );
            for y in 0..image.height() {
                for x in 0..image.width() {
                    image[(x, y)] = src[(x * step, y * step)]
                }
            }
        }
        Plot::Audio(samples, _, _) if !samples.is_empty() => {
            for (x, chunk) in samples.chunks(samples.len().div_ceil(80)).enumerate() {
                let height = (chunk.iter().copied().fold(0., f32::max) * 29.) as usize;
                for y in 29 - height..=30 + height {
                    image[(x, y)] = ink
                }
            }
        }
        Plot::Palette(colors) if !colors.is_empty() => {
            for y in 0..60 {
                for x in 0..80 {
                    if let Some(c) = colors.get(y / 10 * 8 + x / 10) {
                        image[(x, y)] = *c
                    }
                }
            }
        }
        Plot::Mesh(_)
        | Plot::Painted(..)
        | Plot::Mapped(..)
        | Plot::Points(_)
        | Plot::Segments(_) => {
            let segments;
            let points = match plot {
                Plot::Mesh(v) | Plot::Painted(v, _) | Plot::Mapped(v, _, _) => v.as_flattened(),
                Plot::Points(v) => v.as_slice(),
                Plot::Segments(v) => {
                    segments = v.iter().flat_map(|s| [s.0, s.1]).collect::<Vec<_>>();
                    segments.as_slice()
                }
                _ => unreachable!(),
            };
            if points.is_empty() {
                return None;
            }
            let flat = points
                .iter()
                .map(|[x, y, z]| [x * 0.8 + z * 0.6, -y * 0.8 + z * 0.48 - x * 0.36])
                .collect::<Vec<_>>();
            let mut lo = [f32::MAX; 2];
            let mut hi = [f32::MIN; 2];
            for pt in &flat {
                for i in 0..2 {
                    if !pt[i].is_finite() || pt[i].abs() > 1e15 {
                        return None;
                    }
                    lo[i] = lo[i].min(pt[i]);
                    hi[i] = hi[i].max(pt[i])
                }
            }
            let scale = (74. / (hi[0] - lo[0]).max(1e-12)).min(54. / (hi[1] - lo[1]).max(1e-12));
            let pts = flat
                .iter()
                .map(|[x, y]| {
                    [
                        40. + (x - lo[0] - (hi[0] - lo[0]) * 0.5) * scale,
                        30. + (y - lo[1] - (hi[1] - lo[1]) * 0.5) * scale,
                    ]
                })
                .collect::<Vec<_>>();
            let mut dot =
                |x: f32, y: f32| image[((x as usize).min(79), (y as usize).min(59))] = ink;
            if !matches!(plot, Plot::Points(_)) {
                let n = if matches!(plot, Plot::Segments(_)) {
                    2
                } else {
                    3
                };
                for t in pts.chunks_exact(n) {
                    for i in 0..n {
                        let [x, y] = t[i];
                        let [u, v] = t[(i + 1) % n];
                        let n = (u - x).abs().max((v - y).abs()).ceil().clamp(1., 80.) as usize;
                        for j in 0..=n {
                            let r = j as f32 / n as f32;
                            dot(x + (u - x) * r, y + (v - y) * r)
                        }
                    }
                }
            } else {
                for [x, y] in pts {
                    dot(x, y)
                }
            }
        }
        _ => return None,
    }
    Some(image)
}
#[test]
fn content_driven() {
    let a = raster(&Plot::Mesh(vec![[
        [0., 0., 0.],
        [1., 0., 0.],
        [0., 1., 0.],
    ]]))
    .unwrap();
    assert!(a.pixels.iter().filter(|p| p.a() != 0).count() > 80);
    assert_ne!(
        raster(&Plot::Audio(vec![0.; 80], None, Default::default())).unwrap(),
        raster(&Plot::Audio(vec![1.; 80], None, Default::default())).unwrap()
    );
}
