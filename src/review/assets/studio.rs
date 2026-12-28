use super::*;
pub(super) struct Studio {
    pub slice: bool,
    pub layer: usize,
    pub point_size: f32,
    pub point_color: usize,
    pub stride: usize,
    pub turn: bool,
    pub perspective: bool,
    pub fov: f32,
    pub mode: usize,
    pub cull: bool,
    pub axes: bool,
    pub grid: bool,
    pub ground: bool,
    pub background: usize,
    azimuth: f32,
    elevation: f32,
    intensity: f32,
    ambient: f32,
    exposure: f32,
    roughness: f32,
    metal: f32,
    ao: f32,
    environment: usize,
    hdr_path: String,
    hdr_load: Option<HistoryLoad<image::Rgb32FImage>>,
    hdr: Option<image::Rgb32FImage>,
}
impl Default for Studio {
    fn default() -> Self {
        Self {
            slice: false,
            layer: 0,
            point_size: 1.4,
            point_color: 0,
            stride: 1,
            turn: false,
            perspective: false,
            fov: 45.,
            mode: 0,
            cull: false,
            axes: false,
            grid: false,
            ground: false,
            background: 0,
            azimuth: -30.,
            elevation: 35.,
            intensity: 0.68,
            ambient: 0.32,
            exposure: 0.,
            roughness: 0.45,
            metal: 0.,
            ao: 1.,
            environment: 0,
            hdr_path: String::new(),
            hdr_load: None,
            hdr: None,
        }
    }
}
impl Studio {
    pub fn preset(&mut self, i: usize) {
        self.environment = i.min(3);
        (self.azimuth, self.elevation, self.ambient) = [
            (-30., 35., 0.32),
            (40., 18., 0.22),
            (-55., 63., 0.38),
            (130., 15., 0.14),
        ][self.environment];
    }
    pub fn controls(&mut self, ui: &mut Ui, mesh: bool) {
        ui.menu_button("View", |ui| {
            ui.checkbox(&mut self.turn, "Turntable");
            ui.checkbox(&mut self.perspective, "Perspective");
            if self.perspective {
                ui.add(egui::Slider::new(&mut self.fov, 20.0..=85.).text("Field of view °"));
            }
            ui.checkbox(&mut self.axes, "Axes");
            ui.checkbox(&mut self.grid, "Grid");
            ui.checkbox(&mut self.ground, "Ground plane");
            ui.horizontal(|ui| {
                for (i, t) in ["Theme", "Dark", "Light"].iter().enumerate() {
                    ui.selectable_value(&mut self.background, i, *t);
                }
            });
        });
        if mesh {
            ui.menu_button("Shading", |ui| {
                for (i, t) in [
                    "Studio",
                    "Unlit",
                    "Face orientation",
                    "Depth",
                    "Silhouette",
                    "Normals",
                    "Clay matcap",
                    "PBR · GGX",
                ]
                .iter()
                .enumerate()
                {
                    ui.selectable_value(&mut self.mode, i, *t);
                }
                ui.checkbox(&mut self.cull, "Cull backfaces");
                if self.mode == 7 {
                    ui.add(egui::Slider::new(&mut self.roughness, 0.06..=1.).text("Roughness"));
                    ui.add(egui::Slider::new(&mut self.metal, 0.0..=1.).text("Metallic"));
                    ui.add(egui::Slider::new(&mut self.ao, 0.0..=1.).text("Ambient occlusion"));
                    ui.weak("Uniform factors · solid base colors only");
                }
                if self.mode == 0 || self.mode == 7 {
                    ui.label("Environment");
                    ui.horizontal_wrapped(|ui| {
                        for (i, t) in ["Neutral", "Warm", "Cool", "Rim"].iter().enumerate() {
                            if ui.selectable_value(&mut self.environment, i, *t).clicked() {
                                self.preset(i)
                            }
                        }
                    });
                    ui.add(egui::Slider::new(&mut self.azimuth, -180.0..=180.).text("Azimuth °"));
                    ui.add(egui::Slider::new(&mut self.elevation, -90.0..=90.).text("Elevation °"));
                    ui.add(egui::Slider::new(&mut self.intensity, 0.0..=2.).text("Light"));
                    ui.add(egui::Slider::new(&mut self.ambient, 0.0..=1.).text("Ambient"));
                    ui.add(egui::Slider::new(&mut self.exposure, -3.0..=3.).text("Exposure"));
                    if ui.button("Neutral studio").clicked() {
                        self.environment = 0;
                        self.azimuth = -30.;
                        self.elevation = 35.;
                        self.intensity = 0.68;
                        self.ambient = 0.32;
                        self.exposure = 0.;
                    }
                }
            });
        }
    }
    pub fn perspective_scale(&self, z: f32) -> f32 {
        if !self.perspective {
            return 1.;
        }
        let distance = 1.4;
        let focal = 1. / (0.5 * self.fov.to_radians()).tan();
        0.6 * focal / (distance - z).max(0.1)
    }
    pub fn shade(&self, base: Color32, n: [f32; 3], depth: f32) -> Color32 {
        let [x, y, z] = n;
        let rgb = |c: Color32, f: f32| {
            Color32::from_rgb(
                (f * c.r() as f32) as u8,
                (f * c.g() as f32) as u8,
                (f * c.b() as f32) as u8,
            )
        };
        match self.mode {
            1 => base,
            2 => {
                if z >= 0. {
                    Color32::from_rgb(50, 150, 245)
                } else {
                    Color32::from_rgb(225, 70, 65)
                }
            }
            3 => Color32::from_gray((128. + 140. * depth) as u8),
            4 => Color32::from_gray(128),
            5 => Color32::from_rgb(
                ((x + 1.) * 127.5) as u8,
                ((y + 1.) * 127.5) as u8,
                ((z + 1.) * 127.5) as u8,
            ),
            6 => {
                let highlight = ((1. - ((x + 0.3).powi(2) + (y - 0.45).powi(2))).max(0.)).powi(12);
                rgb(
                    Color32::from_rgb(205, 153, 117),
                    0.28 + z.abs() * 0.5 + y * 0.13 + highlight * 0.6,
                )
            }
            0 | 7 => {
                let (s, c) = self.azimuth.to_radians().sin_cos();
                let (a, b) = self.elevation.to_radians().sin_cos();
                let light = [s * b, a, c * b];
                let tint = [
                    [1., 1., 1.],
                    [1., 0.83, 0.63],
                    [0.67, 0.85, 1.],
                    [1., 0.95, 0.9],
                ][self.environment];
                let tint = self.hdr.as_ref().map_or(tint, |img| {
                    let u = (0.5 + x.atan2(z) / std::f32::consts::TAU).rem_euclid(1.);
                    let v = 0.5 - y.clamp(-1., 1.).asin() / std::f32::consts::PI;
                    img.get_pixel(((u * 128.) as u32).min(127), ((v * 64.) as u32).min(63))
                        .0
                        .map(|c| c.max(0.))
                });
                let nl = x * light[0] + y * a + z * light[2];
                let h = (2. + 2. * light[2]).max(1e-6).sqrt();
                let nh = ((nl + z) / h).clamp(0., 1.);
                let vh = (h * 0.5).clamp(0., 1.);
                let nv = z.max(0.001);
                let alpha = self.roughness.powi(4);
                let d = alpha
                    / (std::f32::consts::PI * (nh * nh * (alpha - 1.) + 1.).max(1e-6).powi(2));
                let k = (self.roughness + 1.).powi(2) / 8.;
                let g = |v: f32| v / (v * (1. - k) + k);
                let channel = |v: u8, i: usize| {
                    if self.mode == 0 {
                        return (v as f32
                            * tint[i]
                            * (self.ambient + self.intensity * nl.abs())
                            * self.exposure.exp2()) as u8;
                    }
                    let base = (v as f32 / 255.).powf(2.2);
                    let f0 = 0.04 * (1. - self.metal) + base * self.metal;
                    let f = f0 + (1. - f0) * (1. - vh).powi(5);
                    let direct = (1. - f) * (1. - self.metal) * base * nl.max(0.)
                        + d * g(nv) * g(nl.max(0.)) * f / (4. * nv);
                    let total = (self.ambient * base * self.ao + self.intensity * direct)
                        * tint[i]
                        * self.exposure.exp2();
                    (total.max(0.).powf(1. / 2.2) * 255.) as u8
                };
                Color32::from_rgb(
                    channel(base.r(), 0),
                    channel(base.g(), 1),
                    channel(base.b(), 2),
                )
            }
            _ => {
                let (s, c) = self.azimuth.to_radians().sin_cos();
                let (a, b) = self.elevation.to_radians().sin_cos();
                rgb(
                    base,
                    (self.ambient + self.intensity * (s * b * x + a * y + c * b * z).abs())
                        * self.exposure.exp2(),
                )
            }
        }
    }
}
pub(super) fn metrics(plot: &plot::Plot, fields: &mut Fields) {
    use plot::Plot;
    let points = match plot {
        Plot::Mesh(v) | Plot::Painted(v, _) | Plot::Mapped(v, _, _) => v.as_flattened(),
        Plot::Points(v) => v.as_slice(),
        _ => return,
    };
    if points.is_empty() {
        return;
    }
    let count = plot.geometry().len();
    if count > 0 {
        formats::field(fields, "Displayed triangles", &count.to_string());
        let mut bytes = count * 3 * 12;
        if let Plot::Mapped(_, _, maps) = plot {
            bytes += maps.coords.len() * 3 * 8;
            bytes += maps
                .maps
                .values()
                .map(|img| img.pixels.len() * 4)
                .sum::<usize>();
            formats::field(fields, "Loaded texture count", &maps.maps.len().to_string());
            for (id, img) in &maps.maps {
                formats::field(
                    fields,
                    &format!("Map {id} · preview resolution"),
                    &format!("{} × {}", img.width(), img.height()),
                );
            }
        }
        formats::field(
            fields,
            "Estimated GPU bytes · positions, UVs and RGBA8 maps",
            &bytes.to_string(),
        );
    }
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in points {
        for i in 0..3 {
            if !p[i].is_finite() || p[i].abs() > 1e15 {
                formats::field(fields, "Geometry warning", "Invalid or extreme coordinates");
                return;
            }
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let size: [f32; 3] = std::array::from_fn(|i| hi[i] - lo[i]);
    formats::field(fields, "Dimensions · XYZ", &format!("{size:?}"));
    formats::field(fields, "Bounds · XYZ", &format!("{lo:?} to {hi:?}"));
    formats::field(
        fields,
        "Position buffer bytes",
        &std::mem::size_of_val(points).to_string(),
    );
}
#[test]
fn projection_and_lighting() {
    let mut s = Studio::default();
    assert_eq!(s.perspective_scale(0.5), 1.);
    s.perspective = true;
    assert!(s.perspective_scale(0.5) > s.perspective_scale(-0.5));
    s.mode = 2;
    assert_ne!(
        s.shade(Color32::WHITE, [0., 0., 1.], 0.),
        s.shade(Color32::WHITE, [0., 0., -1.], 0.)
    );
}

// A multiset preserves duplicate faces. Keep the mask indexed by original
// triangle number since the painter sorts faces by depth every frame.
pub(super) fn compare(sides: &mut [Asset; 2]) {
    let [a, b] = sides;
    let (left, right) = (a.plot.geometry(), b.plot.geometry());
    if left.is_empty() || right.is_empty() {
        return;
    }
    let key = |triangle: &[[f32; 3]; 3]| {
        let mut points = triangle.map(|p| p.map(|v| if v == 0. { 0 } else { v.to_bits() }));
        points.sort_unstable();
        points
    };
    let mut indices = BTreeMap::<_, Vec<usize>>::new();
    for (i, tri) in left.iter().enumerate() {
        indices.entry(key(tri)).or_default().push(i)
    }
    a.changed_faces = vec![true; left.len()];
    b.changed_faces = vec![true; right.len()];
    for (i, tri) in right.iter().enumerate() {
        if let Some(j) = indices.get_mut(&key(tri)).and_then(Vec::pop) {
            a.changed_faces[j] = false;
            b.changed_faces[i] = false;
        }
    }
    if left.len().saturating_mul(right.len()) <= 500_000 && a.parts.is_some() && b.parts.is_some() {
        a.distances = deviations(left, right, &a.changed_faces);
        b.distances = deviations(right, left, &b.changed_faces);
    }
    for asset in [a, b] {
        if !asset.distances.is_empty() {
            let max = asset.distances.iter().copied().fold(0., f32::max);
            formats::field(
                &mut asset.fields,
                "Maximum centroid distance",
                &format!("{max:.6} model units"),
            );
        }
        let n = asset.changed_faces.iter().filter(|v| **v).count();
        formats::field(
            &mut asset.fields,
            "Unmatched preview triangles",
            &n.to_string(),
        );
    }
}
#[test]
fn triangle_multiset() {
    let t = [[0., 0., 0.], [0., 1., 0.], [1., 0., 0.]];
    let mut sides = [Asset::default(), Asset::default()];
    sides[0].plot = plot::Plot::Mesh(vec![t, t]);
    sides[1].plot = plot::Plot::Mesh(vec![[t[2], t[0], t[1]], [[2.; 3]; 3]]);
    compare(&mut sides);
    assert_eq!(sides[0].changed_faces.iter().filter(|x| **x).count(), 1);
    assert_eq!(sides[1].changed_faces, [false, true]);
}

#[test]
fn metallic_response() {
    let mut s = Studio {
        mode: 7,
        ..Default::default()
    };
    let shade = |s: &Studio| s.shade(Color32::GRAY, [0., 0., 1.], 0.);
    let matte = shade(&s);
    s.metal = 1.;
    assert_ne!(matte, shade(&s));
    s.ao = 0.;
    s.intensity = 0.;
    assert_eq!(shade(&s), Color32::BLACK);
}

// Centroid to closest point on any opposing triangle. Test the interior
// projection and all three edges, including collapsed triangles.
fn distance(point: [f64; 3], tri: [[f32; 3]; 3]) -> f64 {
    type V = [f64; 3];
    let sub = |a: V, b: V| -> V { std::array::from_fn(|i| a[i] - b[i]) };
    let dot = |a: V, b: V| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let [a, b, c] = tri.map(|p| p.map(f64::from));
    let (u, v, w) = (sub(b, a), sub(c, a), sub(point, a));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let det = uu * vv - uv * uv;
    if det > 0. {
        let (x, y) = ((uw * vv - vw * uv) / det, (vw * uu - uw * uv) / det);
        if x >= 0. && y >= 0. && x + y <= 1. {
            let d: V = std::array::from_fn(|i| w[i] - u[i] * x - v[i] * y);
            return dot(d, d);
        }
    }
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .map(|(from, to)| {
            let (edge, rel) = (sub(to, from), sub(point, from));
            let t = (dot(edge, rel) / dot(edge, edge).max(f64::MIN_POSITIVE)).clamp(0., 1.);
            let d: V = std::array::from_fn(|i| rel[i] - t * edge[i]);
            dot(d, d)
        })
        .fold(f64::INFINITY, f64::min)
}
fn deviations(src: &[[[f32; 3]; 3]], target: &[[[f32; 3]; 3]], changed: &[bool]) -> Vec<f32> {
    src.iter()
        .zip(changed)
        .map(|(tri, &different)| {
            if !different {
                return 0.;
            }
            let center =
                std::array::from_fn(|i| tri.iter().map(|p| f64::from(p[i])).sum::<f64>() / 3.);
            target
                .iter()
                .map(|t| distance(center, *t))
                .fold(f64::INFINITY, f64::min)
                .sqrt() as f32
        })
        .collect()
}
#[test]
fn surface_samples_cover_interior_edges_and_degenerate_faces() {
    let tri = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
    assert_eq!(distance([0.25, 0.25, 2.], tri), 4.);
    assert_eq!(distance([1., 1., 0.], tri), 0.5);
    assert_eq!(distance([1., 0., 0.], [[0.; 3]; 3]), 1.);
}

// Downsample a user-selected equirectangular environment once on a worker.
// Retain linear radiance until the material preview applies exposure.
fn environment(bytes: Vec<u8>) -> Option<image::Rgb32FImage> {
    use image::ImageDecoder as _;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format()?,
        image::ImageFormat::Hdr | image::ImageFormat::OpenExr
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(settings::current().raster_limit());
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if h == 0
        || h.checked_mul(2)? != w
        || decoder.total_bytes() > settings::current().raster_limit()
    {
        return None;
    }
    let img = image::DynamicImage::from_decoder(decoder).ok()?;
    let small = img
        .resize_exact(128, 64, image::imageops::FilterType::Triangle)
        .into_rgb32f();
    small
        .as_raw()
        .iter()
        .all(|v| v.is_finite())
        .then_some(small)
}
impl Studio {
    pub(super) fn lighting_map(&mut self, ui: &mut Ui, root: &Path, sources: &[Source; 2]) {
        ui.collapsing("HDR environment",|ui|{
            ui.weak("Local 2:1 HDR or EXR relative to the After model, or Before if deleted. Both sides share the same lighting.");
            ui.horizontal_wrapped(|ui|{
                ui.add(chrome::field(&mut self.hdr_path).hint_text("studio.hdr").desired_width(150.).char_limit(512));
                if ui.button("Load lighting").clicked(){
                    self.hdr_load=Some(HistoryLoad::Idle);
                    self.hdr=None;
                }
                if ui.button("Clear lighting").clicked(){self.hdr_load=None;self.hdr=None;}
            });
        });
        if let Some(load) = &mut self.hdr_load {
            let source = sources
                .iter()
                .rev()
                .find(|s| !matches!(s, Source::Absent))
                .and_then(|s| s.related(&self.hdr_path));
            let root = root.to_owned();
            if let Some(img) = load.get(ui, move || {
                let bytes = source.ok_or("Invalid environment path")?.bytes(&root, 16)?;
                environment(bytes)
                    .ok_or_else(|| "Expected a bounded 2:1 HDR or EXR panorama".into())
            }) {
                self.hdr = Some(std::mem::take(img));
                self.hdr_load = None;
            }
        }
        if self.hdr.is_some() {
            ui.weak("HDR environment active · approximate normal-based lighting");
        }
    }
}
#[test]
fn hdr_environment_modulates_lit_views() {
    let mut studio = Studio::default();
    studio.hdr = Some(image::Rgb32FImage::from_pixel(
        128,
        64,
        image::Rgb([1., 0., 0.]),
    ));
    let color = studio.shade(Color32::WHITE, [0., 0., 1.], 0.);
    assert!(color.r() > 0 && color.g() == 0 && color.b() == 0);
    assert!(environment(b"invalid".to_vec()).is_none());
}
