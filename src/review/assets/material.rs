use super::*;
use std::f32::consts::{PI, TAU};
#[derive(Clone)]
pub(super) struct Library {
    mapping: uv::Mapping,
    colors: Vec<Color32>,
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
        } else if tag == "map_Kd" && textures < 4 && !value.starts_with('-') {
            textures += 1;
            if library
                .mapping
                .texture(root, src, value, &name, fields)
                .is_none()
            {
                formats::field(
                    fields,
                    &format!("Texture · {name}"),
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
        if shape == 0 {
            return plot::Plot::Palette(self.colors.clone());
        }
        let Some(id) = self.mapping.names.iter().position(|s| s == name) else {
            return plot::Plot::None;
        };
        let mut m = self.mapping.clone();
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
                            _ => [x, y, 0.],
                        }
                    });
                    add(
                        points,
                        st.map(|[u, v]| egui::pos2(u * repeat as f32, (1. - v) * repeat as f32)),
                    );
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
                    m.coords.push(Some(
                        tri.map(|[x, _, z]| egui::pos2(0.5 + x * 0.5, 0.5 + z * 0.5)),
                    ));
                    m.materials.push(id);
                    tris.push(tri);
                }
            }
        }
        let colors = vec![Some(self.colors[id]); tris.len()];
        plot::Plot::Mapped(tris, colors, m)
    }
}
#[derive(Default)]
pub(super) struct View {
    selected: Option<String>,
    shape: usize,
    repeat: usize,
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
        let old = (self.selected.clone(), self.shape, self.repeat);
        let name = self.selected.get_or_insert_with(|| (*first).clone());
        self.repeat = self.repeat.max(1);
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("material name")
                .selected_text(name.as_str())
                .show_ui(ui, |ui| {
                    for n in names {
                        ui.selectable_value(name, n.clone(), n);
                    }
                });
            let shapes = ["Swatches", "Sphere", "Cube", "Plane", "Cylinder", "Torus"];
            egui::ComboBox::from_id_salt("material mesh")
                .selected_text(shapes[self.shape])
                .show_ui(ui, |ui| {
                    for (i, n) in shapes.iter().enumerate() {
                        ui.selectable_value(&mut self.shape, i, *n);
                    }
                });
            if self.shape != 0 {
                ui.add(egui::Slider::new(&mut self.repeat, 1..=8).text("UV scale"));
            }
        });
        if old == (Some(name.clone()), self.shape, self.repeat) {
            return false;
        }
        for asset in sides {
            if let Some(lib) = &asset.material {
                asset.plot = lib.surface(name, self.shape, self.repeat)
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
