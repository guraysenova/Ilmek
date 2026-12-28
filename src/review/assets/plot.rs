use super::*;
type Point = [f32; 3];
#[derive(Default, Clone)]
pub(super) struct Envelope {
    pub bands: Vec<Vec<f32>>,
    pub seconds: f32,
}
#[derive(Default, Clone)]
pub(super) enum Plot {
    Segments(Vec<engineering::Segment>),
    Document(Vec<document::Line>),
    Table(grid::Table),
    Sheets(BTreeMap<usize, grid::Table>),
    Database(BTreeMap<String, grid::Table>),
    Graph(diagram::Graph),
    Animation(Vec<animation::Frame>),
    #[default]
    None,
    Audio(Vec<f32>, Option<std::sync::Arc<egui::ColorImage>>, Envelope),
    Palette(Vec<Color32>),
    Mesh(Vec<[Point; 3]>),
    Painted(Vec<[Point; 3]>, Vec<Option<Color32>>),
    Mapped(Vec<[Point; 3]>, Vec<Option<Color32>>, uv::Mapping),
    Points(Vec<Point>),
}
impl Plot {
    pub(super) fn geometry(&self) -> &[[Point; 3]] {
        match self {
            Self::Mesh(t) | Self::Painted(t, _) | Self::Mapped(t, _, _) => t,
            _ => &[],
        }
    }
    pub(super) fn painted(tris: Vec<[Point; 3]>, colors: Vec<Option<Color32>>) -> Self {
        if colors.iter().any(Option::is_some) {
            Self::Painted(tris, colors)
        } else {
            Self::Mesh(tris)
        }
    }
}
#[derive(Default)]
pub(super) struct Camera {
    yaw: f32,
    uv: uv::View,
    pub(super) studio: studio::Studio,
    pitch: f32,
    zoom: f32,
    pan: egui::Vec2,
    pub(super) wire: bool,
    spectrum: bool,
    channel: usize,
    overlay: bool,
    delta: bool,
    wave_zoom: f32,
    wave_start: f32,
    #[cfg(feature = "audio-output")]
    pub(super) seek: Option<(usize, f32)>,
    #[cfg(feature = "audio-output")]
    pub(super) playhead: Option<(usize, f32)>,
    neutral: bool,
    edges: bool,
    ghost: bool,
    mesh_overlay: bool,
    shadow: bool,
    heat: bool,
    changes: bool,
    side: usize,
    normals: bool,
    parts: parts::Controls,
    bounds: bool,
    shared: bool,
    hide_travel: bool,
    hidden_layers: BTreeSet<String>,
    textures: [Option<egui::TextureHandle>; 2],
}
impl Camera {
    pub(super) fn suspend(&mut self) {
        self.textures = Default::default();
        self.uv.suspend();
    }
    pub(super) fn apply(&mut self, prefs: Options) {
        (self.yaw, self.pitch) = match prefs.camera {
            1 => (0., std::f32::consts::FRAC_PI_2),
            2 => (-std::f32::consts::FRAC_PI_2, 0.),
            3 => (std::f32::consts::FRAC_PI_4, 0.61548),
            _ => (0., 0.),
        };
        self.studio.mode = prefs.lighting.min(7);
        self.studio.preset(prefs.environment);
    }
}
pub(super) fn show(
    ui: &mut Ui,
    tools: &mut Ui,
    sides: &[Asset; 2],
    camera: &mut Camera,
    height: f32,
) -> f32 {
    let start = ui.cursor().top();
    if sides.iter().all(|s| matches!(s.plot, Plot::None)) {
        return 0.;
    }
    if sides
        .iter()
        .any(|s| matches!(s.plot, Plot::Audio(_, Some(_), _)))
    {
        tools
            .checkbox(&mut camera.spectrum, "Spectrogram · first channel")
            .on_hover_text(
                "Time runs left to right. Frequency rises from zero to half the sample rate.",
            );
    }
    let channels = sides
        .iter()
        .filter_map(|a| {
            if let Plot::Audio(_, _, e) = &a.plot {
                Some(e.bands.len())
            } else {
                None
            }
        })
        .max()
        .unwrap_or(0);
    if channels > 0 && !camera.spectrum {
        chrome::heading(tools, "Waveform");
        tools.horizontal_wrapped(|ui| {
            chrome::combo(ui, "channel")
                .selected_text(if camera.channel == 0 {
                    "All channels".into()
                } else {
                    format!("Channel {}", camera.channel)
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut camera.channel, 0, "All channels");
                    for i in 1..channels {
                        ui.selectable_value(&mut camera.channel, i, format!("Channel {i}"));
                    }
                });
            ui.add(
                egui::Slider::new(&mut camera.wave_zoom, 0.0..=5.)
                    .show_value(false)
                    .text("Zoom"),
            );
            let end = 1. - (-camera.wave_zoom).exp2();
            camera.wave_start = camera.wave_start.min(end);
            if end > 0. {
                ui.add(
                    egui::Slider::new(&mut camera.wave_start, 0.0..=end)
                        .text("Start")
                        .show_value(false),
                );
            }
            if sides.iter().all(|s| matches!(s.plot, Plot::Audio(..))) {
                ui.checkbox(&mut camera.overlay, "Overlay peaks");
                ui.checkbox(&mut camera.delta, "Peak difference");
            }
        });
        if camera.overlay || camera.delta {
            ui.weak(
                "Normalized time · gold shows the other side · differences compare peak levels",
            );
        }
    }
    let model_sides = sides.each_ref().map(|s| {
        matches!(
            s.plot,
            Plot::Mesh(_)
                | Plot::Painted(..)
                | Plot::Mapped(..)
                | Plot::Points(_)
                | Plot::Segments(_)
        )
    });
    let models = model_sides.contains(&true);
    let max_distance = sides
        .iter()
        .flat_map(|s| &s.distances)
        .copied()
        .fold(0., f32::max);
    let mut heights = vec![];
    if models {
        for side in sides {
            match &side.plot {
                Plot::Segments(segments) => heights.extend(segments.iter().map(|s| s.1[2])),
                Plot::Points(pts) => heights.extend(pts.iter().map(|p| p[2])),
                _ => {}
            }
        }
        heights.retain(|v| v.is_finite());
        heights.sort_unstable_by(f32::total_cmp);
        heights.dedup();
        ui.label("Drag to orbit · Shift-drag to pan");
        chrome::heading(tools, "View settings");
        chrome::bar(tools, |ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 125.).clamp(40., 150.);
            ui.add(
                egui::Slider::new(&mut camera.zoom, -2.0..=3.0)
                    .show_value(false)
                    .text("Zoom"),
            );
            if ui.button("Reset").clicked() {
                *camera = Camera::default()
            }
            if sides
                .iter()
                .any(|s| matches!(s.plot, Plot::Mesh(_) | Plot::Painted(..) | Plot::Mapped(..)))
            {
                ui.checkbox(&mut camera.wire, "Wireframe");
                ui.menu_button("Overlays", |ui| {
                    ui.checkbox(&mut camera.edges, "Edges");
                    ui.checkbox(&mut camera.normals, "Normals");
                    ui.checkbox(&mut camera.shadow, "Shadow").on_hover_text(
                        "Project the model onto its ground plane using a fixed light direction",
                    );
                });
                camera.parts.controls(ui, sides);
                if sides.iter().any(|s| matches!(s.plot, Plot::Painted(..))) {
                    ui.checkbox(&mut camera.neutral, "Neutral");
                }
            }
            if sides
                .iter()
                .any(|s| matches!(&s.plot,Plot::Segments(lines) if lines.iter().any(|s|s.2)))
            {
                ui.checkbox(&mut camera.hide_travel, "Hide travel");
            }
            if sides.iter().any(|s| !s.layers.is_empty()) {
                ui.menu_button("Board layers", |ui| {
                    if ui.button("Show all").clicked() {
                        camera.hidden_layers.clear();
                    }
                    for name in sides
                        .iter()
                        .flat_map(|s| s.layers.keys())
                        .collect::<BTreeSet<_>>()
                    {
                        let mut on = !camera.hidden_layers.contains(name);
                        if ui.checkbox(&mut on, name).changed() {
                            if on {
                                camera.hidden_layers.remove(name);
                            } else {
                                camera.hidden_layers.insert(name.clone());
                            }
                        }
                    }
                });
            }
            ui.checkbox(&mut camera.bounds, "Bounds");
            if model_sides == [true, true] {
                ui.menu_button("Compare views", |ui| {
                    ui.checkbox(&mut camera.shared, "Shared scale");
                    for (index,title) in ["Split","Before","After"].into_iter().enumerate(){
                        ui.selectable_value(&mut camera.side,index,title);
                    }
                    if sides.iter().all(|s|!s.plot.geometry().is_empty()){
                        ui.checkbox(&mut camera.ghost,"Other revision wireframe").on_hover_text("Overlay the other revision in a common coordinate system");
                        ui.checkbox(&mut camera.mesh_overlay,"Transparent overlay");
                        if max_distance>0.{
                            ui.checkbox(&mut camera.heat,"Surface distance").on_hover_text(format!("Triangle centers to nearest opposite surface. Blue = 0, red = {max_distance:.5} model units."));
                        }
                        ui.checkbox(&mut camera.changes,"Highlight changed faces").on_hover_text("Exact triangle coordinates, ignoring ordering and winding. Orange = removed, cyan = added.");
                        for (i,asset) in sides.iter().enumerate(){
                            ui.label(format!("{} {}",asset.changed_faces.iter().filter(|v|**v).count(),["removed","added"][i]));
                        }
                    }
                });
            }
            if sides.iter().any(|s| matches!(s.plot, Plot::Points(_))) {
                ui.menu_button("Points", |ui| {
                    ui.add(
                        egui::Slider::new(&mut camera.studio.point_size, 0.5..=7.).text("Radius"),
                    );
                    ui.add(egui::Slider::new(&mut camera.studio.stride, 1..=16).text("Stride"));
                    for (i, t) in ["Solid", "Elevation", "Depth"].iter().enumerate() {
                        ui.selectable_value(&mut camera.studio.point_color, i, *t);
                    }
                });
            }
            if heights.len() > 1 {
                ui.checkbox(&mut camera.studio.slice, "Z slice");
                if camera.studio.slice {
                    camera.studio.layer = camera.studio.layer.min(heights.len() - 1);
                    ui.add(
                        egui::Slider::new(&mut camera.studio.layer, 0..=heights.len() - 1)
                            .show_value(false),
                    );
                    ui.label(format!("Z {:.4}", heights[camera.studio.layer]));
                }
            }
            camera.uv.controls(ui, sides);
            camera.studio.controls(
                ui,
                sides.iter().any(|s| {
                    matches!(s.plot, Plot::Mesh(_) | Plot::Painted(..) | Plot::Mapped(..))
                }),
            );
            if camera.studio.turn {
                camera.yaw =
                    (camera.yaw + ui.input(|i| i.stable_dt.min(0.1)) * 0.7) % std::f32::consts::TAU;
                ui.ctx().request_repaint();
            }
            ui.menu_button("Orientation", |ui| {
                for (title, yaw, pitch) in [
                    ("Front", 0., 0.),
                    ("Top", 0., 1.5707964),
                    ("Back", std::f32::consts::PI, 0.),
                    ("Right", -1.5707964, 0.),
                    ("Left", 1.5707964, 0.),
                    ("Bottom", 0., -1.5707964),
                    ("Iso", 0.7853982, 0.61548),
                ] {
                    if ui.button(title).clicked() {
                        camera.studio.turn = false;
                        camera.yaw = yaw;
                        camera.pitch = pitch;
                        ui.close_menu();
                    }
                }
            });
        });
    }
    let h = (height * 0.45).clamp(72., 350.);
    let single = if model_sides == [true, true] {
        camera.side.checked_sub(1)
    } else {
        None
    };
    let single =
        single.or_else(|| only_present(sides.each_ref().map(|s| !matches!(s.plot, Plot::None))));
    let vertical = stacked(ui, single);
    let h = if vertical { (h * 0.6).max(90.) } else { h };
    comparison(ui, single, |col, i| {
        col.strong(["Before", "After"][i]);
        let (resp, p) = col.allocate_painter(
            egui::vec2(col.available_width(), h),
            egui::Sense::click_and_drag(),
        );
        let rect = resp.rect;
        let color = interface::accent(col);
        if models {
            gesture::canvas(&resp, &mut camera.zoom, &mut camera.pan, -2.0..=3.);
            let delta = gesture::arrows(col, &resp, ["Before model", "After model"][i]);
            if delta != egui::Vec2::ZERO {
                camera.studio.turn = false;
                camera.yaw += delta.x * 0.1;
                camera.pitch += delta.y * 0.1;
            }
            resp.clone().on_hover_text(
                "Drag or use arrow keys to orbit. Shift-drag to pan. Pinch or Ctrl-scroll to zoom.",
            );
        }
        if models && resp.dragged() {
            let d = resp.drag_delta();
            if col.input(|i| i.modifiers.shift) {
                camera.pan += d
            } else {
                camera.studio.turn = false;
                camera.yaw += d.x * 0.01;
                camera.pitch += d.y * 0.01;
            }
        }
        if let Plot::Mapped(_, _, m) = &sides[i].plot {
            if camera.uv.mode == 1 {
                camera.uv.layout(&p, rect, m, i, &resp);
                return;
            }
        }
        match &sides[i].plot {
            Plot::None
            | Plot::Table(_)
            | Plot::Sheets(_)
            | Plot::Database(_)
            | Plot::Graph(_)
            | Plot::Animation(_)
            | Plot::Document(_) => {}
            Plot::Palette(colors) => {
                let n = (rect.width() / 18.).max(1.) as usize;
                let size = (rect.height() / colors.len().div_ceil(n) as f32).min(18.);
                for (k, c) in colors.iter().enumerate() {
                    let tile = egui::Rect::from_min_size(
                        rect.min + egui::vec2((k % n) as f32 * 18., (k / n) as f32 * size),
                        egui::vec2(17., size),
                    );
                    p.rect_filled(tile, 0., *c);
                    if resp.hover_pos().is_some_and(|pos| tile.contains(pos)) {
                        let [r, g, b, a] = c.to_srgba_unmultiplied();
                        let hex = format!("#{r:02X}{g:02X}{b:02X}{a:02X}");
                        let delta = if let Plot::Palette(other) = &sides[1 - i].plot {
                            other
                                .get(k)
                                .map(|o| {
                                    let rgb = o.to_srgba_unmultiplied();
                                    let d = [r, g, b]
                                        .into_iter()
                                        .zip(rgb)
                                        .map(|(x, y)| f32::from(x.abs_diff(y)).powi(2))
                                        .sum::<f32>()
                                        .sqrt();
                                    format!(" · RGB distance {d:.2}")
                                })
                                .unwrap_or_default()
                        } else {
                            String::new()
                        };
                        if resp.clicked() {
                            col.ctx().copy_text(hex.clone())
                        }
                        resp.clone().on_hover_text(format!(
                            "{hex} · RGBA {r}, {g}, {b}, {a}{delta} · click to copy"
                        ));
                    }
                }
            }
            Plot::Audio(_, Some(image), _) if camera.spectrum => {
                if camera.textures[i].is_none() && !upload_fits(col.ctx(), image.size, None) {
                    col.weak("Spectrogram exceeds the texture budget.");
                    return;
                }
                let texture = camera.textures[i].get_or_insert_with(|| {
                    col.ctx()
                        .load_texture("spectrum", image.clone(), egui::TextureOptions::LINEAR)
                });
                p.image(
                    texture.id(),
                    chrome::image_rect(
                        rect,
                        texture.size_vec2() * chrome::fit(texture.size_vec2(), rect.size()),
                    ),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            Plot::Audio(_, _, e) => {
                let Some(band) = e.bands.get(camera.channel).filter(|b| !b.is_empty()) else {
                    col.weak("Channel unavailable");
                    return;
                };
                let other = if let Plot::Audio(_, _, o) = &sides[1 - i].plot {
                    o.bands.get(camera.channel).filter(|b| !b.is_empty())
                } else {
                    None
                };
                let peak_value = band.iter().copied().fold(0.0f32, f32::max);
                let label = if peak_value > 0. {
                    format!("Peak {:.1} dBFS", 20. * peak_value.log10())
                } else {
                    "Silence".into()
                };
                col.add(egui::ProgressBar::new(peak_value).text(label))
                    .on_hover_text("Maximum sample magnitude in the analyzed channel or mix");
                let width = rect.width().max(1.);
                let span = (-camera.wave_zoom).exp2();
                let steps = (width as usize).clamp(1, 2048);
                let peak = |v: &[f32], t: f32| v[((t * v.len() as f32) as usize).min(v.len() - 1)];
                for k in 0..steps {
                    let f = k as f32 / steps as f32;
                    let t = camera.wave_start + span * f;
                    let a = peak(band, t);
                    let b = other.map(|v| peak(v, t)).unwrap_or(0.);
                    let mid = egui::pos2(rect.left() + width * f, rect.center().y);
                    let d = egui::vec2(0., rect.height() * 0.48);
                    let y = if camera.delta { (a - b).abs() } else { a };
                    p.line_segment([mid - d * y, mid + d * y], (1., color));
                    if camera.overlay && other.is_some() {
                        p.line_segment(
                            [mid - d * b, mid + d * b],
                            (1., Color32::from_rgba_unmultiplied(255, 180, 10, 125)),
                        );
                    }
                }
                if let Some(pos) = resp.hover_pos() {
                    let t = (camera.wave_start
                        + span * ((pos.x - rect.left()) / width).clamp(0., 1.))
                        * e.seconds;
                    resp.clone().on_hover_text(format!("{t:.3} s"));
                    #[cfg(feature = "audio-output")]
                    if resp.clicked() && camera.playhead.is_some_and(|(side, _)| side == i) {
                        camera.seek = Some((i, t));
                    }
                }
                #[cfg(feature = "audio-output")]
                if let Some((side, t)) = camera.playhead {
                    if side == i && e.seconds > 0. {
                        let x = rect.left() + width * (t / e.seconds - camera.wave_start) / span;
                        p.vline(x, rect.y_range(), (2., Color32::LIGHT_GREEN));
                    }
                }
            }
            plot => {
                let (tris, points, segments) = match plot {
                    Plot::Points(v) => (&[][..], v.as_slice(), &[][..]),
                    Plot::Mesh(v) | Plot::Painted(v, _) | Plot::Mapped(v, _, _) => {
                        (v.as_slice(), v.as_flattened(), &[][..])
                    }
                    Plot::Segments(lines) => (&[][..], &[][..], lines.as_slice()),
                    _ => unreachable!(),
                };
                let mut min = [f32::MAX; 3];
                let mut max = [f32::MIN; 3];
                for v in points
                    .iter()
                    .chain(segments.iter().flat_map(|s| [&s.0, &s.1]))
                {
                    for j in 0..3 {
                        if !v[j].is_finite() || v[j].abs() > 1e15 {
                            return;
                        }
                        min[j] = min[j].min(v[j]);
                        max[j] = max[j].max(v[j]);
                    }
                }
                if points.is_empty() && segments.is_empty() {
                    return;
                }
                if camera.shared
                    || camera.ghost
                    || camera.mesh_overlay
                    || camera.heat
                    || camera.changes
                {
                    for side in sides {
                        let mut extend = |pt: &Point| {
                            for j in 0..3 {
                                if pt[j].is_finite() && pt[j].abs() <= 1e15 {
                                    min[j] = min[j].min(pt[j]);
                                    max[j] = max[j].max(pt[j]);
                                }
                            }
                        };
                        match &side.plot {
                            Plot::Mesh(v) | Plot::Painted(v, _) | Plot::Mapped(v, _, _) => {
                                v.as_flattened().iter().for_each(extend)
                            }
                            Plot::Points(v) => v.iter().for_each(extend),
                            Plot::Segments(v) => {
                                for (a, b, _) in v {
                                    extend(a);
                                    extend(b)
                                }
                            }
                            _ => {}
                        }
                    }
                }
                let components = sides[i].parts.as_deref();
                if let Some([low, high]) = camera.parts.bounds(components) {
                    min = low;
                    max = high;
                }
                let span = (0..3).map(|j| max[j] - min[j]).fold(1e-12, f32::max);
                let scale = rect.width().min(h) * 0.75 * camera.zoom.exp2() / span;
                let (s, c) = camera.yaw.sin_cos();
                let (a, b) = camera.pitch.sin_cos();
                let project = |pt: Point| {
                    let [x, y, z]: Point = std::array::from_fn(|j| pt[j] - (min[j] + max[j]) * 0.5);
                    rect.center()
                        + camera.pan
                        + egui::vec2(x * c + z * s, -y * b + (z * c - x * s) * a)
                            * scale
                            * camera
                                .studio
                                .perspective_scale((y * a + (z * c - x * s) * b) / span)
                };
                let center: Point = std::array::from_fn(|j| (min[j] + max[j]) * 0.5);
                if camera.studio.background != 0 {
                    p.rect_filled(
                        rect,
                        0.,
                        Color32::from_gray(if camera.studio.background == 1 {
                            25
                        } else {
                            235
                        }),
                    );
                }
                let floor =
                    |u: f32, v: f32| project([center[0] + u * span, min[1], center[2] + v * span]);
                if camera.studio.ground {
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            floor(-0.5, -0.5),
                            floor(0.5, -0.5),
                            floor(0.5, 0.5),
                            floor(-0.5, 0.5),
                        ],
                        Color32::from_gray(105),
                        egui::Stroke::NONE,
                    ));
                }
                if camera.studio.grid {
                    for n in -5..=5 {
                        let t = n as f32 / 10.;
                        for line in [
                            [floor(t, -0.5), floor(t, 0.5)],
                            [floor(-0.5, t), floor(0.5, t)],
                        ] {
                            p.line_segment(line, (1., Color32::GRAY));
                        }
                    }
                }
                if camera.studio.axes {
                    let origin = rect.left_bottom() + egui::vec2(33., -33.);
                    for (axis, name, tint) in [
                        (egui::vec2(c, s * a), "X", Color32::LIGHT_RED),
                        (egui::vec2(0., -b), "Y", Color32::GREEN),
                        (egui::vec2(s, c * a), "Z", Color32::LIGHT_BLUE),
                    ] {
                        p.line_segment([origin, origin + axis * 19.], (2., tint));
                        p.text(
                            origin + axis * 26.,
                            egui::Align2::CENTER_CENTER,
                            name,
                            egui::FontId::monospace(11.),
                            tint,
                        );
                    }
                }
                if camera.bounds {
                    let corner = |n: usize| {
                        project(std::array::from_fn(|j| {
                            if n & (1 << j) == 0 {
                                min[j]
                            } else {
                                max[j]
                            }
                        }))
                    };
                    for n in 0..8 {
                        for bit in [1, 2, 4] {
                            if n & bit == 0 {
                                p.line_segment(
                                    [corner(n), corner(n | bit)],
                                    (1., col.visuals().weak_text_color()),
                                );
                            }
                        }
                    }
                }
                if !segments.is_empty() {
                    let mut hidden = vec![false; segments.len()];
                    for name in &camera.hidden_layers {
                        if let Some(list) = sides[i].layers.get(name) {
                            for &index in list {
                                if let Some(v) = hidden.get_mut(index) {
                                    *v = true;
                                }
                            }
                        }
                    }
                    for (segment, &(from, to, travel)) in segments.iter().enumerate() {
                        if hidden[segment] {
                            continue;
                        }
                        if camera.studio.slice
                            && heights
                                .get(camera.studio.layer)
                                .is_some_and(|&z| z != to[2])
                        {
                            continue;
                        }
                        if travel && camera.hide_travel {
                            continue;
                        }
                        p.line_segment(
                            [project(from), project(to)],
                            if travel {
                                (0.65, col.visuals().weak_text_color())
                            } else {
                                (1.25, color)
                            },
                        );
                    }
                } else if tris.is_empty() {
                    for v in points.iter().step_by(camera.studio.stride.max(1)) {
                        if camera.studio.slice
                            && heights.get(camera.studio.layer).is_some_and(|&z| z != v[2])
                        {
                            continue;
                        }
                        let k = if camera.studio.point_color == 1 { 1 } else { 2 };
                        let t = (v[k] - min[k]) / (max[k] - min[k]).max(1e-12);
                        let tint = if camera.studio.point_color == 0 {
                            color
                        } else {
                            Color32::from_rgb((245. * t) as u8, 135, (255. * (1. - t)) as u8)
                        };
                        p.circle_filled(project(*v), camera.studio.point_size, tint);
                    }
                } else {
                    if camera.shadow {
                        for (index, tri) in tris.iter().enumerate() {
                            if let Plot::Mapped(_, _, m) = plot {
                                if !camera.uv.visible(m, index) {
                                    continue;
                                }
                            }
                            for t in camera
                                .parts
                                .transform(components, index, *tri, center, span)
                                .into_iter()
                                .flatten()
                            {
                                let shadow = t.map(|[x, y, z]| {
                                    project([
                                        x + (y - min[1]) * 0.45,
                                        min[1],
                                        z + (y - min[1]) * 0.25,
                                    ])
                                });
                                p.add(egui::Shape::convex_polygon(
                                    shadow.to_vec(),
                                    Color32::from_black_alpha(42),
                                    egui::Stroke::NONE,
                                ));
                            }
                        }
                    }
                    let mut faces = tris
                        .iter()
                        .enumerate()
                        .flat_map(|(index, tri)| {
                            camera
                                .parts
                                .transform(components, index, *tri, center, span)
                                .into_iter()
                                .flatten()
                                .map(move |t| (index, t))
                        })
                        .map(|(index, tri)| {
                            let depth = tri
                                .iter()
                                .map(|[x, y, z]| {
                                    ((y - center[1]) * a
                                        + ((z - center[2]) * c - (x - center[0]) * s) * b)
                                        / span
                                        / 3.
                                })
                                .sum::<f32>();
                            let [v0, v1, v2] = tri.map(|pt| {
                                let [x, y, z] = pt.map(|x| x / span);
                                [
                                    x * c + z * s,
                                    y * b - (z * c - x * s) * a,
                                    y * a + (z * c - x * s) * b,
                                ]
                            });
                            let [x, y, z]: Point = std::array::from_fn(|j| v1[j] - v0[j]);
                            let [u, v, w]: Point = std::array::from_fn(|j| v2[j] - v0[j]);
                            let [nx, ny, nz] = [y * w - z * v, z * u - x * w, x * v - y * u];
                            let magnitude = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-10);
                            (
                                depth,
                                tri.map(project),
                                [nx / magnitude, ny / magnitude, nz / magnitude],
                                index,
                                egui::vec2(nx, -ny) / magnitude,
                            )
                        })
                        .collect::<Vec<_>>();
                    if !camera.wire {
                        faces.sort_unstable_by(|a, b| a.0.total_cmp(&b.0))
                    }
                    let rotate = |[x, y, z]: Point| {
                        [
                            x * c + z * s,
                            y * b - (z * c - x * s) * a,
                            y * a + (z * c - x * s) * b,
                        ]
                    };
                    for (depth, [a, b, c], n, index, normal) in faces {
                        let normals = components
                            .filter(|_| !camera.parts.clipped())
                            .map(|part| part.normals[index].map(rotate))
                            .unwrap_or([n; 3]);
                        if camera.parts.normals {
                            for (v, [x, y, _]) in [a, b, c].into_iter().zip(normals) {
                                p.line_segment(
                                    [v, v + egui::vec2(x, -y) * 10.],
                                    (1., Color32::LIGHT_GREEN),
                                );
                            }
                        }
                        if camera.studio.cull && n[2] <= 0. {
                            continue;
                        }
                        let color = match plot {
                            Plot::Painted(_, colors) | Plot::Mapped(_, colors, _)
                                if !camera.neutral =>
                            {
                                colors.get(index).copied().flatten().unwrap_or(color)
                            }
                            _ => color,
                        };
                        if let Plot::Mapped(_, _, m) = plot {
                            if !camera.uv.visible(m, index) {
                                continue;
                            }
                        }
                        if !camera.wire {
                            let mut drawn = false;
                            if let Plot::Mapped(_, _, m) = plot {
                                if camera.studio.mode < 2 && !camera.parts.clipped() {
                                    if let Some(coords) =
                                        camera.uv.coords(m).get(index).copied().flatten()
                                    {
                                        if let Some(id) = camera.uv.texture(&p, m, i, index) {
                                            let mut mesh = egui::Mesh::with_texture(id);
                                            let tint =
                                                camera.studio.shade(Color32::WHITE, n, depth);
                                            for (pos, uv) in [a, b, c].into_iter().zip(coords) {
                                                mesh.vertices.push(egui::epaint::Vertex {
                                                    pos,
                                                    uv,
                                                    color: tint,
                                                });
                                            }
                                            mesh.indices.extend([0, 1, 2]);
                                            p.add(egui::Shape::mesh(mesh));
                                            drawn = true;
                                        }
                                    }
                                }
                            }
                            if !drawn
                                && camera.parts.smooth
                                && components.is_some()
                                && !camera.parts.clipped()
                            {
                                let mut mesh = egui::Mesh::default();
                                for (pos, v) in [a, b, c].into_iter().zip(normals) {
                                    mesh.colored_vertex(pos, camera.studio.shade(color, v, depth));
                                }
                                mesh.indices.extend([0, 1, 2]);
                                p.add(egui::Shape::mesh(mesh));
                                drawn = true;
                            }
                            if !drawn {
                                p.add(egui::Shape::convex_polygon(
                                    vec![a, b, c],
                                    camera.studio.shade(color, n, depth),
                                    egui::Stroke::NONE,
                                ));
                            }
                        }
                        if camera.normals {
                            let center = a + ((b - a) + (c - a)) / 3.;
                            p.line_segment(
                                [center, center + normal * 12.],
                                (1., Color32::LIGHT_GREEN),
                            );
                        }
                        if camera.heat && max_distance > 0. {
                            if let Some(d) = sides[i].distances.get(index) {
                                let t = d / max_distance;
                                let tint = Color32::from_rgb(
                                    (t * 255.) as u8,
                                    (160. * (1. - (2. * t - 1.).abs())) as u8,
                                    ((1. - t) * 255.) as u8,
                                );
                                p.add(egui::Shape::convex_polygon(
                                    vec![a, b, c],
                                    tint,
                                    egui::Stroke::NONE,
                                ));
                            }
                        } else if camera.changes && sides[i].changed_faces.get(index) == Some(&true)
                        {
                            let tint = if i == 0 {
                                Color32::from_rgb(254, 146, 45)
                            } else {
                                Color32::from_rgb(60, 223, 255)
                            };
                            p.add(egui::Shape::convex_polygon(
                                vec![a, b, c],
                                tint.gamma_multiply(0.5),
                                (1., tint),
                            ));
                        }
                        if !camera.edges && !camera.wire {
                            continue;
                        }
                        for edge in [[a, b], [b, c], [c, a]] {
                            p.line_segment(edge, (1., color));
                        }
                    }
                    if camera.ghost || camera.mesh_overlay {
                        let tint = if i == 0 {
                            Color32::from_rgba_unmultiplied(60, 223, 255, 105)
                        } else {
                            Color32::from_rgba_unmultiplied(254, 146, 45, 105)
                        };
                        for tri in sides[1 - i].plot.geometry() {
                            if !tri
                                .iter()
                                .flatten()
                                .all(|v| v.is_finite() && v.abs() <= 1e15)
                            {
                                continue;
                            }
                            let [a, b, c] = tri.map(project);
                            if camera.mesh_overlay {
                                p.add(egui::Shape::convex_polygon(
                                    vec![a, b, c],
                                    tint.gamma_multiply(0.5),
                                    egui::Stroke::NONE,
                                ));
                            }
                            if !camera.ghost {
                                continue;
                            }
                            for edge in [[a, b], [b, c], [c, a]] {
                                p.line_segment(edge, (1., tint));
                            }
                        }
                    }
                }
            }
        }
    });
    ui.cursor().top() - start
}
