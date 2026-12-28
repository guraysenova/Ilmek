use super::*;
type Point = [f32; 3];
type Tri = [Point; 3];
#[derive(Default)]
pub(super) struct Parts {
    ids: Vec<usize>,
    boxes: Vec<[Point; 2]>,
    pub normals: Vec<Tri>,
}
impl Parts {
    pub(super) fn retained_bytes(&self) -> usize {
        self.ids.capacity() * size_of::<usize>()
            + self.boxes.capacity() * size_of::<[Point; 2]>()
            + self.normals.capacity() * size_of::<Tri>()
    }
}
fn root(parents: &mut [usize], mut i: usize) -> usize {
    while parents[i] != i {
        parents[i] = parents[parents[i]];
        i = parents[i]
    }
    i
}
fn unit(v: Point) -> Point {
    let l = v[0].hypot(v[1]).hypot(v[2]).max(1e-20);
    v.map(|x| x / l)
}
pub(super) fn analyse(tris: &[Tri], fields: &mut Fields) -> Option<Parts> {
    if tris.is_empty()
        || tris.len() > 40000
        || tris
            .iter()
            .flatten()
            .flatten()
            .any(|x| !x.is_finite() || x.abs() > 1e15)
    {
        return None;
    }
    let mut parents = (0..tris.len()).collect::<Vec<_>>();
    let mut vertices = BTreeMap::new();
    let key = |p: Point| p.map(|x| if x == 0. { 0 } else { x.to_bits() });
    let mut degenerate = 0;
    let mut area = 0f64;
    for (i, t) in tris.iter().enumerate() {
        let [x, y, z]: Point = std::array::from_fn(|j| t[1][j] - t[0][j]);
        let [a, b, c]: Point = std::array::from_fn(|j| t[2][j] - t[0][j]);
        let cross = [y * c - z * b, z * a - x * c, x * b - y * a];
        area += 0.5
            * cross
                .map(f64::from)
                .iter()
                .map(|v| v * v)
                .sum::<f64>()
                .sqrt();
        let n = unit(cross);
        if n == [0.; 3] {
            degenerate += 1
        }
        for &p in t {
            let (prev, sum) = vertices.entry(key(p)).or_insert((i, [0f32; 3]));
            for j in 0..3 {
                sum[j] += n[j]
            }
            let l = root(&mut parents, i);
            let r = root(&mut parents, *prev);
            parents[l.max(r)] = l.min(r);
        }
    }
    let mut result = Parts::default();
    let mut ids = BTreeMap::new();
    for (i, t) in tris.iter().enumerate() {
        let id = *ids.entry(root(&mut parents, i)).or_insert_with(|| {
            result.boxes.push([[f32::MAX; 3], [f32::MIN; 3]]);
            result.boxes.len() - 1
        });
        let [lo, hi] = &mut result.boxes[id];
        for p in t {
            for j in 0..3 {
                lo[j] = lo[j].min(p[j]);
                hi[j] = hi[j].max(p[j]);
            }
        }
        result.ids.push(id);
        result.normals.push(t.map(|p| unit(vertices[&key(p)].1)));
    }
    formats::field(
        fields,
        "Displayed surface area · square model units",
        &format!("{area:.6}"),
    );
    formats::field(fields, "Connected parts", &ids.len().to_string());
    if degenerate > 0 {
        formats::field(fields, "Degenerate triangles", &degenerate.to_string())
    }
    for (i, [lo, hi]) in result.boxes.iter().take(256).enumerate() {
        let span: Point = std::array::from_fn(|j| hi[j] - lo[j]);
        formats::field(
            fields,
            &format!("Part {:03} bounds", i + 1),
            &format!("{lo:?} to {hi:?} · size {span:?}"),
        );
    }
    Some(result)
}
#[derive(Default)]
pub(super) struct Controls {
    selected: usize,
    hidden: BTreeSet<usize>,
    solo: bool,
    focus: bool,
    explode: f32,
    pub smooth: bool,
    pub normals: bool,
    cut: bool,
    plane: f32,
    axis: usize,
}
impl Controls {
    pub fn controls(&mut self, ui: &mut Ui, sides: &[Asset; 2]) {
        let n = sides
            .iter()
            .filter_map(|s| s.parts.as_ref().map(|p| p.boxes.len()))
            .max()
            .unwrap_or(0);
        ui.menu_button("Geometry", |ui| {
            if n > 0 {
                ui.checkbox(&mut self.smooth, "Smooth shading");
                ui.checkbox(&mut self.normals, "Vertex normals");
                ui.weak("Connected parts by exact shared positions · numbers follow file order");
                ui.add(
                    egui::Slider::new(&mut self.selected, 0..=n - 1)
                        .custom_formatter(|v, _| format!("Part {}", v as usize + 1)),
                );
                ui.checkbox(&mut self.solo, "Solo selected part");
                ui.checkbox(&mut self.focus, "Frame selected part");
                if ui
                    .button(if self.hidden.contains(&self.selected) {
                        "Show selected"
                    } else {
                        "Hide selected"
                    })
                    .clicked()
                    && !self.hidden.remove(&self.selected)
                {
                    self.hidden.insert(self.selected);
                }
                if ui.button("Show all").clicked() {
                    self.hidden.clear();
                    self.solo = false;
                    self.focus = false
                }
                if n > 1 {
                    ui.add(egui::Slider::new(&mut self.explode, 0.0..=2.).text("Explode"));
                }
            }
            ui.checkbox(&mut self.cut, "Cross-section")
                .on_hover_text("Clips geometry without caps. Cut triangles use solid shading.");
            if self.cut {
                ui.horizontal(|ui| {
                    for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.selectable_value(&mut self.axis, i, *axis);
                    }
                });
                ui.add(egui::Slider::new(&mut self.plane, -1.0..=1.).text("Cut position"));
            }
        });
    }
    pub fn bounds(&self, parts: Option<&Parts>) -> Option<[Point; 2]> {
        if self.focus {
            parts?.boxes.get(self.selected).copied()
        } else {
            None
        }
    }
    pub fn transform(
        &self,
        parts: Option<&Parts>,
        i: usize,
        mut tri: Tri,
        center: Point,
        span: f32,
    ) -> [Option<Tri>; 2] {
        if let Some(p) = parts {
            let id = p.ids[i];
            if self.hidden.contains(&id) || self.solo && id != self.selected {
                return [None, None];
            }
            let [lo, hi] = p.boxes[id];
            for v in &mut tri {
                for j in 0..3 {
                    v[j] += self.explode * ((lo[j] + hi[j]) * 0.5 - center[j]);
                }
            }
        }
        if !self.cut {
            return [Some(tri), None];
        }
        let axis = self.axis;
        let plane = center[axis] + self.plane * span * 0.5;
        let mut out = [[0.; 3]; 4];
        let mut n = 0;
        for j in 0..3 {
            let p = tri[j];
            let q = tri[(j + 1) % 3];
            if p[axis] <= plane {
                out[n] = p;
                n += 1
            }
            if (p[axis] < plane && q[axis] > plane) || (p[axis] > plane && q[axis] < plane) {
                let t = (plane - p[axis]) / (q[axis] - p[axis]);
                out[n] = std::array::from_fn(|k| p[k] + t * (q[k] - p[k]));
                n += 1
            }
        }
        [
            (n >= 3).then_some([out[0], out[1], out[2]]),
            (n == 4).then_some([out[0], out[2], out[3]]),
        ]
    }
    pub fn clipped(&self) -> bool {
        self.cut
    }
}
#[test]
fn connected_components_and_clipping() {
    let t = [[-1., 0., 0.], [1., 0., 0.], [-1., 1., 0.]];
    let other = t.map(|p| p.map(|x| x + 10.));
    let mut fields = Fields::new();
    let p = analyse(&[t, other, t], &mut fields).unwrap();
    assert_eq!(
        fields["Displayed surface area · square model units"],
        "3.000000"
    );
    assert_eq!(p.ids, [0, 1, 0]);
    let c = Controls {
        cut: true,
        ..Default::default()
    };
    let cut = c.transform(Some(&p), 0, t, [0.; 3], 2.);
    assert!(cut[1].is_some());
    assert!(cut.into_iter().flatten().flatten().all(|v| v[0] <= 0.));
    assert_eq!(p.normals[0][0], [0., 0., 1.]);
}
