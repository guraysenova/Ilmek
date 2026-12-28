use super::*;
use std::{
    sync::mpsc::{sync_channel, SyncSender, TryRecvError},
    time::Duration,
};

// A device can take time to initialize. Rapid selection changes must not
// accumulate device initializers, and dropped sessions must not start sound.
struct Slot(&'static std::sync::atomic::AtomicUsize);
impl Slot {
    fn reserve(count: &'static std::sync::atomic::AtomicUsize) -> Option<Self> {
        use std::sync::atomic::Ordering::*;
        count
            .fetch_update(AcqRel, Acquire, |n| (n < 2).then_some(n + 1))
            .ok()
            .map(|_| Self(count))
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::Release);
    }
}

enum Control {
    Pause(bool),
    Volume(f32),
    Seek(f32),
    Speed(f32),
    Heartbeat,
}
enum Status {
    Position(f32, Option<f32>),
    Error(&'static str),
    Done,
}
struct Session {
    _ticket: std::sync::Arc<u64>,
    side: usize,
    mixed: bool,
    tx: SyncSender<Control>,
    rx: Receiver<Status>,
    elapsed: f32,
    duration: Option<f32>,
    paused: bool,
}
pub(super) struct Audio {
    tracks: [Option<usize>; 2],
    session: Option<Session>,
    volume: f32,
    muted: bool,
    matched: bool,
    gains: [f32; 2],
    offset: f32,
    speed: f32,
    linked: bool,
    repeat: bool,
    loop_start: f32,
    loop_end: f32,
    error: Option<&'static str>,
}
impl Default for Audio {
    fn default() -> Self {
        Self {
            tracks: [None; 2],
            session: None,
            volume: 0.5,
            muted: false,
            matched: false,
            gains: [1.; 2],
            offset: 0.,
            speed: 1.,
            linked: false,
            repeat: false,
            loop_start: 0.,
            loop_end: 1.,
            error: None,
        }
    }
}
impl Audio {
    pub(super) fn set_default_volume(&mut self, value: u8) {
        self.volume = f32::from(value.min(100)) / 100.;
    }
    pub(super) fn sync(&self, camera: &mut plot::Camera) {
        camera.playhead = self.session.as_ref().map(|s| (s.side, s.elapsed));
        if let Some((side, t)) = camera.seek.take() {
            if let Some(s) = self.session.as_ref().filter(|s| !s.mixed && s.side == side) {
                let _ = s.tx.try_send(Control::Seek(t));
            }
        }
    }
    pub fn stop(&mut self) {
        self.session = None
    }
    fn start(&mut self, side: usize, sides: &[Asset; 2], mixed: bool) {
        let tracks = self.tracks;
        let source = |i: usize| {
            sides[i]
                .prepared
                .as_ref()
                .unwrap_or(&sides[i].bytes)
                .clone()
        };
        let bytes = source(side);
        let other = mixed.then(|| source(1));
        let gains = self.gains;
        self.error = None;
        let (tx, controls) = sync_channel(16);
        let (events, rx) = channel();
        let volume = if self.muted {
            0.
        } else {
            self.volume * if mixed { 1. } else { self.gains[side] }
        };
        let speed = self.speed;
        let from = if self.linked && !mixed {
            self.session.as_ref().map_or(0., |s| {
                (s.elapsed + self.offset * (side as f32 - s.side as f32)).max(0.)
            })
        } else {
            0.
        };
        static ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let Some(slot) = Slot::reserve(&ACTIVE) else {
            self.error = Some("Audio device busy. Try playback again shortly.");
            return;
        };
        let ticket = generation();
        let pending = std::sync::Arc::downgrade(&ticket);
        self.stop();
        let worker = thread::Builder::new()
            .name("Preview audio".into())
            .spawn(move || {
                let _slot = slot;
                if pending.strong_count() == 0 {
                    return;
                }
                use rodio::Source as _;
                let decode = |bytes: std::sync::Arc<[u8]>, track: Option<usize>| {
                    let bytes = if let Some(id) = track {
                        std::sync::Arc::<[u8]>::from(avi::wave(&bytes, id)?)
                    } else if bytes.starts_with(b"MThd") {
                        std::sync::Arc::<[u8]>::from(media::midi_wave(&bytes)?)
                    } else if bytes.starts_with(b"FSB5") {
                        std::sync::Arc::<[u8]>::from(aiff::bank(&bytes)?)
                    } else if bytes.starts_with(b"FORM") || bytes.starts_with(b".snd") {
                        std::sync::Arc::<[u8]>::from(aiff::wave(&bytes)?)
                    } else {
                        bytes
                    };
                    rodio::Decoder::try_from(std::io::Cursor::new(bytes)).ok()
                };
                let Some(decoder) = decode(bytes, tracks[side]) else {
                    let _ = events.send(Status::Error("Unsupported or corrupt audio"));
                    return;
                };
                let duration = if mixed {
                    None
                } else {
                    decoder.total_duration().map(|d| d.as_secs_f32())
                };
                if pending.strong_count() == 0 {
                    return;
                }
                let Ok(device) = rodio::DeviceSinkBuilder::open_default_sink() else {
                    let _ = events.send(Status::Error("Audio output device unavailable"));
                    return;
                };
                if pending.strong_count() == 0 {
                    return;
                }
                let player = rodio::Player::connect_new(device.mixer());
                player.set_volume(volume);
                player.set_speed(speed);
                if let Some(second) = other {
                    let Some(after) = decode(second, tracks[1]) else {
                        let _ = events.send(Status::Error("Unsupported After audio"));
                        return;
                    };
                    if pending.strong_count() == 0 {
                        return;
                    }
                    player.append(
                        decoder
                            .amplify(gains[0] * 0.5)
                            .mix(after.amplify(gains[1] * 0.5)),
                    );
                } else {
                    player.append(decoder);
                }
                if from > 0. {
                    let pos = from.min(duration.unwrap_or(from));
                    if player.try_seek(Duration::from_secs_f32(pos)).is_err() {
                        let _ = events.send(Status::Error("Cannot link position for this stream"));
                        return;
                    }
                }
                loop {
                    if player.empty() {
                        let _ = events.send(Status::Done);
                        break;
                    }
                    if events
                        .send(Status::Position(player.get_pos().as_secs_f32(), duration))
                        .is_err()
                    {
                        break;
                    }
                    match controls.recv_timeout(Duration::from_millis(900)) {
                        Ok(Control::Pause(true)) => player.pause(),
                        Ok(Control::Pause(false)) => player.play(),
                        Ok(Control::Speed(v)) => player.set_speed(v),
                        Ok(Control::Volume(v)) => player.set_volume(v),
                        Ok(Control::Seek(s)) => {
                            if player.try_seek(Duration::from_secs_f32(s)).is_err() {
                                let _ = events
                                    .send(Status::Error("Seeking unavailable for this stream"));
                                break;
                            }
                        }
                        Ok(Control::Heartbeat) => {}
                        Err(_) => break,
                    }
                }
            });
        if worker.is_err() {
            self.error = Some("Audio worker unavailable");
            return;
        }
        self.session = Some(Session {
            _ticket: ticket,
            side,
            mixed,
            tx,
            rx,
            elapsed: 0.,
            duration: None,
            paused: false,
        })
    }
    pub fn show(&mut self, ui: &mut Ui, sides: &[Asset; 2]) {
        if sides.iter().any(|s| s.fields.contains_key("MIDI playback")) {
            ui.weak("MIDI · local sine tones, all tracks, up to 60 seconds. Instrument changes and pedals are ignored.");
        }
        let old = self.tracks;
        for (i, asset) in sides.iter().enumerate() {
            let tracks = asset.pcm_tracks().collect::<Vec<_>>();
            if !self.tracks[i].is_some_and(|t| tracks.contains(&t)) {
                self.tracks[i] = tracks.first().copied();
            }
            if let Some(selected) = self.tracks[i] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(["Before audio", "After audio"][i]);
                    chrome::combo(ui, ("avi pcm", i))
                        .selected_text(format!("PCM {selected:02}"))
                        .show_ui(ui, |ui| {
                            for t in tracks {
                                ui.selectable_value(
                                    &mut self.tracks[i],
                                    Some(t),
                                    format!("PCM {t:02}"),
                                );
                            }
                        });
                    ui.weak("Independent of video playback");
                });
            }
        }
        if self.tracks != old {
            self.stop();
        }
        let mut done = false;
        let mut restart = None;
        if let Some(session) = &mut self.session {
            loop {
                match session.rx.try_recv() {
                    Ok(Status::Position(t, len)) => {
                        session.elapsed = t;
                        session.duration = len
                    }
                    Ok(Status::Error(msg)) => {
                        self.error = Some(msg);
                        done = true;
                        break;
                    }
                    Ok(Status::Done) if self.repeat => {
                        restart = Some((session.side, session.mixed));
                        break;
                    }
                    Ok(Status::Done) | Err(TryRecvError::Disconnected) => {
                        done = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
        }
        if done {
            self.stop()
        }
        if let Some((side, mixed)) = restart {
            self.stop();
            self.start(side, sides, mixed);
        }
        chrome::bar(ui, |ui| {
            ui.checkbox(&mut self.linked, "Keep time");
            if self.linked {
                ui.add(
                    egui::DragValue::new(&mut self.offset)
                        .speed(0.01)
                        .range(-60.0..=60.0)
                        .prefix("After offset ")
                        .suffix(" s"),
                );
            }
            ui.checkbox(&mut self.repeat, "Loop");
            let old = self.gains;
            let db = sides.each_ref().map(|side| {
                side.fields
                    .get("RMS")?
                    .strip_suffix(" dBFS")?
                    .parse::<f32>()
                    .ok()
            });
            if let [Some(a), Some(b)] = db {
                ui.checkbox(&mut self.matched,"Match RMS").on_hover_text("Attenuate the louder decoded sample. This does not measure perceived loudness.");
                self.gains = if self.matched { gains(a, b) } else { [1.; 2] };
            } else {
                self.gains = [1.; 2]
            }
            if ui.checkbox(&mut self.muted, "Mute").changed() || old != self.gains {
                if let Some(s) = &self.session {
                    let _ = s.tx.try_send(Control::Volume(if self.muted {
                        0.
                    } else {
                        self.volume * if s.mixed { 1. } else { self.gains[s.side] }
                    }));
                }
            }
            if ui
                .add(egui::Slider::new(&mut self.speed, 0.25..=2.).suffix("×"))
                .changed()
            {
                if let Some(s) = &self.session {
                    let _ = s.tx.try_send(Control::Speed(self.speed));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (i, s) in sides.iter().enumerate() {
                if s.bytes.is_empty() || !s.has_sound() {
                    continue;
                }
                if ui
                    .choice(
                        self.session.as_ref().is_some_and(|a| !a.mixed && a.side == i),
                        ["▶ Before", "▶ After"][i],
                    )
                    .clicked()
                {
                    self.start(i,sides,false);
                }
            }
            if sides.iter().all(|s|s.has_sound() && !s.bytes.is_empty()) &&
                ui.choice(self.session.as_ref().is_some_and(|s|s.mixed),"▶ Both").on_hover_text("Start both streams together from zero at half gain. Match RMS applies at start. Linked offsets and seeking are disabled for this mix.").clicked(){
                    self.start(0,sides,true);
                }
            if let Some(session) = &mut self.session {
                ui.ctx().request_repaint_after(Duration::from_millis(if session.paused{400}else{120}));
                let _ = session.tx.try_send(Control::Heartbeat);
                if ui
                    .button(if session.paused { "Resume" } else { "Pause" })
                    .clicked()
                {
                    session.paused = !session.paused;
                    let _ = session.tx.try_send(Control::Pause(session.paused));
                }
                if ui.button("Stop").clicked() {
                    done = true
                }
                if let Some(len) = session.duration.filter(|v| v.is_finite() && *v > 0.) {
                    if self.repeat {
                        ui.add(
                            egui::Slider::new(&mut self.loop_start, 0.0..=self.loop_end - 0.01)
                                .text("Start")
                                .custom_formatter(|v, _| format!("{:.2}s", v * len as f64)),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.loop_end, self.loop_start + 0.01..=1.)
                                .text("End")
                                .custom_formatter(|v, _| format!("{:.2}s", v * len as f64)),
                        );
                        if !session.paused
                            && (session.elapsed >= len * self.loop_end
                                || session.elapsed < len * self.loop_start - 0.02)
                        {
                            session.elapsed = len * self.loop_start;
                            let _ = session.tx.try_send(Control::Seek(session.elapsed));
                        }
                    }
                    if ui
                        .add(egui::Slider::new(&mut session.elapsed, 0.0..=len).suffix(" s"))
                        .changed()
                    {
                        let _ = session.tx.try_send(Control::Seek(session.elapsed));
                    }
                } else {
                    ui.label(format!("{:.1} s", session.elapsed));
                }
            }
            if ui
                .add(egui::Slider::new(&mut self.volume, 0.0..=1.0).text("Volume"))
                .changed()
            {
                if let Some(session) = &self.session {
                    let _ = session.tx.try_send(Control::Volume(if self.muted {
                        0.
                    } else {
                        self.volume * if session.mixed{1.}else{self.gains[session.side]}
                    }));
                }
            }
            if let Some(msg) = self.error {
                ui.weak(msg);
            }
        });
        if done {
            self.stop()
        }
    }
}

fn gains(a: f32, b: f32) -> [f32; 2] {
    [a, b].map(|db| 10f32.powf((a.min(b) - db) / 20.).clamp(0., 1.))
}
#[test]
fn attenuates_only() {
    assert_eq!(gains(-20., -20.), [1., 1.]);
    assert_eq!(gains(-20., 0.), [1., 0.1]);
}

#[test]
fn playback_errors_release_session_without_retry() {
    for reason in [
        "Unsupported or corrupt audio",
        "Audio output device unavailable",
    ] {
        let mut audio = Audio {
            repeat: true,
            ..Default::default()
        };
        let (tx, _controls) = sync_channel(1);
        let (events, rx) = channel();
        audio.session = Some(Session {
            _ticket: generation(),
            side: 0,
            mixed: false,
            tx,
            rx,
            elapsed: 0.,
            duration: None,
            paused: false,
        });
        events.send(Status::Error(reason)).ok().unwrap();
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                audio.show(ui, &[Asset::default(), Asset::default()])
            });
        });
        assert_eq!(audio.error, Some(reason));
        assert!(audio.session.is_none());
    }
}

#[test]
fn initialization_slots_return_on_drop() {
    static TEST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let a = Slot::reserve(&TEST).unwrap();
    let _b = Slot::reserve(&TEST).unwrap();
    assert!(Slot::reserve(&TEST).is_none());
    drop(a);
    assert!(Slot::reserve(&TEST).is_some());
}
