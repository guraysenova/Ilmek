use super::*;
use image::{AnimationDecoder, ImageDecoder};
use plot::Plot;
use std::io::Cursor;
use std::sync::Arc;
#[derive(Clone)]
pub(super) struct Frame {
    pub(super) pixels: Arc<egui::ColorImage>,
    pub(super) ms: f64,
}
fn frame_limits(w: u32, h: u32) -> Option<image::Limits> {
    let required = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w.max(h) > 2048 || w.min(h) == 0 || required > settings::current().frame_limit() {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(settings::current().raster_limit().min(48 * 1024 * 1024));
    Some(limits)
}
#[test]
fn reject_excessive_frames_before_allocating() {
    assert!(frame_limits(48, 64).is_some());
    assert!(frame_limits(0, 32).is_none());
    assert!(frame_limits(1, 2049).is_none());
    assert!(frame_limits(u32::MAX, u32::MAX).is_none());
}
fn frames<'a>(decoder: impl AnimationDecoder<'a> + ImageDecoder + 'a) -> Option<image::Frames<'a>> {
    let mut decoder = decoder;
    let (w, h) = decoder.dimensions();
    decoder.set_limits(frame_limits(w, h)?).ok()?;
    Some(decoder.into_frames())
}
pub(super) fn decode(bytes: &[u8], fields: &mut Fields) -> Option<Plot> {
    let cursor = Cursor::new(bytes);
    let frames = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Gif => frames(image::codecs::gif::GifDecoder::new(cursor).ok()?)?,
        image::ImageFormat::Png => {
            let mut png = image::codecs::png::PngDecoder::new(cursor).ok()?;
            if !png.is_apng().ok()? {
                return None;
            }
            let (w, h) = png.dimensions();
            png.set_limits(frame_limits(w, h)?).ok()?;
            png.apng().ok()?.into_frames()
        }
        image::ImageFormat::WebP => {
            let webp = image::codecs::webp::WebPDecoder::new(cursor).ok()?;
            if !webp.has_animation() {
                return None;
            }
            frames(webp)?
        }
        _ => return None,
    };
    let mut result = vec![];
    let mut budget = settings::current().frame_limit();
    for frame in frames {
        let f = frame.ok()?;
        let (n, d) = f.delay().numer_denom_ms();
        let ms = n as f64 / d as f64;
        let buf = f.into_buffer();
        if buf.len() > budget || result.len() >= 240 {
            fields.insert(
                "Animation limit".into(),
                "Decoded frame memory limit or 240 frames reached".into(),
            );
            break;
        }
        budget -= buf.len();
        let pixels = Arc::new(egui::ColorImage::from_rgba_unmultiplied(
            [buf.width() as usize, buf.height() as usize],
            &buf,
        ));
        fields.insert(
            format!("Frame {:03}", result.len() + 1),
            format!("{ms:.2} ms · {:x}", Sha256::digest(buf.as_raw())),
        );
        result.push(Frame { pixels, ms });
    }
    (!result.is_empty()).then_some(Plot::Animation(result))
}
#[derive(Default)]
pub(super) struct Playback {
    initialized: bool,
    playing: bool,
    sheets: sprites::Sheets,
    strip: BTreeMap<(usize, usize), egui::TextureHandle>,
    revisions: bool,
    by_index: bool,
    shift_ms: f64,
    region: Option<(f64, f64)>,
    mode: usize,
    amount: Option<f32>,
    actual: bool,
    diff_key: Option<(usize, usize, usize)>,
    diff: HistoryLoad<(egui::ColorImage, String)>,
    diff_uploaded: bool,
    diff_texture: Option<egui::TextureHandle>,
    onion: bool,
    ping: bool,
    reverse: bool,
    checkers: bool,
    integer: bool,
    tag: String,
    captions: events::Captions,
    solo: Option<u32>,
    visibility: BTreeMap<u32, bool>,
    tile: usize,
    map_layer: Option<String>,
    isolated: HistoryLoad<[Vec<Frame>; 2]>,
    ghosts: [Option<(usize, egui::TextureHandle)>; 2],
    zoom: f32,
    pan: egui::Vec2,
    grid: bool,
    time: f64,
    last: f64,
    speed: usize,
    once: bool,
    textures: [Option<(usize, egui::TextureHandle)>; 2],
}
fn timecode(ms: f64) -> String {
    let n = ms.round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        n / 3600000,
        n / 60000 % 60,
        n / 1000 % 60,
        n % 1000
    )
}
#[test]
fn elapsed_time() {
    assert_eq!(timecode(3661123.), "01:01:01.123");
}
fn duration(frame: &Frame) -> f64 {
    frame.ms.max(10.)
}
fn index(frames: &[Frame], mut time: f64) -> usize {
    for (i, f) in frames.iter().enumerate() {
        time -= duration(f);
        if time < 0. {
            return i;
        }
    }
    frames.len().saturating_sub(1)
}
// Wake near the next visible frame boundary. The scrubber and captions still
// advance during long holds. In reverse, the exact boundary belongs to the later frame.
fn repaint_ms(clip: &[Frame], time: f64, reverse: bool, speed: f64) -> f64 {
    let mut boundary = 0.;
    for f in clip {
        let end = boundary + duration(f);
        if time < end {
            let wait = if reverse { time - boundary } else { end - time };
            return (wait / speed).clamp(8., 100.);
        }
        boundary = end;
    }
    100.
}
impl Playback {
    pub(super) fn suspend(&mut self) {
        self.playing = false;
        self.textures = Default::default();
        self.ghosts = Default::default();
        self.diff_key = None;
        self.diff_texture = None;
        self.diff = Default::default();
        self.strip.clear();
    }
    #[cfg(test)]
    pub(super) fn state(&self) -> (bool, f64) {
        (self.playing, self.time)
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        tools: &mut Ui,
        sides: &[Asset; 2],
        height: f32,
        root: &Path,
        sources: &[Source; 2],
    ) -> f32 {
        if sides.iter().any(|s| {
            s.fields
                .get("Codec")
                .is_some_and(|v| v == "VP8 keyframes only")
        }) {
            ui.weak("VP8 keyframes only. Each picture stays visible until the next keyframe.");
        }
        if sides.iter().any(|s| {
            s.fields
                .get("Codec")
                .is_some_and(|v| v == "MPEG-2 intra pictures only")
        }) {
            ui.weak("MPEG-2 intra pictures only. Timing is approximate between pictures.");
        }
        let reference = sides.iter().rev().find(|s| {
            matches!(s.plot, Plot::Animation(_))
                && s.fields
                    .keys()
                    .any(|k| k.starts_with("Layer ") && k[6..].parse::<u32>().is_ok())
        });
        if let Some(asset) = reference {
            tools.horizontal_wrapped(|ui| {
                let old = self.solo;
                chrome::combo(ui, "ase_layer")
                    .selected_text(
                        self.solo
                            .map_or("Composite".into(), |i| format!("Layer {i}")),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.solo, None, "Composite");
                        for (name, label) in &asset.fields {
                            if let Some(i) = name
                                .strip_prefix("Layer ")
                                .and_then(|s| s.parse::<u32>().ok())
                            {
                                ui.selectable_value(
                                    &mut self.solo,
                                    Some(i),
                                    format!("{i} · {label}"),
                                );
                            }
                        }
                    });
                let mut changed=false;
                if asset.bytes.get(4..6)==Some(&[0xe0,0xa5]) && self.solo.is_none(){
                    ui.menu_button("Layer visibility",|ui|{
                        if ui.button("Restore saved visibility").clicked(){self.visibility.clear();changed=true;}
                        ScrollArea::vertical().max_height(240.).show(ui,|ui|{
                            for (name,label) in &asset.fields {
                                let Some(id)=name.strip_prefix("Layer ").and_then(|v|v.parse::<u32>().ok()) else{continue};
                                let saved=label.rsplit(" · ").nth(2)==Some("Visible");
                                let mut on=self.visibility.get(&id).copied().unwrap_or(saved);
                                if ui.checkbox(&mut on,format!("{id} · {label}")).changed(){
                                    self.visibility.insert(id,on);
                                    changed=true;
                                }
                            }
                        });
                    }).response.on_hover_text("Overrides use matching layer numbers on both sides. Restore to use each file's saved settings.");
                }
                if self.solo != old || changed {
                    self.diff_key = None;
                    self.isolated = Default::default();
                    self.textures = Default::default();
                    self.ghosts = Default::default();
                    self.strip.clear();
                }
                if asset.fields.keys().any(|k| k.starts_with("Tag · ")) {
                    let old = self.tag.clone();
                    chrome::combo(ui, "ase_tag")
                        .selected_text(if self.tag.is_empty() {
                            "All frames"
                        } else {
                            &self.tag
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.tag, String::new(), "All frames");
                            for key in asset.fields.keys().filter(|k| k.starts_with("Tag · ")) {
                                ui.selectable_value(&mut self.tag, key.clone(), key);
                            }
                        });
                    if old != self.tag {
                        let direction = asset
                            .fields
                            .get(&self.tag)
                            .map(String::as_str)
                            .unwrap_or("");
                        self.reverse = direction.contains("Reverse");
                        self.ping = direction.contains("Ping");
                        self.time = if self.reverse { f64::MAX } else { 0. };
                    }
                }
            });
        }
        let (reset, sliced) = self.sheets.controls(tools, sides, root, sources);
        if reset {
            self.initialized = false;
            self.strip.clear();
            self.diff_key = None;
            self.diff = Default::default();
            self.diff_texture = None;
            self.textures = Default::default();
            self.ghosts = Default::default();
            self.time = 0.;
            self.playing = false;
        }
        let isolated = if self.solo.is_some() || !self.visibility.is_empty() {
            let solo = self.solo;
            let visibility = self.visibility.clone();
            let data = sides.each_ref().map(|s| s.bytes.clone());
            let Some(v) = self.isolated.request(ui, false, move |cancelled| {
                Ok(data.map(|bytes| {
                    match solo {
                        Some(id) if bytes.starts_with(b"PK") => artwork::isolate(&bytes, id),
                        Some(id) if bytes.starts_with(b"gimp xcf ") => {
                            xcf::render(&bytes, &mut Fields::new(), Some(id))
                        }
                        Some(id) => ase::isolate(&bytes, id),
                        None => ase::visible(&bytes, &visibility, cancelled),
                    }
                    .unwrap_or_default()
                }))
            }) else {
                return 40.;
            };
            Some(v)
        } else {
            None
        };
        let base = sides.each_ref().map(|s| match &s.plot {
            Plot::Animation(v) => v.as_slice(),
            _ => &[],
        });
        let full = if let Some(layers) = isolated.as_deref().or(sliced) {
            layers.each_ref().map(|v| v.as_slice())
        } else {
            base
        };
        let tile_map =
            sides.iter().any(|s| s.fields.contains_key("Tile ID map")) && sliced.is_none();
        if tile_map {
            let old = self.tile;
            chrome::combo(tools, "tile layer")
                .selected_text(format!("Tile layer {}", self.tile + 1))
                .show_ui(tools, |ui| {
                    for i in 0..full[0].len().max(full[1].len()) {
                        let label = sides
                            .iter()
                            .rev()
                            .find_map(|s| s.fields.get(&format!("Tile layer {i:03}")))
                            .map_or("Layer", String::as_str);
                        ui.selectable_value(&mut self.tile, i, label);
                    }
                });
            if old != self.tile {
                self.textures = Default::default();
                self.diff_key = None;
                self.ghosts = Default::default();
            }
        }
        let mut map_index = [Some(0); 2];
        let map = sliced.is_none() && sides.iter().any(|s| s.fields.contains_key("Map layer 000"));
        if map {
            let labels = sides
                .iter()
                .flat_map(|s| {
                    s.fields
                        .iter()
                        .filter(|(k, _)| k.starts_with("Map layer ") && *k != "Map layer 000")
                        .map(|(_, v)| v)
                })
                .collect::<BTreeSet<_>>();
            let old = self.map_layer.clone();
            chrome::combo(tools, "geo layer")
                .selected_text(self.map_layer.as_deref().unwrap_or("All features"))
                .show_ui(tools, |ui| {
                    ui.selectable_value(&mut self.map_layer, None, "All features");
                    for name in labels {
                        ui.selectable_value(&mut self.map_layer, Some(name.clone()), name);
                    }
                });
            if old != self.map_layer {
                self.textures = Default::default();
                self.diff_key = None;
                self.diff_texture = None;
                self.diff = Default::default();
                self.ghosts = Default::default();
            }
            if let Some(label) = &self.map_layer {
                map_index = sides.each_ref().map(|s| {
                    s.fields.iter().find_map(|(k, v)| {
                        if v != label || k == "Map layer 000" {
                            return None;
                        }
                        k.strip_prefix("Map layer ")?.parse().ok()
                    })
                });
            }
        }
        let ranges: [std::ops::Range<usize>; 2] = std::array::from_fn(|i| {
            if map {
                return map_index[i]
                    .filter(|&n| n < full[i].len())
                    .map_or(0..0, |n| n..n + 1);
            }
            if tile_map {
                return if self.tile < full[i].len() {
                    self.tile..self.tile + 1
                } else {
                    0..0
                };
            }
            if self.tag.is_empty() {
                0..full[i].len()
            } else {
                sides[i]
                    .fields
                    .get(&self.tag)
                    .and_then(|v| tag_range(v, full[i].len()))
                    .unwrap_or(0..0)
            }
        });
        let clips = [&full[0][ranges[0].clone()], &full[1][ranges[1].clone()]];
        let total = clips
            .iter()
            .map(|clip| clip.iter().map(duration).sum::<f64>())
            .fold(0., f64::max);
        if total <= 0. {
            if self.solo.is_some() || !self.tag.is_empty() {
                ui.weak("Layer or tag unavailable on both sides");
                return 52.;
            }
            return 0.;
        }
        self.time = self.time.min(total);
        let now = ui.input(|i| i.time);
        let animated = clips.iter().any(|frames| frames.len() > 1);
        if !self.initialized {
            self.initialized = true;
            let prefs = options(ui.ctx());
            self.once = prefs.once;
            self.integer = defaults(ui.ctx()).0;
            self.grid = defaults(ui.ctx()).3;
            self.by_index = prefs.by_index;
            let video = sides
                .iter()
                .any(|s| s.fields.contains_key("Video dimensions"));
            self.playing = animated
                && !reduced_motion(ui.ctx())
                && if video {
                    prefs.video_play
                } else {
                    prefs.autoplay
                };
            self.last = now;
        }
        if animated {
            tools.horizontal_wrapped(|ui| {
                if sides
                    .iter()
                    .any(|a| a.fields.contains_key("Video dimensions"))
                {
                    let fullscreen = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
                    if ui
                        .button(if fullscreen {
                            "Exit fullscreen"
                        } else {
                            "Fullscreen"
                        })
                        .on_hover_text("Toggle fullscreen for the application window")
                        .clicked()
                    {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                    }
                }
                if ui.button("Start loop here").clicked() && self.time < total {
                    self.region = Some((self.time, total));
                }
                if ui.button("End loop here").clicked() && self.time > 0. {
                    let from = self.region.map_or(0., |r| r.0);
                    if from < self.time {
                        self.region = Some((from, self.time))
                    }
                }
                if let Some((a, b)) = self.region {
                    ui.weak(format!("{} – {}", timecode(a), timecode(b)));
                    if ui.button("Clear loop").clicked() {
                        self.region = None
                    }
                }
            });
        }
        let (lo, hi) = self
            .region
            .filter(|(a, b)| a < b && *b <= total)
            .unwrap_or((0., total));
        let speed = [1., 0.5, 2., 0.25][self.speed];
        if self.playing
            && animated
            && !(self.mode >= 3 && self.diff_key.is_some() && !self.diff_uploaded)
        {
            self.time = self.time.clamp(lo, hi);
            self.time +=
                (now - self.last).min(0.25) * 1000. * speed * if self.reverse { -1. } else { 1. };
            if (self.reverse && self.time <= lo) || (!self.reverse && self.time >= hi) {
                self.time = self.time.clamp(lo, hi);
                if self.once {
                    self.playing = false
                } else if self.ping {
                    self.reverse = !self.reverse
                } else {
                    self.time = if self.reverse { hi } else { lo };
                }
            }
            if self.playing {
                let edge = if self.reverse {
                    self.time - lo
                } else {
                    hi - self.time
                };
                let mut delay = (edge / speed).clamp(8., 100.);
                for (i, clip) in clips.iter().enumerate() {
                    let offset = if i == 1 && !self.by_index {
                        self.shift_ms
                    } else {
                        0.
                    };
                    if clip.len() > 1 {
                        delay =
                            delay.min(repaint_ms(clip, self.time + offset, self.reverse, speed));
                    }
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(delay / 1000.));
            }
        }
        self.last = now;
        if animated {
            chrome::heading(tools, "Playback");
            chrome::bar(tools, |ui| {
                if ui
                    .button(if self.playing { "Pause" } else { "Play" })
                    .on_hover_text("Space to play or pause")
                    .clicked()
                    || shortcut(ui, egui::Key::Space)
                {
                    if !self.playing && self.once {
                        if self.reverse && self.time == 0. {
                            self.time = total
                        } else if !self.reverse && self.time >= total {
                            self.time = 0.
                        }
                    }
                    self.playing = !self.playing;
                    ui.ctx().request_repaint()
                }
                ui.add(egui::Slider::new(&mut self.time, 0.0..=total).suffix(" ms"))
                    .named("Playback position in milliseconds");
                let reference = clips.iter().max_by_key(|frames| frames.len()).unwrap();
                let current = index(reference, self.time);
                for (label, next) in [
                    ("Previous", current.saturating_sub(1)),
                    ("Next", (current + 1).min(reference.len() - 1)),
                ] {
                    let key = if label == "Previous" {
                        egui::Key::ArrowLeft
                    } else {
                        egui::Key::ArrowRight
                    };
                    if ui
                        .button(label)
                        .on_hover_text("Left and Right step through frames")
                        .clicked()
                        || shortcut(ui, key)
                    {
                        self.playing = false;
                        self.time = reference[..next].iter().map(duration).sum()
                    }
                }
                if ui
                    .button(format!("{speed}×"))
                    .on_hover_text("Cycle playback speed")
                    .clicked()
                {
                    self.speed = (self.speed + 1) % 4
                }
                if ui.checkbox(&mut self.once, "Play once").changed() {
                    self.ping = false;
                }
                if ui.checkbox(&mut self.ping, "Ping-pong").changed() {
                    self.once = false;
                }
                ui.checkbox(&mut self.reverse, "Reverse");
                ui.checkbox(&mut self.onion, "Onion skin");
            });
            ui.weak(format!("{} / {}", timecode(self.time), timecode(total)));
            let longest = usize::from(clips[1].len() >= clips[0].len());
            let reference = clips[longest];
            let current = index(reference, self.time);
            if sides[longest].fields.contains_key("Sprite 001") {
                let name = |i: usize| {
                    sides[longest]
                        .fields
                        .get(&format!("Sprite {:03}", i + 1))
                        .map(String::as_str)
                        .unwrap_or("Unnamed")
                };
                chrome::combo(tools, "sprite-region")
                    .selected_text(name(current))
                    .show_ui(tools, |ui| {
                        for i in 0..reference.len() {
                            if ui.selectable_label(i == current, name(i)).clicked() {
                                self.time = reference[..i].iter().map(duration).sum();
                                self.playing = false;
                            }
                        }
                    });
            }
            tools.collapsing("Frame thumbnails", |ui| {
                let count = ((ui.available_width() / 54.) as usize)
                    .clamp(1, 5)
                    .min(reference.len());
                let first = current
                    .saturating_sub(count / 2)
                    .min(reference.len() - count);
                let start = ranges[longest].start;
                self.strip.retain(|&(s, n), _| {
                    s == longest && (first + start..first + start + count).contains(&n)
                });
                ui.horizontal_wrapped(|ui| {
                    for i in first..first + count {
                        let tex = self.strip.entry((longest, i + start)).or_insert_with(|| {
                            let source = &reference[i].pixels;
                            let step = source.width().max(source.height()).div_ceil(40).max(1);
                            let mut thumb = egui::ColorImage::new(
                                [
                                    source.width().div_ceil(step),
                                    source.height().div_ceil(step),
                                ],
                                Color32::TRANSPARENT,
                            );
                            for y in 0..thumb.height() {
                                for x in 0..thumb.width() {
                                    thumb[(x, y)] = source[(x * step, y * step)]
                                }
                            }
                            ui.ctx()
                                .load_texture("filmstrip", thumb, egui::TextureOptions::NEAREST)
                        });
                        if ui
                            .add(egui::ImageButton::new(&*tex).selected(i == current))
                            .on_hover_text(format!("Frame {} · {:.1} ms", i + 1, reference[i].ms))
                            .clicked()
                        {
                            self.time = reference[..i].iter().map(duration).sum();
                            self.playing = false;
                        }
                    }
                });
            });
            let (r, resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().max(1.), 16.),
                egui::Sense::click_and_drag(),
            );
            let width = r.width() / reference.len() as f32;
            for i in 0..reference.len() {
                let frame = |side: usize| {
                    sides[side]
                        .fields
                        .get(&format!("Frame {:03}", ranges[side].start + i + 1))
                };
                let color = if i == current {
                    interface::accent(ui)
                } else if i >= clips[1 - longest].len() {
                    Color32::LIGHT_GREEN
                } else if frame(0) != frame(1) {
                    Color32::GOLD
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(
                        r.min + egui::vec2(width * i as f32, 0.),
                        egui::vec2((width - 1.).max(0.5), 14.),
                    ),
                    1.,
                    color,
                );
            }
            if let Some(pos) = resp.interact_pointer_pos() {
                let n = (((pos.x - r.left()) / width) as usize).min(reference.len() - 1);
                self.time = reference[..n].iter().map(duration).sum();
                self.playing = false;
            }
            resp.on_hover_text(
                "Click or drag to seek · gold = composite or timing change · green = one side only",
            );
        }
        chrome::heading(tools, "Display");
        tools.horizontal_wrapped(|ui| {
            ui.add(
                egui::Slider::new(&mut self.zoom, 0.0..=6.0)
                    .show_value(false)
                    .text("Zoom"),
            );
            let delta = zoom_step(ui);
            if delta != 0. {
                self.actual = false;
                self.zoom = (self.zoom + delta).clamp(0., 6.);
            }
            if shortcut(ui, egui::Key::Num1) {
                self.actual = true
            }
            if ui.button("Fit").on_hover_text("Fit (F)").clicked() || shortcut(ui, egui::Key::F) {
                self.actual = false;
                self.zoom = 0.;
                self.pan = egui::Vec2::ZERO
            }
            ui.checkbox(&mut self.actual, "1:1");
            ui.checkbox(&mut self.grid, "Pixel grid");
            ui.checkbox(&mut self.integer, "Pixel perfect");
            ui.checkbox(&mut self.checkers, "Checkerboard");
            ui.weak("Drag to pan · pinch or Ctrl-scroll outside 1:1 · grid at 6×");
        });
        let h = (height - 155.).max(height * 0.5).max(60.);
        let both = clips.iter().all(|c| !c.is_empty());
        if both {
            tools.horizontal_wrapped(|ui| {
                if ui
                    .checkbox(&mut self.revisions, "Onion skin revisions")
                    .on_hover_text("Ghost the other version in split view")
                    .changed()
                {
                    self.mode = 0;
                    self.ghosts = Default::default();
                }
                if animated {
                    ui.checkbox(&mut self.by_index, "Match frame index");
                    if !self.by_index {
                        ui.add(
                            egui::DragValue::new(&mut self.shift_ms)
                                .range(-total..=total)
                                .prefix("After offset ")
                                .suffix(" ms"),
                        );
                    }
                }
                for (i, t) in ["Split", "Wipe", "Overlay", "Difference", "Heatmap"]
                    .iter()
                    .enumerate()
                {
                    if ui.selectable_value(&mut self.mode, i, *t).clicked() && i >= 3 {
                        self.playing = false;
                    }
                }
                if matches!(self.mode, 1 | 2) {
                    ui.add(
                        egui::Slider::new(self.amount.get_or_insert(0.5), 0.0..=1.)
                            .show_value(false),
                    )
                    .named(if self.mode == 1 {
                        "Wipe position"
                    } else {
                        "Overlay opacity"
                    });
                }
            });
        }
        if sides
            .iter()
            .any(|s| s.fields.contains_key("Video dimensions"))
        {
            self.captions.draw(ui, tools, root, sources, self.time);
        }
        let reference = clips.iter().max_by_key(|c| c.len()).unwrap();
        let frame = index(reference, self.time);
        let ids: [usize; 2] = std::array::from_fn(|i| {
            let clip = clips[i];
            if self.by_index {
                frame.min(clip.len().saturating_sub(1))
            } else {
                index(
                    clip,
                    (self.time + if i == 1 { self.shift_ms } else { 0. }).max(0.),
                )
            }
        });
        let texture_pixels = settings::options(ui.ctx()).texture_pixels();
        let max_side = ui.input(|i| i.max_texture_side);
        if clips
            .iter()
            .flat_map(|frames| frames.iter())
            .any(|f| !texture_fits(f.pixels.size, max_side, texture_pixels))
        {
            self.suspend();
            ui.weak("Frame exceeds the available texture limit. Use properties or Hex.");
            return 32.;
        }
        if !both || self.mode < 3 {
            self.diff_key = None;
            self.diff = Default::default();
            self.diff_texture = None;
        } else {
            self.textures = Default::default();
        }
        if self.mode != 0 || !(self.revisions || self.onion) {
            self.ghosts = Default::default();
        }
        if both && self.mode > 0 {
            let pair = [&clips[0][ids[0]], &clips[1][ids[1]]];
            let key = (
                ids[0] + ranges[0].start,
                ids[1] + ranges[1].start,
                self.mode,
            );
            let size = egui::vec2(
                pair[0].pixels.width().max(pair[1].pixels.width()) as f32,
                pair[0].pixels.height().max(pair[1].pixels.height()) as f32,
            );
            ui.weak(format!(
                "Before {} · After {} · {:.3} s",
                key.0 + 1,
                key.1 + 1,
                self.time / 1000.
            ));
            let (view, response) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::drag());
            if !self.actual {
                gesture::canvas(&response, &mut self.zoom, &mut self.pan, 0.0..=6.);
            }
            if response.dragged() {
                self.pan += response.drag_delta()
            }
            let factor = if self.actual {
                1. / ui.ctx().pixels_per_point()
            } else {
                (view.width() / size.x).min(h / size.y) * self.zoom.exp2()
            };
            let p = ui.painter_at(view);
            let rect = egui::Rect::from_center_size(view.center() + self.pan, size * factor);
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
            if self.mode >= 3 {
                if self.diff_key != Some(key) {
                    self.diff_key = Some(key);
                    self.diff = Default::default();
                    self.diff_uploaded = false;
                }
                let [a, b] = pair.map(|f| f.pixels.clone());
                if let Some((img, summary)) = self
                    .diff
                    .get(ui, move || images::difference(&a, &b, 0, 1, key.2 == 4))
                {
                    if !self.diff_uploaded
                        && !upload_fits(ui.ctx(), img.size, self.diff_texture.as_ref())
                    {
                        self.suspend();
                        ui.weak("Comparison exceeds texture limits");
                        return 32.;
                    }
                    if !self.diff_uploaded {
                        let pixels = std::mem::replace(
                            img,
                            egui::ColorImage::new([0, 0], Color32::TRANSPARENT),
                        );
                        if let Some(tex) = &mut self.diff_texture {
                            tex.set(pixels, egui::TextureOptions::NEAREST);
                        } else {
                            self.diff_texture = Some(ui.ctx().load_texture(
                                "frame comparison",
                                pixels,
                                egui::TextureOptions::NEAREST,
                            ));
                        }
                        self.diff_uploaded = true;
                    }
                    if let Some(tex) = &self.diff_texture {
                        p.image(tex.id(), rect, uv, Color32::WHITE);
                    }
                    ui.weak(summary.as_str());
                } else {
                    self.last = ui.input(|i| i.time);
                }
            } else {
                let amount = self.amount.unwrap_or(0.5);
                let split = rect.left() + amount * rect.width();
                for i in 0..2 {
                    let id = ids[i] + ranges[i].start;
                    let entry = &mut self.textures[i];
                    update_frame(ui, entry, id, &pair[i].pixels);
                    if let Some((_, tex)) = entry {
                        let mut clip = view;
                        if self.mode == 1 {
                            if i == 0 {
                                clip.max.x = clip.right().min(split)
                            } else {
                                clip.min.x = clip.left().max(split)
                            }
                        }
                        let tint = if self.mode == 2 && i == 1 {
                            Color32::from_white_alpha((amount * 255.) as u8)
                        } else {
                            Color32::WHITE
                        };
                        p.with_clip_rect(clip).image(
                            tex.id(),
                            egui::Rect::from_min_size(rect.min, tex.size_vec2() * factor),
                            uv,
                            tint,
                        );
                    }
                }
                if self.mode == 1 {
                    p.vline(split, view.y_range(), (1., Color32::WHITE));
                }
            }
            return h + 145.;
        }
        let start = ui.cursor().top();
        let single = only_present(clips.each_ref().map(|clip| !clip.is_empty()));
        let h = if stacked(ui, single) { h * 0.5 } else { h };
        comparison(ui, single, |col, side| {
            let clip = clips[side];
            let i = ids[side];
            let frame_id = i + ranges[side].start;

            if let Some(frame) = clip.get(i) {
                if animated {
                    col.label(format!(
                        "{} · {}/{} · {:.1} ms",
                        ["Before", "After"][side],
                        i + 1,
                        clip.len(),
                        frame.ms
                    ));
                } else {
                    col.strong(["Before", "After"][side]);
                }
                update_frame(col, &mut self.textures[side], frame_id, &frame.pixels);
                let Some((_, texture)) = &self.textures[side] else {
                    return;
                };
                let size = texture.size_vec2();
                let scale = chrome::fit(size, egui::vec2(col.available_width(), h));
                let (view, response) = col.allocate_exact_size(
                    egui::vec2(col.available_width().max(1.), h),
                    egui::Sense::drag(),
                );
                if !self.actual {
                    gesture::canvas(&response, &mut self.zoom, &mut self.pan, 0.0..=6.);
                }
                if response.dragged() {
                    self.pan += response.drag_delta()
                }
                let scale = scale.max(0.001) * self.zoom.exp2();
                let dpi = col.ctx().pixels_per_point();
                let scale = if self.actual {
                    1. / dpi
                } else if self.integer && scale * dpi >= 1. {
                    (scale * dpi).floor() / dpi
                } else {
                    scale
                };
                let rect = egui::Rect::from_center_size(view.center() + self.pan, size * scale);
                let painter = col.painter_at(view);
                let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                if self.checkers && view.intersects(rect) {
                    let r = view.intersect(rect);
                    let step = 12_f32.max(r.width() / 128.);
                    for y in 0..(r.height() / step).ceil() as usize {
                        for x in 0..(r.width() / step).ceil() as usize {
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    r.min + egui::vec2(x as f32, y as f32) * step,
                                    egui::Vec2::splat(step),
                                )
                                .intersect(r),
                                0.,
                                Color32::from_gray(if (x + y) % 2 == 0 { 120 } else { 180 }),
                            );
                        }
                    }
                }
                painter.image(
                    texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
                let ghost_frame = if both && self.revisions {
                    let other = 1 - side;
                    Some((ids[other] + ranges[other].start, &clips[other][ids[other]]))
                } else if self.onion && i > 0 {
                    Some((frame_id - 1, &clip[i - 1]))
                } else {
                    None
                };
                if let Some((ghost_id, frame)) = ghost_frame {
                    let ghost = &mut self.ghosts[side];
                    update_frame(col, ghost, ghost_id, &frame.pixels);
                    if let Some((_, tex)) = ghost {
                        painter.image(
                            tex.id(),
                            egui::Rect::from_min_size(rect.min, tex.size_vec2() * scale),
                            uv,
                            Color32::from_white_alpha(85),
                        );
                    }
                }
                if self.grid && scale >= 6. && rect.intersects(view) {
                    let stroke = egui::Stroke::new(1_f32, Color32::from_black_alpha(95));
                    let clip = view.intersect(rect);
                    for x in ((clip.left() - rect.left()) / scale).ceil() as i32
                        ..=((clip.right() - rect.left()) / scale) as i32
                    {
                        painter.vline(rect.left() + x as f32 * scale, clip.y_range(), stroke);
                    }
                    for y in ((clip.top() - rect.top()) / scale).ceil() as i32
                        ..=((clip.bottom() - rect.top()) / scale) as i32
                    {
                        painter.hline(clip.x_range(), rect.top() + y as f32 * scale, stroke);
                    }
                }
            } else {
                col.weak("No preview on this side");
            }
        });
        ui.cursor().top() - start + 80.
    }
}
#[test]
fn gif_timing() {
    use image::{Delay, Frame as F, RgbaImage};
    let mut bytes = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
        for ms in [30, 70] {
            encoder
                .encode_frame(F::from_parts(
                    RgbaImage::new(2, 2),
                    0,
                    0,
                    Delay::from_numer_denom_ms(ms, 1),
                ))
                .unwrap();
        }
    }
    let Plot::Animation(clip) = decode(&bytes, &mut Fields::new()).unwrap() else {
        panic!()
    };
    assert_eq!(index(&clip, 29.), 0);
    assert_eq!(index(&clip, 30.), 1);
    assert_eq!(clip[1].ms, 70.);
}

fn tag_range(label: &str, len: usize) -> Option<std::ops::Range<usize>> {
    let (a, b) = label.split_whitespace().next()?.split_once('–')?;
    let start = a.parse::<usize>().ok()?.checked_sub(1)?;
    let end = b.parse::<usize>().ok()?;
    (start < end && end <= len).then_some(start..end)
}
#[test]
fn clip_bounds() {
    assert_eq!(tag_range("2–4 · Forward", 5), Some(1..4));
    assert!(tag_range("0–4", 3).is_none());
}

#[test]
fn seek_variable_rate() {
    let frames = [16., 33., 24.].map(|ms| Frame {
        ms,
        pixels: Arc::new(egui::ColorImage::new([1, 1], Color32::WHITE)),
    });
    for (ms, frame) in [(0., 0), (15., 0), (16., 1), (48., 1), (49., 2), (90., 2)] {
        assert_eq!(index(&frames, ms), frame)
    }
}

fn update_frame(
    ui: &mut Ui,
    slot: &mut Option<(usize, egui::TextureHandle)>,
    id: usize,
    pixels: &Arc<egui::ColorImage>,
) {
    if slot.as_ref().is_some_and(|(current, _)| *current == id) {
        return;
    }
    if !upload_fits(ui.ctx(), pixels.size, slot.as_ref().map(|(_, tex)| tex)) {
        *slot = None;
        ui.weak("Frame exceeds the texture budget.");
        return;
    }
    match slot {
        Some((current, handle)) => {
            handle.set(pixels.clone(), egui::TextureOptions::NEAREST);
            *current = id;
        }
        None => {
            *slot = Some((
                id,
                ui.ctx()
                    .load_texture("frame", pixels.clone(), egui::TextureOptions::NEAREST),
            ))
        }
    }
}

#[test]
fn variable_playback_deadlines() {
    let sample = Frame {
        ms: 80.,
        pixels: Arc::new(egui::ColorImage::new([1, 1], Color32::WHITE)),
    };
    let clip = [sample.clone(), sample];
    assert_eq!(repaint_ms(&clip, 20., false, 2.), 30.);
    assert_eq!(repaint_ms(&clip, 100., true, 1.), 20.);
    assert_eq!(repaint_ms(&clip, 80., true, 1.), 8.);
    assert_eq!(repaint_ms(&clip, 0., false, 0.25), 100.);
}
