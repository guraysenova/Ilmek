use super::*;
use std::f32::consts::{PI, TAU};
#[derive(Clone)]
pub(super) struct Library {
    mapping: uv::Mapping,
    colors: Vec<Color32>,
    scales: BTreeMap<(usize, String), [f32; 2]>,
    channels: BTreeMap<(usize, String), std::sync::Arc<egui::ColorImage>>,
}
pub(super) fn read(
    root: &Path,
    src: &Source,
    bytes: &[u8],
    fields: &mut Fields,
) -> Option<Library> {
    if bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut library = Library {
        mapping: Default::default(),
        colors: Vec::new(),
        scales: Default::default(),
        channels: Default::default(),
    };
    let mut id = None;
    let mut textures = 0;
    for line in std::str::from_utf8(bytes).ok()?.lines().take(60000) {
        let line = line.split('#').next()?.trim();
        if line.len() > 1024 {
            continue;
        }
        let mut words = line.split_whitespace();
        let Some(tag) = words.next() else { continue };
        let value = line[tag.len()..].trim();
        if tag == "newmtl" {
            if library.colors.len() >= 128 {
                break;
            }
            let index = library.mapping.material(value);
            library
                .colors
                .resize(library.colors.len().max(index + 1), Color32::GRAY);
            id = Some(index);
            continue;
        }
        let Some(i) = id else { continue };
        let name = library.mapping.names[i].clone();
        if tag == "Kd" {
            let mut rgb = [0.; 3];
            if rgb.iter_mut().all(|out| {
                if let Some(v) = words
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                {
                    *out = v;
                    true
                } else {
                    false
                }
            }) {
                library.colors[i] = scene::linear(rgb);
            }
        } else if matches!(
            tag,
            "map_Kd"
                | "map_Pr"
                | "map_Pm"
                | "norm"
                | "bump"
                | "map_Bump"
                | "map_Ke"
                | "map_d"
                | "disp"
        ) && textures < 8
        {
            textures += 1;
            let mut temp = uv::Mapping::default();
            let key = format!("{name} · {tag}");
            let Some((scale, path)) = texture_options(value) else {
                formats::field(
                    fields,
                    &format!("Texture · {key}"),
                    "Unsupported map options",
                );
                continue;
            };
            formats::field(
                fields,
                &format!("Tiling · {key}"),
                &format!("{} × {}", scale[0], scale[1]),
            );
            if temp.texture(root, src, path, &key, fields).is_some() {
                library.scales.insert((i, tag.into()), scale);
                if let Some(hash) = fields.get(&format!("Resource · {path}")).cloned() {
                    formats::field(fields, &format!("Channel · {key}"), &hash);
                }
                if let Some(image) = temp.maps.remove(&0) {
                    if tag == "map_Kd" {
                        library.mapping.maps.insert(i, image.clone());
                    }
                    library.channels.insert((i, tag.into()), image);
                }
            } else {
                formats::field(
                    fields,
                    &format!("Texture · {key}"),
                    "Unavailable or over budget",
                );
            }
        }
        if matches!(
            tag,
            "Kd" | "Ka"
                | "Ks"
                | "Ke"
                | "Ns"
                | "Ni"
                | "illum"
                | "d"
                | "Tr"
                | "Pr"
                | "Pm"
                | "map_Kd"
                | "map_Pr"
                | "map_Pm"
                | "bump"
                | "map_Bump"
                | "map_Ke"
                | "map_d"
                | "disp"
                | "norm"
                | "map_Ka"
        ) {
            formats::field(fields, &format!("Material · {name} · {tag}"), value);
        }
    }
    if library.colors.is_empty() {
        return None;
    }
    for (id, name) in library.mapping.names.iter().enumerate() {
        let channels = library
            .channels
            .keys()
            .filter(|(i, _)| *i == id)
            .map(|(_, tag)| tag.as_str())
            .collect::<Vec<_>>();
        if !channels.is_empty() {
            formats::field(
                fields,
                &format!("Texture set · {name}"),
                &channels.join(", "),
            );
        }
    }
    formats::field(fields, "Materials", &library.colors.len().to_string());
    Some(library)
}
impl Library {
    pub(super) fn thumbnail(&self) -> egui::ColorImage {
        let mut out = egui::ColorImage::new([64, 64], Color32::TRANSPARENT);
        let studio = studio::Studio::default();
        for y in 0..64 {
            for x in 0..64 {
                let u = (x as f32 - 31.5) / 31.;
                let v = (31.5 - y as f32) / 31.;
                let z = 1. - u * u - v * v;
                if z >= 0. {
                    out[(x, y)] = studio.shade(self.colors[0], [u, v, z.sqrt()], z.sqrt())
                }
            }
        }
        out
    }
    fn surface(&self, name: &str, shape: usize, repeat: usize) -> plot::Plot {
        self.channel_surface(name, shape, repeat, "map_Kd")
    }
    fn channel_surface(
        &self,
        name: &str,
        shape: usize,
        repeat: usize,
        channel: &str,
    ) -> plot::Plot {
        if shape == 0 {
            return plot::Plot::Palette(self.colors.clone());
        }
        let Some(id) = self.mapping.names.iter().position(|s| s == name) else {
            return plot::Plot::None;
        };
        let mut m = self.mapping.clone();
        let [sx, sy] = self
            .scales
            .get(&(id, channel.to_owned()))
            .copied()
            .unwrap_or([1.; 2])
            .map(|v| v * repeat as f32);
        let texture = self.channels.get(&(id, channel.to_owned()));
        if channel != "map_Kd" {
            let Some(image) = texture else {
                return plot::Plot::None;
            };
            m.maps.clear();
            m.maps.insert(id, image.clone());
        }
        let mut tris = vec![];
        let mut add = |points: [[f32; 3]; 4], coords: [egui::Pos2; 4]| {
            for face in [[0, 1, 2], [0, 2, 3]] {
                tris.push(face.map(|i| points[i]));
                m.coords.push(Some(face.map(|i| coords[i])));
                m.materials.push(id);
            }
        };
        let [nx, ny] = match shape {
            1 => [32, 16],
            3 if channel == "disp" => [32, 32],
            4 => [32, 1],
            5 => [32, 12],
            _ => [1, 1],
        };
        for face in 0..if shape == 2 { 6 } else { 1 } {
            for y in 0..ny {
                for x in 0..nx {
                    let st = [[x, y], [x + 1, y], [x + 1, y + 1], [x, y + 1]]
                        .map(|[i, j]| [i as f32 / nx as f32, j as f32 / ny as f32]);
                    let points = st.map(|[u, v]| {
                        let (s, c) = (u * TAU).sin_cos();
                        let (a, b) = ((v - 0.5) * PI).sin_cos();
                        let (x, y) = (2. * u - 1., 2. * v - 1.);
                        match shape {
                            1 => [b * s, a, b * c],
                            2 => match face {
                                0 => [x, y, 1.],
                                1 => [-x, y, -1.],
                                2 => [1., y, -x],
                                3 => [-1., y, x],
                                4 => [x, 1., -y],
                                _ => [x, -1., y],
                            },
                            4 => [s, y, c],
                            5 => {
                                let (a, b) = (v * TAU).sin_cos();
                                [(1. + 0.35 * b) * s, 0.35 * a, (1. + 0.35 * b) * c]
                            }
                            3 if channel == "disp" => {
                                let img = texture.unwrap();
                                let coord =
                                    |t: f32, n: usize| (t.rem_euclid(1.) * n as f32) as usize;
                                let h = img[(
                                    coord(u * sx, img.width()).min(img.width() - 1),
                                    coord((1. - v) * sy, img.height()).min(img.height() - 1),
                                )]
                                    .r();
                                [x, y, f32::from(h) / 510.]
                            }
                            _ => [x, y, 0.],
                        }
                    });
                    add(points, st.map(|[u, v]| egui::pos2(u * sx, (1. - v) * sy)));
                }
            }
        }
        if shape == 4 {
            for j in 0..32 {
                for y in [-1f32, 1.] {
                    let edge = |n: usize| {
                        let (s, c) = (n as f32 * TAU / 32.).sin_cos();
                        [s, y, c]
                    };
                    let tri = if y > 0. {
                        [[0., y, 0.], edge(j), edge(j + 1)]
                    } else {
                        [[0., y, 0.], edge(j + 1), edge(j)]
                    };
                    m.coords.push(Some(tri.map(|[x, _, z]| {
                        egui::pos2((0.5 + x * 0.5) * sx, (0.5 + z * 0.5) * sy)
                    })));
                    m.materials.push(id);
                    tris.push(tri);
                }
            }
        }
        let colors = vec![
            Some(if channel == "map_Kd" {
                self.colors[id]
            } else {
                Color32::WHITE
            });
            tris.len()
        ];
        plot::Plot::Mapped(tris, colors, m)
    }
}
#[derive(Default)]
pub(super) struct View {
    selected: Option<String>,
    shape: usize,
    repeat: usize,
    channel: usize,
}
impl View {
    pub(super) fn controls(&mut self, ui: &mut Ui, sides: &mut [Asset; 2]) -> bool {
        let names = sides
            .iter()
            .filter_map(|a| a.material.as_ref())
            .flat_map(|lib| lib.mapping.names.iter())
            .collect::<BTreeSet<_>>();
        let Some(first) = names.first() else {
            return false;
        };
        let old = (self.selected.clone(), self.shape, self.repeat, self.channel);
        let channels = [
            ("map_Kd", "Diffuse"),
            ("norm", "Normal"),
            ("bump", "Bump"),
            ("map_Bump", "Height"),
            ("disp", "Displacement"),
            ("map_Ke", "Emissive"),
            ("map_d", "Opacity"),
            ("map_Pr", "Roughness"),
            ("map_Pm", "Metallic"),
        ];
        if self.selected.is_none()
            && sides
                .iter()
                .any(|a| a.fields.contains_key("Material source"))
        {
            self.shape = 1;
        }
        let name = self.selected.get_or_insert_with(|| (*first).clone());
        self.repeat = self.repeat.max(1);
        chrome::bar(ui, |ui| {
            chrome::combo(ui, "material name")
                .selected_text(name.as_str())
                .show_ui(ui, |ui| {
                    for n in names {
                        ui.selectable_value(name, n.clone(), n);
                    }
                });
            if old.0.as_ref() != Some(name) {
                self.channel = 0;
            }
            let shapes = ["Swatches", "Sphere", "Cube", "Plane", "Cylinder", "Torus"];
            chrome::combo(ui, "material mesh")
                .selected_text(shapes[self.shape])
                .show_ui(ui, |ui| {
                    for (i, n) in shapes.iter().enumerate() {
                        ui.selectable_value(&mut self.shape, i, *n);
                    }
                });
            if self.shape != 0 {
                chrome::combo(ui, "material channel")
                    .selected_text(channels[self.channel].1)
                    .show_ui(ui, |ui| {
                        for (index, (tag, label)) in channels.iter().enumerate() {
                            if index == 0
                                || sides.iter().filter_map(|s| s.material.as_ref()).any(|lib| {
                                    lib.channels.keys().any(|(i, key)| {
                                        key == tag && lib.mapping.names[*i] == *name
                                    })
                                })
                            {
                                ui.selectable_value(&mut self.channel, index, *label);
                            }
                        }
                    });
                if self.channel == 4 {
                    ui.weak("Plane uses red as height");
                }
                ui.add(
                    egui::DragValue::new(&mut self.repeat)
                        .range(1..=8)
                        .prefix("UV ×"),
                )
                .on_hover_text("Texture repetitions across the surface (1–8)");
            }
        });
        if old == (Some(name.clone()), self.shape, self.repeat, self.channel) {
            return false;
        }
        for asset in sides {
            if let Some(lib) = &asset.material {
                asset.plot = if self.channel == 0 {
                    lib.surface(name, self.shape, self.repeat)
                } else {
                    lib.channel_surface(name, self.shape, self.repeat, channels[self.channel].0)
                }
            }
        }
        true
    }
}
#[test]
fn preview_geometry() {
    let lib = read(
        Path::new("."),
        &Source::Absent,
        b"newmtl Clay\nKd 1 0 0\nPr 0.7",
        &mut Fields::new(),
    )
    .unwrap();
    assert!(lib.thumbnail()[(32, 32)].r() > 0);
    for shape in 1..=5 {
        let plot = lib.surface("Clay", shape, 2);
        assert!(!plot.geometry().is_empty());
        assert!(plot
            .geometry()
            .iter()
            .flatten()
            .flatten()
            .all(|v| v.is_finite()));
    }
    assert!(matches!(lib.surface("Other", 1, 1), plot::Plot::None));
}

#[test]
fn independent_material_channels_and_missing_maps() {
    let dir = tempfile::tempdir().unwrap();
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
        .save(dir.path().join("height.png"))
        .unwrap();
    let mut f = Fields::new();
    let lib = read(
        dir.path(),
        &Source::Disk("surface.mtl".into()),
        b"newmtl Rock\ndisp height.png\nmap_Ke missing.png",
        &mut f,
    )
    .unwrap();
    assert_eq!(f["Texture set · Rock"], "disp");
    assert!(f["Resource · missing.png"].starts_with("Missing"));
    assert!(matches!(
        lib.channel_surface("Rock", 3, 1, "map_Ke"),
        plot::Plot::None
    ));
    let plane = lib.channel_surface("Rock", 3, 1, "disp");
    assert_eq!(plane.geometry().len(), 2048);
    assert_eq!(plane.geometry()[0][0][2], 0.5);
}

pub(super) fn texture_options(value: &str) -> Option<([f32; 2], &str)> {
    let mut rest = value;
    let mut scale = [1.; 2];
    if value.split_whitespace().next() == Some("-s") {
        rest = value[2..].trim_start();
        for i in 0..3 {
            let token = rest.split_whitespace().next()?;
            let Ok(v) = token.parse::<f32>() else {
                if i == 0 {
                    return None;
                }
                break;
            };
            if !v.is_finite() || v.abs() > 1024. {
                return None;
            }
            if let Some(slot) = scale.get_mut(i) {
                *slot = v
            }
            rest = rest[token.len()..].trim_start();
        }
    }
    (!rest.is_empty() && !rest.starts_with('-')).then_some((scale, rest))
}

#[test]
fn map_tiling_options() {
    assert_eq!(
        texture_options("-s 2 -3 1 stone wall.png"),
        Some(([2., -3.], "stone wall.png"))
    );
    assert_eq!(
        texture_options("-s 2 brick.png"),
        Some(([2., 1.], "brick.png"))
    );
    for bad in ["-s NaN test.png", "-s 3", "-o 1 file.png", "-s 9e20 foo"] {
        assert!(texture_options(bad).is_none())
    }
}

// Substance Designer authoring XML only. Package references are labels,
// never instructions to fetch, instantiate or evaluate a dependency.
pub(super) fn substance(data: &[u8], f: &mut Fields) -> Option<plot::Plot> {
    use quick_xml::{events::Event, Reader};
    if data.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut reader = Reader::from_reader(data);
    let mut stack: Vec<Vec<u8>> = vec![];
    let mut graph = diagram::Graph::default();
    let mut graphs = 0;
    let mut components = 0;
    let mut uid = String::new();
    let mut label = String::new();
    let mut inputs = Vec::new();
    let mut outputs = 0;
    let mut seen = BTreeSet::new();
    for _ in 0..65536 {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let tag = e.local_name();
                let name = tag.as_ref();
                if name.len() > 128 || stack.len() >= 48 {
                    return None;
                }
                let parent = stack.last().map(Vec::as_slice).unwrap_or_default();
                let value = || {
                    e.attributes()
                        .take(32)
                        .flatten()
                        .find(|a| a.key.as_ref() == b"v" && a.value.len() <= 256)
                        .and_then(|a| String::from_utf8(a.value.into_owned()).ok())
                };
                match name {
                    b"graph" => {
                        graphs += 1;
                        if graphs > 128 {
                            return None;
                        }
                    }
                    b"compNode" => {
                        if stack.iter().any(|s| s == b"compNode") {
                            return None;
                        }
                        components += 1;
                        if components > 256 {
                            return None;
                        }
                        uid.clear();
                        label.clear();
                        inputs.clear();
                    }
                    b"uid" if parent == b"compNode" => {
                        uid = value()?.parse::<u64>().ok()?.to_string()
                    }
                    b"filter" if parent == b"compFilter" => label = value()?,
                    b"path" if parent == b"compInstance" => {
                        let raw = value()?;
                        label = raw
                            .strip_prefix("pkg:///")
                            .and_then(|s| s.split('?').next())
                            .unwrap_or("External instance")
                            .to_owned()
                    }
                    b"connRef" if parent == b"connection" && inputs.len() < 64 => {
                        inputs.push(value()?.parse::<u64>().ok()?)
                    }
                    b"identifier" if parent == b"graph" => {
                        formats::field(f, &format!("Material graph {graphs:03}"), &value()?)
                    }
                    b"identifier" if parent == b"graphoutput" || parent == b"graphOutput" => {
                        outputs += 1;
                        formats::field(f, &format!("Material output {outputs:03}"), &value()?);
                    }
                    _ => {}
                }
                if matches!(event, Event::Start(_)) {
                    stack.push(name.to_vec())
                }
            }
            Event::End(_) => {
                if stack.pop()? == b"compNode" {
                    if uid.is_empty() || graphs == 0 {
                        return None;
                    }
                    let id = format!("{graphs}/{uid}");
                    if !seen.insert(id.clone()) {
                        return None;
                    }
                    graph.add(&id, if label.is_empty() { &uid } else { &label });
                    for input in &inputs {
                        graph.connect(&format!("{graphs}/{input}"), &id)
                    }
                }
            }
            Event::DocType(_) => return None,
            Event::Eof if stack.is_empty() && graphs > 0 => {
                formats::field(f, "Material graph count", &graphs.to_string());
                return diagram::finish(graph, f);
            }
            Event::Eof => return None,
            _ => {}
        }
    }
    None
}

#[test]
fn static_substance_connections_do_not_resolve_instances() {
    let data=br#"<package><graph><identifier v="Paint"/><compNodes><compNode><uid v="1"/><compInstance><path v="https://example.invalid/a?secret=abc"/></compInstance></compNode><compNode><uid v="2"/><connection><connRef v="1"/></connection><compFilter><filter v="blend"/></compFilter></compNode></compNodes><graphoutput><identifier v="basecolor"/></graphoutput></graph></package>"#;
    let mut f = Fields::default();
    assert!(matches!(
        substance(data, &mut f),
        Some(plot::Plot::Graph(_))
    ));
    assert_eq!(f["Node · 1/2"], "blend");
    assert_eq!(f["Edge · 1/1 → 1/2"], "Connected");
    assert_eq!(f["Material output 001"], "basecolor");
    assert!(!f.values().any(|v| v.contains("secret")));
    assert!(substance(&data[..data.len() - 2], &mut Fields::new()).is_none());
    assert!(substance(b"<!DOCTYPE package><package/>", &mut Fields::new()).is_none());
}

// The archive is opaque. Only read predictable sibling exports in the same revision.
pub(super) fn exports(root: &Path, src: &Source, fields: &mut Fields) -> Option<Library> {
    let stem = Path::new(src.name()).file_stem()?.to_str()?;
    let name = "Exported maps";
    let mut library = Library {
        mapping: Default::default(),
        colors: vec![Color32::WHITE],
        scales: Default::default(),
        channels: Default::default(),
    };
    library.mapping.material(name);
    for (suffix, channel) in [
        ("BaseColor", "map_Kd"),
        ("Normal", "norm"),
        ("Roughness", "map_Pr"),
        ("Metallic", "map_Pm"),
        ("Height", "disp"),
        ("Emissive", "map_Ke"),
        ("Opacity", "map_d"),
    ] {
        let path = format!("{stem}_{suffix}.png");
        let mut map = uv::Mapping::default();
        let mut details = Fields::new();
        if map.texture(root, src, &path, name, &mut details).is_none() {
            if channel == "map_Kd" {
                return None;
            }
            continue;
        }
        let image = map.maps.remove(&0)?;
        fields.extend(details);
        if channel == "map_Kd" {
            library.mapping.maps.insert(0, image.clone());
        }
        library.channels.insert((0, channel.into()), image);
    }
    formats::field(
        fields,
        "Material source",
        "Sibling PNG exports only. The compiled archive is not rendered.",
    );
    Some(library)
}

#[test]
fn substance_exports_require_matching_base_color_and_refresh_independently() {
    let dir = tempfile::tempdir().unwrap();
    let src = Source::Disk("Oak.sbsar".into());
    let save = |file: &str, red: u8| {
        image::RgbImage::from_pixel(2, 2, image::Rgb([red, 0, 0]))
            .save(dir.path().join(file))
            .unwrap()
    };
    save("Oak_Normal.png", 40);
    save("Other_BaseColor.png", 20);
    assert!(exports(dir.path(), &src, &mut Fields::new()).is_none());
    save("Oak_BaseColor.png", 90);
    fs::write(dir.path().join(src.name()), b"opaque").unwrap();
    let asset = inspect(dir.path(), &src);
    assert!(asset.material.is_some());
    assert!(!asset.fields.contains_key("Preview issue"));
    let first = exports(dir.path(), &src, &mut Fields::new()).unwrap();
    assert_eq!(first.channels.len(), 2);
    save("Oak_BaseColor.png", 180);
    let next = exports(dir.path(), &src, &mut Fields::new()).unwrap();
    assert_eq!(first.mapping.maps[&0][(0, 0)].r(), 90);
    assert_eq!(next.mapping.maps[&0][(0, 0)].r(), 180);
}
