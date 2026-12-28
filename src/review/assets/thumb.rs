use super::*;
use plot::Plot;
pub(in crate::review) fn thumbnail(root: &Path, src: Source) -> Result<egui::ColorImage, String> {
    preview(root, src).map(|(image, _)| image)
}

#[derive(Default, Clone, Copy)]
pub(in crate::review) struct Status {
    pub lfs: bool,
    pub missing: bool,
}
impl Status {
    pub fn label(self) -> &'static str {
        match (self.lfs, self.missing) {
            (true, true) => "LFS · Missing or oversized dependency",
            (true, false) => "LFS",
            (false, true) => "Missing or oversized dependency",
            _ => "",
        }
    }
}
pub(in crate::review) fn preview(
    root: &Path,
    src: Source,
) -> Result<(egui::ColorImage, Status), String> {
    if images::Images::supported(&[Source::Absent, src.clone()]) {
        return images::thumbnail(root, src).map(|(image, lfs)| {
            (
                image,
                Status {
                    lfs,
                    missing: false,
                },
            )
        });
    }
    let asset = inspect(root, &src);
    if let Some(reason) = asset.fields.get("Unavailable") {
        return Err(reason.clone());
    }
    if asset.fields.contains_key("Git LFS pointer") {
        return Err("Git LFS pointer only".into());
    }
    let status = Status {
        lfs: asset.fields.contains_key("LFS SHA-256"),
        missing: asset.fields.iter().any(|(key, value)| {
            key.starts_with("Resource · ") && value.starts_with("Missing or over ")
        }),
    };
    render(&asset)
        .map(|image| (image, status))
        .map_err(|reason| {
            if status.label().is_empty() {
                reason
            } else {
                format!("{} · {reason}", status.label())
            }
        })
}
fn render(asset: &Asset) -> Result<egui::ColorImage, String> {
    if let Plot::Document(lines) = &asset.plot {
        let page = drawing::page(lines).ok_or("No document text to preview")?;
        let mut tile = egui::ColorImage::new([60, 75], Color32::WHITE);
        for y in 0..75 {
            for x in 0..60 {
                let mut sum = [0u32; 3];
                for yy in y * 4..y * 4 + 4 {
                    for xx in x * 4..x * 4 + 4 {
                        let pixel = page[(xx, yy)].to_array();
                        for i in 0..3 {
                            sum[i] += u32::from(pixel[i]);
                        }
                    }
                }
                let [r, g, b] = sum.map(|n| (n / 16) as u8);
                tile[(x, y)] = Color32::from_rgb(r, g, b);
            }
        }
        return Ok(tile);
    }
    if let Some(library) = &asset.material {
        return Ok(library.thumbnail());
    }
    if (asset.bytes.starts_with(b"PK\x03\x04") || asset.fields.contains_key("Unity assets"))
        && matches!(asset.plot, Plot::None)
    {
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
fn project([x, y, z]: [f32; 3]) -> [f32; 3] {
    [
        x * 0.8 + z * 0.6,
        -y * 0.8 + z * 0.48 - x * 0.36,
        -x * 0.48 + y * 0.6 + z * 0.64,
    ]
}
fn geometry(plot: &Plot, ink: Color32) -> Option<egui::ColorImage> {
    let points = match plot {
        Plot::Points(v) => v.as_slice(),
        _ => plot.geometry().as_flattened(),
    };
    let segments = match plot {
        Plot::Segments(v) => v.as_slice(),
        _ => &[],
    };
    let mut lo = [f32::MAX; 2];
    let mut hi = [f32::MIN; 2];
    for p in points
        .iter()
        .copied()
        .chain(segments.iter().flat_map(|s| [s.0, s.1]))
    {
        let xyz = project(p);
        if xyz.iter().any(|v| !v.is_finite() || v.abs() > 1e15) {
            return None;
        }
        for i in 0..2 {
            lo[i] = lo[i].min(xyz[i]);
            hi[i] = hi[i].max(xyz[i]);
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let scale = (74. / (hi[0] - lo[0]).max(1e-12)).min(54. / (hi[1] - lo[1]).max(1e-12));
    let screen = |p| {
        let [x, y, z] = project(p);
        [
            40. + (x - lo[0] - (hi[0] - lo[0]) * 0.5) * scale,
            30. + (y - lo[1] - (hi[1] - lo[1]) * 0.5) * scale,
            z,
        ]
    };
    #[cfg(feature = "studio-preview")]
    if !settings::current().skip_analysis && !plot.geometry().is_empty() {
        if let Some(filled) = solid(plot, screen, ink) {
            return Some(filled);
        }
    }
    let mut image = egui::ColorImage::new([80, 60], Color32::TRANSPARENT);
    let mut dot = |x: f32, y: f32| image[((x as usize).min(79), (y as usize).min(59))] = ink;
    if matches!(plot, Plot::Points(_)) {
        for &p in points {
            let [x, y, _] = screen(p);
            dot(x, y)
        }
    } else {
        let mut line = |a, b| {
            let [x, y, _] = screen(a);
            let [u, v, _] = screen(b);
            let n = (u - x).abs().max((v - y).abs()).ceil().clamp(1., 80.) as usize;
            for j in 0..=n {
                let r = j as f32 / n as f32;
                dot(x + (u - x) * r, y + (v - y) * r)
            }
        };
        for &(a, b, _) in segments {
            line(a, b)
        }
        for &[a, b, c] in plot.geometry() {
            line(a, b);
            line(b, c);
            line(c, a)
        }
    }
    Some(image)
}

#[cfg(feature = "studio-preview")]
fn solid(
    plot: &Plot,
    screen: impl Fn([f32; 3]) -> [f32; 3],
    ink: Color32,
) -> Option<egui::ColorImage> {
    let colors = match plot {
        Plot::Painted(_, v) | Plot::Mapped(_, v, _) => v.as_slice(),
        _ => &[],
    };
    let mut depth = vec![f32::NEG_INFINITY; 80 * 60];
    let mut image = egui::ColorImage::new([80, 60], Color32::TRANSPARENT);
    let mut remaining = 1_000_000usize;
    let mut drawn = false;
    for (i, t) in plot.geometry().iter().enumerate() {
        let [a, b, c] = t.map(&screen);
        let edge = |a: [f32; 3], b: [f32; 3], x: f32, y: f32| {
            (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
        };
        let area = edge(a, b, c[0], c[1]);
        if area.abs() < 1e-5 {
            continue;
        }
        let bounds = |axis: usize, limit: usize| {
            let min = a[axis].min(b[axis]).min(c[axis]).floor() as usize;
            let max = a[axis].max(b[axis]).max(c[axis]).ceil() as usize;
            min.min(limit)..max.min(limit)
        };
        let xs = bounds(0, 80);
        let ys = bounds(1, 60);
        remaining = remaining.checked_sub(xs.len() * ys.len())?;
        let base = colors.get(i).copied().flatten().unwrap_or(ink);
        let color = base.gamma_multiply(
            0.55 + 0.45 * (area.abs() / ((xs.len() * ys.len()).max(1) as f32)).min(1.),
        );
        for y in ys {
            for x in xs.clone() {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let u = edge(b, c, px, py) / area;
                let v = edge(c, a, px, py) / area;
                let w = 1. - u - v;
                if u.min(v).min(w) < 0. {
                    continue;
                }
                let z = u * a[2] + v * b[2] + w * c[2];
                let index = y * 80 + x;
                if z > depth[index] {
                    depth[index] = z;
                    image.pixels[index] = color;
                    drawn = true;
                }
            }
        }
    }
    drawn.then_some(image)
}

#[cfg(feature = "studio-preview")]
#[test]
fn depth_wins_over_face_order_and_excessive_overdraw_falls_back() {
    let tri = |z| [[1., 1., z], [70., 1., z], [1., 55., z]];
    let p = Plot::Painted(
        vec![tri(2.), tri(1.)],
        vec![Some(Color32::RED), Some(Color32::BLUE)],
    );
    let result = solid(&p, |p| p, Color32::WHITE).unwrap();
    assert!(result[(10, 10)].r() > result[(10, 10)].b());
    assert!(solid(&Plot::Mesh(vec![tri(1.); 500]), |p| p, Color32::WHITE).is_none());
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
                let height =
                    (chunk.iter().copied().fold(0., f32::max).clamp(0., 1.) * 29.) as usize;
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
            return geometry(plot, ink);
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

#[test]
fn gallery_reports_local_lfs_and_unresolved_material() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let data = b"mtllib missing.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    let id = format!("{:x}", Sha256::digest(data));
    let objects = root.join(format!(".git/lfs/objects/{}/{}", &id[..2], &id[2..4]));
    std::fs::create_dir_all(&objects).unwrap();
    std::fs::write(
        root.join("mesh.obj"),
        format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{id}\nsize {}\n",
            data.len()
        ),
    )
    .unwrap();
    let src = Source::Disk("mesh.obj".into());
    assert!(matches!(preview(root,src.clone()),Err(e) if e.contains("LFS")));
    std::fs::write(objects.join(id), data).unwrap();
    let (_, status) = preview(root, src.clone()).unwrap();
    assert!(status.lfs && status.missing);
    std::fs::write(root.join("missing.mtl"), b"newmtl surface\n").unwrap();
    let (_, status) = preview(root, src).unwrap();
    assert!(status.lfs && !status.missing);
}
