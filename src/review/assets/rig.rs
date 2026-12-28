//! Joint preview only. No engine runtime, external texture loader or constraint solver.
use super::*;
use formats::field;
use serde_json::{json, Value};
struct Bone {
    name: String,
    parent: Option<usize>,
    rest: Value,
    length: f32,
}
struct Track {
    bone: usize,
    path: &'static str,
    step: bool,
    keys: Vec<(f32, [f32; 4])>,
}
#[derive(Default)]
pub(super) struct Rig {
    bones: Vec<Bone>,
    clips: BTreeMap<String, Vec<Track>>,
    order: Vec<usize>,
    skins: BTreeMap<String, Skin>,
}
#[derive(Default)]
struct Skin {
    joints: BTreeSet<usize>,
    bind: BTreeMap<usize, [f32; 3]>,
    attachments: Vec<(usize, String, [f32; 3])>,
}

// Solve the affine inverse bind transform at the joint origin.
fn bind_origin(bytes: &[u8]) -> Option<[f32; 3]> {
    if bytes.len() != 64 {
        return None;
    }
    let m: [f64; 16] = std::array::from_fn(|i| {
        f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap()) as f64
    });
    if !m.iter().all(|x| x.is_finite()) || [m[3], m[7], m[11], m[15]] != [0., 0., 0., 1.] {
        return None;
    }
    let det = |a: usize, b: usize, c: usize| {
        m[a] * (m[b + 1] * m[c + 2] - m[b + 2] * m[c + 1])
            - m[b] * (m[a + 1] * m[c + 2] - m[a + 2] * m[c + 1])
            + m[c] * (m[a + 1] * m[b + 2] - m[a + 2] * m[b + 1])
    };
    let d = det(0, 4, 8);
    if d.abs() < 1e-15 {
        return None;
    }
    let p = [det(12, 4, 8), det(0, 12, 8), det(0, 4, 12)].map(|x| (-x / d) as f32);
    p.iter().all(|v| v.abs() <= 1e9).then_some(p)
}
fn number(v: &Value) -> f32 {
    (v.as_f64().unwrap_or_default() as f32).clamp(-1e6, 1e6)
}
fn rotation(angle: f32) -> [f32; 4] {
    let (s, c) = (angle.to_radians() * 0.5).sin_cos();
    [0., 0., s, c]
}
fn string(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 120)
        .map(str::to_owned)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn planar(v: &Value) -> Option<Rig> {
    let dragon = v["armature"].is_array();
    let root = if dragon { &v["armature"][0] } else { v };
    let bones = list(&root[if dragon { "bone" } else { "bones" }]);
    if bones.is_empty() || bones.len() > 256 {
        return None;
    }
    let mut ids = BTreeMap::new();
    for (i, b) in bones.iter().enumerate() {
        if ids.insert(string(&b["name"])?, i).is_some() {
            return None;
        }
    }
    let mut rig = Rig::default();
    let slots = list(&root["slots"])
        .iter()
        .take(512)
        .filter_map(|s| Some((string(&s["name"])?, *ids.get(s["bone"].as_str()?)?)))
        .collect::<BTreeMap<_, _>>();
    for entry in list(&root["skins"]).iter().take(32) {
        let (Some(name), Some(groups)) = (string(&entry["name"]), entry["attachments"].as_object())
        else {
            continue;
        };
        let mut skin = Skin::default();
        for (slot, attachments) in groups.iter().take(256) {
            let Some(&joint) = slots.get(slot) else {
                continue;
            };
            if let Some(map) = attachments.as_object() {
                for (label, obj) in map.iter().take(256 - skin.attachments.len()) {
                    if label.len() <= 120 {
                        skin.attachments.push((
                            joint,
                            format!("{slot} / {label}"),
                            [number(&obj["x"]), number(&obj["y"]), 0.],
                        ));
                    }
                }
            }
        }
        rig.skins.insert(name, skin);
    }
    for b in bones {
        let t = if dragon { &b["transform"] } else { b };
        let parent = if b["parent"].is_null() {
            None
        } else {
            Some(*ids.get(b["parent"].as_str()?)?)
        };
        let angle = number(&t[if dragon { "skX" } else { "rotation" }]);
        let rest =
            json!({"translation":[number(&t["x"]),number(&t["y"]),0.0],"rotation":rotation(angle)});
        rig.bones.push(Bone {
            name: string(&b["name"])?,
            parent,
            rest,
            length: number(&b["length"]),
        })
    }
    let mut left = 16384usize;
    let mut remaining = 1024usize;
    let rate = root["frameRate"]
        .as_f64()
        .or_else(|| v["frameRate"].as_f64())
        .unwrap_or(24.)
        .clamp(1., 240.) as f32;
    let mut add = |clip: &str, name: &str, item: &Value| -> Option<()> {
        remaining = remaining.checked_sub(1)?;
        let bone = *ids.get(name)?;
        let rest = &rig.bones[bone].rest;
        let base = number(&rest["rotation"][2])
            .atan2(number(&rest["rotation"][3]))
            .to_degrees()
            * 2.;
        for (source, path) in if dragon {
            [
                ("rotateFrame", "rotation"),
                ("translateFrame", "translation"),
            ]
        } else {
            [("rotate", "rotation"), ("translate", "translation")]
        } {
            let mut keys = vec![];
            let mut tick = 0.;
            for frame in list(&item[source]) {
                left = left.checked_sub(1)?;
                let at = if dragon {
                    tick / rate
                } else {
                    number(&frame["time"])
                };
                tick += frame["duration"].as_f64().unwrap_or(1.).clamp(0., 1e6) as f32;
                let value = if path == "rotation" {
                    rotation(
                        base + number(
                            &frame[if dragon {
                                "rotate"
                            } else if frame["value"].is_number() {
                                "value"
                            } else {
                                "angle"
                            }],
                        ),
                    )
                } else {
                    [
                        number(&rest["translation"][0]) + number(&frame["x"]),
                        number(&rest["translation"][1]) + number(&frame["y"]),
                        0.,
                        0.,
                    ]
                };
                keys.push((at, value))
            }
            if !keys.is_empty() {
                rig.clips.entry(clip.into()).or_default().push(Track {
                    bone,
                    path,
                    keys,
                    step: false,
                })
            }
        }
        Some(())
    };
    if dragon {
        for clip in list(&root["animation"]).iter().take(32) {
            let name = string(&clip["name"])?;
            for track in list(&clip["bone"]) {
                add(&name, track["name"].as_str()?, track)?
            }
        }
    } else {
        for (name, clip) in root["animations"]
            .as_object()
            .into_iter()
            .flatten()
            .take(32)
        {
            if name.len() > 120 {
                continue;
            }
            for (id, track) in clip["bones"].as_object().into_iter().flatten() {
                add(name, id, track)?
            }
        }
    }
    Some(rig)
}
fn gltf_rig(v: &Value, data: &[u8]) -> Option<Rig> {
    let nodes = list(&v["nodes"]);
    if nodes.is_empty() || nodes.len() > 256 {
        return None;
    }
    let mut rig = Rig::default();
    for (i, s) in list(&v["skins"]).iter().take(32).enumerate() {
        let name = string(&s["name"]).unwrap_or_else(|| format!("Skin {i}"));
        let joints = list(&s["joints"]);
        if joints.is_empty() || joints.len() > nodes.len() {
            continue;
        }
        let matrices = gltf::Access::new(v, data, &s["inverseBindMatrices"], 5);
        let mut skin = Skin::default();
        for (k, id) in joints.iter().enumerate() {
            let Some(j) = id.as_u64().filter(|&n| n < nodes.len() as u64) else {
                continue;
            };
            skin.joints.insert(j as usize);
            if let Some(origin) = matrices
                .as_ref()
                .and_then(|a| a.at(k))
                .and_then(bind_origin)
            {
                skin.bind.insert(j as usize, origin);
            }
        }
        if skin.joints.len() == joints.len() {
            rig.skins.insert(name, skin);
        }
    }
    for (i, n) in nodes.iter().enumerate() {
        let mut rest = json!({});
        for key in ["matrix", "translation", "rotation", "scale"] {
            if !n[key].is_null() {
                rest[key] = n[key].clone()
            }
        }
        scene::local(&rest)?;
        rig.bones.push(Bone {
            name: string(&n["name"]).unwrap_or_else(|| format!("Node {i}")),
            parent: None,
            rest,
            length: 0.,
        })
    }
    for (i, n) in nodes.iter().enumerate() {
        for child in list(&n["children"]) {
            let j = usize::try_from(child.as_u64()?).ok()?;
            if rig.bones.get_mut(j)?.parent.replace(i).is_some() {
                return None;
            }
        }
    }
    let mut budget = 16384usize;
    for (id, animation) in list(&v["animations"]).iter().take(32).enumerate() {
        let name = string(&animation["name"]).unwrap_or_else(|| format!("Clip {id}"));
        for c in list(&animation["channels"]).iter().take(256) {
            let (path, kind) = match c["target"]["path"].as_str()? {
                "rotation" => ("rotation", 4),
                "translation" => ("translation", 1),
                "scale" => ("scale", 1),
                _ => continue,
            };
            let bone = usize::try_from(c["target"]["node"].as_u64()?).ok()?;
            if rig.bones.get(bone)?.rest.get("matrix").is_some() {
                continue;
            }
            let s = animation["samplers"].get(usize::try_from(c["sampler"].as_u64()?).ok()?)?;
            let step = match s["interpolation"].as_str().unwrap_or("LINEAR") {
                "LINEAR" => false,
                "STEP" => true,
                _ => continue,
            };
            let times = gltf::Access::new(v, data, &s["input"], 3)?;
            let values = gltf::Access::new(v, data, &s["output"], kind)?;
            if times.count != values.count {
                return None;
            }
            budget = budget.checked_sub(times.count)?;
            let mut keys = vec![];
            for n in 0..times.count {
                let t = f32::from_le_bytes(times.at(n)?.try_into().ok()?);
                let mut val = [0.; 4];
                for (v, bytes) in val.iter_mut().zip(values.at(n)?.chunks_exact(4)) {
                    *v = f32::from_le_bytes(bytes.try_into().ok()?);
                    if !v.is_finite() || v.abs() > 1e6 {
                        return None;
                    }
                }
                keys.push((t, val));
            }
            rig.clips.entry(name.clone()).or_default().push(Track {
                bone,
                path,
                step,
                keys,
            });
        }
    }
    Some(rig)
}
pub(super) fn read(
    root: &Path,
    src: &Source,
    data: &[u8],
    ext: &str,
    f: &mut Fields,
) -> Option<Rig> {
    if ext == "bvh" {
        return bvh(std::str::from_utf8(data).ok()?, f);
    }
    let (v, bin) = if ext == "glb" {
        gltf::container(data)?
    } else {
        if data.len() > 2 * 1024 * 1024 {
            return None;
        }
        (bounded::json(data)?, &[][..])
    };
    let rig = if ext == "json" {
        if !v["armature"].is_array() && !v["skeleton"].is_object() && !v["animations"].is_object() {
            return None;
        }
        planar(&v)?
    } else {
        if list(&v["animations"]).is_empty() && list(&v["skins"]).is_empty() {
            return None;
        }
        let buffer = &v["buffers"][0];
        let external;
        let bytes = if let Some(uri) = buffer["uri"].as_str() {
            external = if uri.starts_with("data:") {
                scene::embedded(uri)?
            } else if uri.len() < 512 {
                src.related(uri)?.bytes(root, 8).ok()?
            } else {
                return None;
            };
            external.as_slice()
        } else {
            bin
        };
        gltf_rig(
            &v,
            bytes.get(..usize::try_from(buffer["byteLength"].as_u64()?).ok()?)?,
        )?
    };
    rig.validate(f)
}
impl Rig {
    fn validate(mut self, f: &mut Fields) -> Option<Self> {
        let mut seen = BTreeSet::new();
        while seen.len() < self.bones.len() {
            let n = seen.len();
            for (i, b) in self.bones.iter().enumerate() {
                if b.parent.is_none_or(|p| seen.contains(&p)) && seen.insert(i) {
                    self.order.push(i)
                }
            }
            if n == seen.len() {
                return None;
            }
        }
        for (i, b) in self.bones.iter().enumerate() {
            field(
                f,
                &format!("Joint {i:03} · {}", b.name),
                &format!("Parent {:?} · {} · length {}", b.parent, b.rest, b.length),
            );
        }
        for (name, tracks) in &self.clips {
            for tr in tracks {
                if tr.keys.iter().any(|k| !(0.0..=86400.).contains(&k.0))
                    || tr.keys.windows(2).any(|p| p[0].0 > p[1].0)
                {
                    return None;
                }
                field(
                    f,
                    &format!("Animation · {name} · {} · {}", tr.bone, tr.path),
                    &format!("{} keys · {} s", tr.keys.len(), tr.keys.last()?.0),
                )
            }
        }
        Some(self)
    }
    fn pose(&self, clip: Option<&str>, time: f32) -> Option<Vec<scene::Mat>> {
        let mut locals = self
            .bones
            .iter()
            .map(|b| b.rest.clone())
            .collect::<Vec<_>>();
        if let Some(tracks) = clip.and_then(|n| self.clips.get(n)) {
            for tr in tracks {
                let v = tr.sample(time);
                locals[tr.bone][tr.path] = if tr.path == "rotation" {
                    json!(v)
                } else {
                    json!(&v[..3])
                };
            }
        }
        let mut world = vec![[[0.; 4]; 4]; locals.len()];
        for &i in &self.order {
            let m = scene::local(&locals[i])?;
            world[i] = if let Some(p) = self.bones[i].parent {
                scene::mul(&world[p], &m)
            } else {
                m
            };
            if world[i]
                .iter()
                .flatten()
                .any(|n| !n.is_finite() || n.abs() > 1e10)
            {
                return None;
            }
        }
        Some(world)
    }
}
impl Track {
    fn sample(&self, t: f32) -> [f32; 4] {
        let n = self.keys.partition_point(|k| k.0 <= t);
        if n == 0 {
            return self.keys[0].1;
        }
        let (a, x) = self.keys[n - 1];
        if n == self.keys.len() || self.step {
            return x;
        }
        let (b, mut y) = self.keys[n];
        let w = (t - a) / (b - a);
        let rot = self.path == "rotation";
        if rot && (0..4).map(|i| x[i] * y[i]).sum::<f32>() < 0. {
            y = y.map(|n| -n)
        }
        let v: [f32; 4] = std::array::from_fn(|i| x[i] * (1. - w) + y[i] * w);
        if rot {
            let len = v.iter().map(|n| n * n).sum::<f32>().sqrt().max(1e-10);
            v.map(|n| n / len)
        } else {
            v
        }
    }
}

#[derive(Default)]
pub(super) struct View {
    skin: Option<String>,
    bind: bool,
    hidden: BTreeSet<String>,
    clip: Option<String>,
    time: f32,
    last: f64,
    playing: bool,
    speed: usize,
    once: bool,
    yaw: f32,
}
impl View {
    pub(super) fn draw(&mut self, ui: &mut Ui, tools: &mut Ui, sides: &[Asset; 2]) {
        let rigs = sides.each_ref().map(|s| s.rig.as_deref());
        if rigs.iter().all(Option::is_none) {
            return;
        }
        ui.collapsing("Joint motion", |ui| {
            ui.weak(
                "Joint transforms and attachment anchors only · no mesh deformation or constraints",
            );
            chrome::heading(tools, "Joint motion");
            {
                let ui = &mut *tools;
                let skins = rigs
                    .iter()
                    .flatten()
                    .flat_map(|r| r.skins.keys())
                    .collect::<BTreeSet<_>>();
                if !skins.is_empty() {
                    let prev = self.skin.clone();
                    chrome::combo(ui, "joint skins")
                        .selected_text(self.skin.as_deref().unwrap_or("All joints"))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.skin, None, "All joints");
                            for s in skins {
                                ui.selectable_value(&mut self.skin, Some(s.clone()), s);
                            }
                        });
                    if self.skin != prev {
                        self.bind = false;
                        self.hidden.clear();
                    }
                    let selected = rigs
                        .iter()
                        .flatten()
                        .filter_map(|r| r.skins.get(self.skin.as_ref()?))
                        .collect::<Vec<_>>();
                    if selected
                        .iter()
                        .any(|s| !s.bind.is_empty() && s.bind.len() == s.joints.len())
                    {
                        ui.checkbox(&mut self.bind, "Bind pose");
                    }
                    let markers = selected
                        .iter()
                        .flat_map(|s| s.attachments.iter().map(|a| &a.1))
                        .collect::<BTreeSet<_>>();
                    if !markers.is_empty() {
                        ui.collapsing("Attachment anchors", |ui| {
                            ScrollArea::vertical().max_height(130.).show(ui, |ui| {
                                for name in markers {
                                    let mut visible = !self.hidden.contains(name);
                                    if ui.checkbox(&mut visible, name).changed() {
                                        if visible {
                                            self.hidden.remove(name);
                                        } else {
                                            self.hidden.insert(name.clone());
                                        }
                                    }
                                }
                            });
                        });
                    }
                }
                if self.bind {
                    self.playing = false;
                    self.clip = None;
                }
                ui.add_enabled_ui(!self.bind, |ui| {
                    let names = rigs
                        .iter()
                        .flatten()
                        .flat_map(|r| r.clips.keys())
                        .collect::<BTreeSet<_>>();
                    let old = self.clip.clone();
                    chrome::combo(ui, "joint clips")
                        .selected_text(self.clip.as_deref().unwrap_or("Rest pose"))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.clip, None, "Rest pose");
                            for name in names {
                                ui.selectable_value(
                                    &mut self.clip,
                                    Some(name.clone()),
                                    name.as_str(),
                                );
                            }
                        });
                    if old != self.clip {
                        self.time = 0.;
                        self.playing = false
                    }
                    let now = ui.input(|i| i.time);
                    let duration = rigs
                        .iter()
                        .flatten()
                        .filter_map(|r| r.clips.get(self.clip.as_ref()?))
                        .flatten()
                        .filter_map(|tr| tr.keys.last().map(|v| v.0))
                        .fold(0., f32::max);
                    if duration > 0. {
                        let speed = [1., 0.5, 0.25, 2.][self.speed];
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button(if self.playing { "Pause" } else { "Play" })
                                .clicked()
                            {
                                if self.time >= duration {
                                    self.time = 0.
                                }
                                self.playing = !self.playing;
                                self.last = now;
                            }
                            for (name, d) in [("−1 frame", -1.), ("+1 frame", 1.)] {
                                if ui.button(name).on_hover_text("Step 1/30 second").clicked() {
                                    self.playing = false;
                                    self.time = (self.time + d / 30.).clamp(0., duration);
                                }
                            }
                            if ui.button(format!("{speed}×")).clicked() {
                                self.speed = (self.speed + 1) % 4;
                            }
                            ui.checkbox(&mut self.once, "Once");
                            ui.add(egui::Slider::new(&mut self.time, 0.0..=duration).suffix(" s"))
                                .named("Joint animation position in seconds");
                        });
                        if self.playing {
                            self.time += (now - self.last).clamp(0., 0.1) as f32 * speed;
                            if self.time >= duration {
                                if self.once {
                                    self.playing = false;
                                    self.time = duration
                                } else {
                                    self.time %= duration
                                }
                            }
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(16));
                        }
                    }
                    self.last = now;
                });
                ui.add(egui::Slider::new(&mut self.yaw, -180.0..=180.).text("Orbit °"));
            }
            let (sn, cs) = self.yaw.to_radians().sin_cos();
            let project = |[x, y, z]: [f32; 3]| egui::vec2(x * cs + z * sn, -y);
            let mut bounds = egui::Rect::NOTHING;
            let lines = rigs.map(|rig| {
                let mut lines = vec![];
                if let Some(r) = rig {
                    if self.clip.as_ref().is_some_and(|n| !r.clips.contains_key(n)) {
                        return lines;
                    }
                    if let Some(world) = r.pose(self.clip.as_deref(), self.time) {
                        let skin = self.skin.as_ref().and_then(|s| r.skins.get(s));
                        if self.skin.is_some() && skin.is_none() {
                            return lines;
                        }
                        if let Some(s) = skin {
                            if self.bind {
                                if s.bind.len() != s.joints.len() {
                                    return lines;
                                }
                                for (&j, &pos) in &s.bind {
                                    let a = project(pos);
                                    let tip = r.bones[j]
                                        .parent
                                        .and_then(|p| s.bind.get(&p))
                                        .copied()
                                        .map(project)
                                        .unwrap_or(a);
                                    bounds.extend_with(a.to_pos2());
                                    lines.push((a, tip, &r.bones[j].name, false));
                                }
                                return lines;
                            }
                            for (joint, label, offset) in &s.attachments {
                                if self.hidden.contains(label) {
                                    continue;
                                }
                                let a = project(scene::apply(&world[*joint], *offset));
                                bounds.extend_with(a.to_pos2());
                                lines.push((
                                    a,
                                    project(scene::apply(&world[*joint], [0.; 3])),
                                    label,
                                    true,
                                ));
                            }
                        }
                        for (j, b) in r.bones.iter().enumerate() {
                            if skin.is_some_and(|s| !s.joints.is_empty() && !s.joints.contains(&j))
                            {
                                continue;
                            }
                            let a = project(scene::apply(&world[j], [0.; 3]));
                            let tip = if b.length > 0. {
                                project(scene::apply(&world[j], [b.length, 0., 0.]))
                            } else if let Some(p) = b.parent {
                                project(scene::apply(&world[p], [0.; 3]))
                            } else {
                                a
                            };
                            bounds.extend_with(a.to_pos2());
                            bounds.extend_with(tip.to_pos2());
                            lines.push((a, tip, &b.name, false))
                        }
                    }
                }
                lines
            });
            comparison(ui, only_present(rigs.map(|r| r.is_some())), |col, i| {
                col.strong(["Before", "After"][i]);
                if lines[i].is_empty() {
                    col.weak("Unavailable skin, clip or pose");
                    return;
                }
                let (r, response) = col.allocate_exact_size(
                    egui::vec2(col.available_width(), 220.),
                    egui::Sense::hover(),
                );
                let scale = 0.87
                    * (r.width() / bounds.width().max(0.01))
                        .min(r.height() / bounds.height().max(0.01));
                let screen = |p: egui::Vec2| r.center() + (p - bounds.center().to_vec2()) * scale;
                let painter = col.painter_at(r);
                for &(a, b, name, marker) in &lines[i] {
                    let p = screen(a);
                    painter.line_segment([p, screen(b)], (2., interface::accent(col)));
                    if marker {
                        painter.circle_stroke(p, 6., (2., col.visuals().text_color()));
                    } else {
                        painter.circle_filled(p, 3., col.visuals().text_color());
                    }
                    if response.hover_pos().is_some_and(|h| h.distance(p) < 6.) {
                        response.clone().on_hover_text(name.as_str());
                    }
                }
            });
        });
    }
}
#[test]
fn planar_channels_and_cycles() {
    let mut f = Fields::new();
    let doc = json!({"bones":[{"name":"root"},{"name":"tip","parent":"root","x":2}],"animations":{"wave":{"bones":{"root":{"rotate":[{"angle":0},{"time":1,"angle":90}]}}}}});
    let rig = planar(&doc).unwrap().validate(&mut f).unwrap();
    let m = rig.pose(Some("wave"), 1.).unwrap();
    assert!((m[1][3][1] - 2.).abs() < 0.0001);
    let bad = json!({"bones":[{"name":"x","parent":"x"}]});
    assert!(planar(&bad).unwrap().validate(&mut f).is_none());
    let dragon = json!({"frameRate":24,"armature":[{"bone":[{"name":"b"}],"animation":[{"name":"move","bone":[{"name":"b","translateFrame":[{"duration":24,"x":0},{"x":6}]}]}]}]});
    let r = planar(&dragon).unwrap().validate(&mut f).unwrap();
    assert_eq!(r.pose(Some("move"), 0.5).unwrap()[0][3][0], 3.);
}
#[test]
fn gltf_keyframe_offsets() {
    let d = json!({"nodes":[{}],"animations":[{"channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}],"samplers":[{"input":0,"output":1}]}],"bufferViews":[{"buffer":0,"byteLength":32}],"accessors":[{"bufferView":0,"componentType":5126,"type":"SCALAR","count":2},{"bufferView":0,"byteOffset":8,"componentType":5126,"type":"VEC3","count":2}]});
    let bytes = [0f32, 1., 0., 0., 0., 4., 0., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let r = gltf_rig(&d, &bytes)
        .unwrap()
        .validate(&mut Fields::new())
        .unwrap();
    assert_eq!(r.pose(Some("Clip 0"), 0.5).unwrap()[0][3][0], 2.);
    assert!(gltf_rig(&d, &bytes[..31]).is_none());
}

#[test]
fn skin_anchor_and_bind_origins() {
    let rig=planar(&json!({"bones":[{"name":"arm"}],"slots":[{"name":"hand","bone":"arm"}],"skins":[{"name":"summer","attachments":{"hand":{"glove":{"x":3}}}}]})).unwrap();
    assert_eq!(
        rig.skins["summer"].attachments[0],
        (0, "hand / glove".into(), [3., 0., 0.])
    );
    let bytes = [
        2f32, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 4., -1., 0., 1.,
    ]
    .map(f32::to_le_bytes)
    .concat();
    assert_eq!(bind_origin(&bytes), Some([-2., 1., 0.]));
    assert!(bind_origin(&[0; 64]).is_none());
}

fn bvh(text: &str, f: &mut Fields) -> Option<Rig> {
    if text.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut words = text.split_whitespace();
    let scalar = |s: &str| s.parse::<f32>().ok().filter(|n| n.abs() <= 1e6);
    if words.next()? != "HIERARCHY" {
        return None;
    }
    let mut rig = Rig::default();
    let mut parents = vec![];
    let mut channels = vec![];
    let mut offsets = vec![];
    loop {
        let token = words.next()?;
        if token == "}" {
            parents.pop()?;
            continue;
        }
        if token == "MOTION" && parents.is_empty() && !channels.is_empty() {
            break;
        }
        if channels.len() >= 128 || parents.len() > 64 {
            return None;
        }
        let end = token == "End";
        let name = words.next()?;
        if name.len() > 96
            || !matches!(token, "ROOT" | "JOINT" | "End")
            || (token == "ROOT") != parents.is_empty()
            || words.next()? != "{"
            || words.next()? != "OFFSET"
        {
            return None;
        }
        let offset = [
            scalar(words.next()?)?,
            scalar(words.next()?)?,
            scalar(words.next()?)?,
        ];
        let mut order = vec![];
        if !end {
            if words.next()? != "CHANNELS" {
                return None;
            }
            let n = words.next()?.parse::<usize>().ok()?;
            if n > 6 {
                return None;
            }
            for _ in 0..n {
                let key = words.next()?;
                let axis = [
                    "Xposition",
                    "Yposition",
                    "Zposition",
                    "Xrotation",
                    "Yrotation",
                    "Zrotation",
                ]
                .iter()
                .position(|&s| s == key)?;
                if order.contains(&axis) {
                    return None;
                }
                order.push(axis);
            }
        }
        let bone = Bone {
            name: if end {
                format!("End {}", channels.len())
            } else {
                name.into()
            },
            parent: parents.last().copied(),
            rest: json!({"translation":offset}),
            length: 0.,
        };
        parents.push(channels.len());
        rig.bones.push(bone);
        offsets.push(offset);
        channels.push(order);
    }
    if words.next()? != "Frames:" {
        return None;
    }
    let count = words.next()?.parse::<usize>().ok()?;
    if count == 0
        || count.checked_mul(channels.len())? > 32768
        || words.next()? != "Frame"
        || words.next()? != "Time:"
    {
        return None;
    }
    let dt = scalar(words.next()?)?;
    if !(0.0001..=60.).contains(&dt) {
        return None;
    }
    let mut tracks = vec![];
    for bone in 0..channels.len() {
        for path in ["translation", "rotation"] {
            tracks.push(Track {
                bone,
                path,
                step: false,
                keys: Vec::with_capacity(count),
            });
        }
    }
    for i in 0..count {
        let t = i as f32 * dt;
        for (j, order) in channels.iter().enumerate() {
            let [x, y, z] = offsets[j];
            let mut p = [x, y, z, 0.];
            let mut q = [0., 0., 0., 1.];
            for &axis in order {
                let v = scalar(words.next()?)?;
                if axis < 3 {
                    p[axis] += v;
                    continue;
                }
                let (s, c) = (v.to_radians() * 0.5).sin_cos();
                let [x, y, z, w] = q;
                let delta = match axis {
                    3 => [w, z, -y, -x],
                    4 => [-z, w, x, -y],
                    _ => [y, -x, w, -z],
                };
                q = std::array::from_fn(|k| q[k] * c + delta[k] * s);
            }
            tracks[j * 2].keys.push((t, p));
            tracks[j * 2 + 1].keys.push((t, q));
        }
    }
    if words.next().is_some() {
        return None;
    }
    rig.clips.insert("Motion".into(), tracks);
    field(f, "Motion capture frames", &count.to_string());
    field(f, "Frame time", &format!("{dt} s"));
    rig.validate(f)
}
#[test]
fn motion_capture_rotates_end_sites() {
    let text="HIERARCHY ROOT Root { OFFSET 0 0 0 CHANNELS 1 Zrotation End Site { OFFSET 2 0 0 } } MOTION Frames: 2 Frame Time: 0.5 0 90";
    let rig = bvh(text, &mut Fields::new()).unwrap();
    let pose = rig.pose(Some("Motion"), 0.5).unwrap();
    assert!((pose[1][3][1] - 2.).abs() < 0.001);
    assert!(bvh(
        &text.replace("Frames: 2", "Frames: 999999"),
        &mut Fields::new()
    )
    .is_none());
}
