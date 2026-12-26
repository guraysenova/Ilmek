//! Bounded sample tables. No external media or executable handlers.
use super::*;
use formats::field;
use plot::Plot;
fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (value, next) = input.split_at_checked(n)?;
    *input = next;
    Some(value)
}
fn uint(data: &[u8]) -> Option<u64> {
    if data.len() > 8 {
        return None;
    }
    Some(data.iter().fold(0, |a, b| a * 256 + u64::from(*b)))
}
fn read(input: &mut &[u8], n: usize) -> Option<usize> {
    uint(take(input, n)?)?.try_into().ok()
}
fn variable(input: &mut &[u8]) -> Option<usize> {
    let mut n = 0;
    for _ in 0..4 {
        let byte = read(input, 1)?;
        n = (n << 7) | (byte & 127);
        if byte < 128 {
            return Some(n);
        }
    }
    None
}
pub(super) fn midi(mut data: &[u8], fields: &mut Fields) -> Option<Plot> {
    if take(&mut data, 4)? != b"MThd" || read(&mut data, 4)? != 6 {
        return None;
    }
    let format = read(&mut data, 2)?;
    let count = read(&mut data, 2)?;
    let division = read(&mut data, 2)?;
    if format > 2 || count > 256 || division == 0 {
        return None;
    }
    field(fields, "MIDI format", &format.to_string());
    field(fields, "Tracks", &count.to_string());
    field(
        fields,
        if division < 32768 {
            "Ticks per quarter"
        } else {
            "SMPTE division"
        },
        &division.to_string(),
    );
    let mut rows = vec![];
    let mut events = 0;
    for i in 0..count {
        if take(&mut data, 4)? != b"MTrk" {
            return None;
        }
        let len = read(&mut data, 4)?;
        let mut track = take(&mut data, len)?;
        let mut running = None;
        let mut tick = 0usize;
        let mut active = BTreeMap::new();
        let mut notes = 0;
        while !track.is_empty() {
            events += 1;
            if events > 200000 {
                return None;
            }
            tick = tick.checked_add(variable(&mut track)?)?;
            let status = if *track.first()? >= 128 {
                read(&mut track, 1)?
            } else {
                running?
            };
            if status == 255 {
                running = None;
                let kind = read(&mut track, 1)?;
                let n = variable(&mut track)?;
                let value = take(&mut track, n)?;
                let key = format!("Track {i:03} · {tick:010}");
                match kind {
                    3 | 4 => field(
                        fields,
                        &format!("{key} · {}", if kind == 3 { "Name" } else { "Instrument" }),
                        &String::from_utf8_lossy(&value[..value.len().min(256)]),
                    ),
                    0x51 if n == 3 => {
                        let micros = uint(value)?;
                        if micros > 0 {
                            field(
                                fields,
                                &format!("{key} · Tempo"),
                                &format!("{:.3} BPM", 60_000_000. / micros as f64),
                            )
                        }
                    }
                    0x58 if n >= 2 && value[1] < 16 => field(
                        fields,
                        &format!("{key} · Meter"),
                        &format!("{}/{}", value[0], 1u32 << value[1]),
                    ),
                    0x2f => break,
                    _ => {}
                }
            } else if matches!(status, 240 | 247) {
                running = None;
                let n = variable(&mut track)?;
                take(&mut track, n)?;
            } else if (128..240).contains(&status) {
                running = Some(status);
                let channel = (status & 15) + 1;
                let kind = status >> 4;
                let key = read(&mut track, 1)?;
                let velocity = if matches!(kind, 12 | 13) {
                    0
                } else {
                    read(&mut track, 1)?
                };
                if key >= 128 || velocity >= 128 {
                    return None;
                }
                match kind {
                    9 if velocity > 0 => {
                        active.insert((channel, key), (tick, velocity));
                    }
                    8 | 9 => {
                        if let Some((start, v)) = active.remove(&(channel, key)) {
                            if rows.len() < 4096 {
                                rows.push(csv::StringRecord::from(vec![
                                    i.to_string(),
                                    channel.to_string(),
                                    start.to_string(),
                                    (tick - start).to_string(),
                                    key.to_string(),
                                    v.to_string(),
                                ]))
                            }
                            if notes < 1024 {
                                field(fields,&format!("Track {i:03} · note {notes:05}"),&format!("Channel {channel} · {key} · velocity {v} · ticks {start}–{tick}"))
                            }
                            notes += 1;
                        }
                    }
                    12 => field(
                        fields,
                        &format!("Track {i:03} · channel {channel} · program at {tick}"),
                        &key.to_string(),
                    ),
                    _ => {}
                }
            } else {
                return None;
            }
        }
        field(
            fields,
            &format!("Track {i:03} · length"),
            &format!("{tick} ticks · {notes} completed notes"),
        );
    }
    Some(Plot::Table(grid::Table {
        headers: csv::StringRecord::from(vec![
            "Track", "Channel", "Tick", "Length", "Note", "Velocity",
        ]),
        rows,
        keyed: false,
    }))
}
pub(super) fn mp4(data: &[u8], fields: &mut Fields) -> Option<()> {
    fn boxes(
        mut data: &[u8],
        depth: u8,
        fields: &mut Fields,
        track: &mut usize,
        budget: &mut usize,
    ) -> Option<()> {
        if depth > 6 {
            return None;
        }
        while !data.is_empty() {
            *budget = budget.checked_sub(1)?;
            let len = read(&mut data, 4)?;
            let kind = take(&mut data, 4)?;
            let size = match len {
                0 => data.len(),
                1 => read(&mut data, 8)?.checked_sub(16)?,
                _ => len.checked_sub(8)?,
            };
            let b = take(&mut data, size)?;
            let title = format!("Track {:02}", *track);
            match kind {
                b"ftyp" => field(fields, "Major brand", &String::from_utf8_lossy(b.get(..4)?)),
                b"trak" | b"moov" | b"mdia" | b"minf" | b"stbl" => {
                    if kind == b"trak" {
                        *track += 1
                    }
                    boxes(b, depth + 1, fields, track, budget)?
                }
                b"mvhd" | b"mdhd" => {
                    let v = *b.first()?;
                    let start = if v == 1 { 20 } else { 12 };
                    let scale = uint(b.get(start..start + 4)?)?;
                    let ticks = uint(b.get(start + 4..start + if v == 1 { 12 } else { 8 })?)?;
                    if scale != 0 {
                        let seconds = ticks as f64 / scale as f64;
                        field(
                            fields,
                            if kind == b"mvhd" { "Seconds" } else { &title },
                            &format!("{seconds:.4}"),
                        );
                    }
                }
                b"tkhd" if b.len() >= 84 => {
                    let at = if b[0] == 1 { 52 } else { 40 };
                    if let Some(m) = b.get(at..at + 20) {
                        let component =
                            |p: usize| i32::from_be_bytes(m[p..p + 4].try_into().unwrap());
                        let angle = match (component(0), component(4), component(12), component(16))
                        {
                            (65536, 0, 0, 65536) => Some(0),
                            (0, 65536, -65536, 0) => Some(90),
                            (-65536, 0, 0, -65536) => Some(180),
                            (0, -65536, 65536, 0) => Some(270),
                            _ => None,
                        };
                        if let Some(deg) = angle {
                            field(fields, &format!("{title} · rotation"), &format!("{deg}°"));
                        }
                    }
                    let mut dims = &b[b.len() - 8..];
                    let w = read(&mut dims, 4)? >> 16;
                    let h = read(&mut dims, 4)? >> 16;
                    if w > 0 && h > 0 {
                        field(fields, &format!("{title} · display"), &format!("{w} × {h}"))
                    }
                }
                b"hdlr" => field(
                    fields,
                    &format!("{title} · handler"),
                    &String::from_utf8_lossy(b.get(8..12)?),
                ),
                b"stsd" if b.len() >= 16 => field(
                    fields,
                    &format!("{title} · sample format"),
                    &String::from_utf8_lossy(&b[12..16]),
                ),
                b"stsz" => field(
                    fields,
                    &format!("{title} · sample count"),
                    &uint(b.get(8..12)?)?.to_string(),
                ),
                _ => {}
            }
        }
        Some(())
    }
    let mut tracks = 0;
    boxes(data, 0, fields, &mut tracks, &mut 20000)?;
    if tracks == 0 {
        return None;
    }
    field(fields, "Container tracks", &tracks.to_string());
    if let Some(seconds) = fields
        .get("Seconds")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| *s > 0.)
    {
        field(
            fields,
            "Container bitrate",
            &format!("{:.0} bps", data.len() as f64 * 8. / seconds),
        )
    }
    Some(())
}
#[test]
fn bounded_media() {
    let mut fields = Fields::new();
    let midi_data = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xff\x2f\0";
    assert!(midi(midi_data, &mut fields).is_some());
    assert!(midi(&midi_data[..20], &mut fields).is_none());
    assert!(mp4(b"\0\0\0\x10moov\0\0\0\x08trak", &mut fields).is_some());
    assert!(mp4(b"\0\0\0\x01trak", &mut fields).is_none());
}

#[derive(Default)]
pub(super) struct Roll {
    track: Option<usize>,
    zoom: f32,
    offset: f32,
}
fn note(row: &csv::StringRecord) -> Option<[usize; 6]> {
    let mut values = [0; 6];
    for (i, n) in values.iter_mut().enumerate() {
        *n = row.get(i)?.parse().ok()?;
    }
    Some(values)
}
impl Roll {
    pub(super) fn show(&mut self, ui: &mut Ui, sides: &[Asset; 2]) {
        ui.collapsing("Piano roll",|ui|{
            let mut max_tick=1usize;
            let mut tracks=BTreeSet::new();
            let mut low=127;
            let mut high=0;
            let notes=sides.each_ref().map(|s|{
                if !s.fields.contains_key("MIDI format"){return vec![]}
                let Plot::Table(table)=&s.plot else{return vec![]};
                table.rows.iter().filter_map(note).inspect(|[track,_,tick,len,key,_]|{
                    max_tick=max_tick.max(tick.saturating_add(*len));
                    tracks.insert(*track);
                    low=low.min(*key);high=high.max(*key);
                }).collect::<Vec<_>>()
            });
            if tracks.is_empty(){ui.weak("No completed MIDI notes.");return}
            ui.horizontal_wrapped(|ui|{
                egui::ComboBox::from_id_salt("midi-track").selected_text(self.track.map_or("All tracks".into(),|n|format!("Track {n}"))).show_ui(ui,|ui|{
                    ui.selectable_value(&mut self.track,None,"All tracks");
                    for n in tracks {ui.selectable_value(&mut self.track,Some(n),format!("Track {n}"));}
                });
                ui.add(egui::Slider::new(&mut self.zoom,0.0..=6.).text("Zoom").show_value(false));
            });
            let span=(-self.zoom).exp2();
            self.offset=self.offset.min(1.-span);
            if span<1.{ui.add(egui::Slider::new(&mut self.offset,0.0..=1.-span).text("Position").show_value(false));}
            ui.weak(format!("Ticks {:.0}–{:.0} · notes {low}–{high}",self.offset*max_tick as f32,(self.offset+span)*max_tick as f32));
            for (i,rows) in notes.iter().enumerate(){
                if rows.is_empty(){continue}
                ui.label(["Before","After"][i]);
                let (response,p)=ui.allocate_painter(egui::vec2(ui.available_width(),95.),egui::Sense::hover());
                let r=response.rect;
                let h=r.height()/(high-low+1) as f32;
                for j in 0..=8 {
                    p.vline(r.left()+j as f32*r.width()/8.,r.y_range(),(1.,ui.visuals().faint_bg_color));
                }
                for &[track,channel,tick,len,key,velocity] in rows{
                    if self.track.is_some_and(|id|id!=track){continue}
                    let x=(tick as f32/max_tick as f32-self.offset)/span;
                    let w=len as f32/max_tick as f32/span;
                    if x>1. || x+w<0.{continue}
                    let rect=egui::Rect::from_min_size(r.min+egui::vec2(x*r.width(),(high-key) as f32*h),egui::vec2((w*r.width()).max(1.),h.clamp(1.,12.)));
                    p.rect_filled(rect,1.,interface::accent(ui).gamma_multiply(0.4+velocity as f32/212.));
                    if response.hover_pos().is_some_and(|pt|rect.contains(pt)){
                        response.clone().on_hover_text(format!("Track {track} · channel {channel} · note {key} · velocity {velocity} · tick {tick} · length {len}"));
                    }
                }
            }
        });
    }
}
#[test]
fn timed_note() {
    let mut fields = Fields::new();
    let data =
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x40\x60\x80\x3c\0\0\xff\x2f\0";
    let Plot::Table(table) = midi(data, &mut fields).unwrap() else {
        panic!()
    };
    assert_eq!(note(&table.rows[0]), Some([0, 1, 0, 96, 60, 64]));
}

fn children(mut data: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    let mut parts = vec![];
    while !data.is_empty() {
        if parts.len() >= 2048 {
            return None;
        }
        let n = read(&mut data, 4)?;
        let id = take(&mut data, 4)?;
        let len = match n {
            0 => data.len(),
            1 => read(&mut data, 8)?.checked_sub(16)?,
            _ => n.checked_sub(8)?,
        };
        parts.push((id, take(&mut data, len)?));
    }
    Some(parts)
}
fn child<'a>(parts: &[(&[u8], &'a [u8])], id: &[u8]) -> Option<&'a [u8]> {
    parts.iter().find(|item| item.0 == id).map(|item| item.1)
}
fn word(d: &[u8], p: usize) -> Option<usize> {
    usize::try_from(uint(d.get(p..p.checked_add(4)?)?)?).ok()
}
pub(super) fn video(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let top = children(data)?;
    let movie = children(child(&top, b"moov")?)?;
    for (_, track) in movie.iter().filter(|e| e.0 == b"trak").take(32) {
        let mdia = children(child(&children(track)?, b"mdia")?)?;
        if child(&mdia, b"hdlr")?.get(8..12)? != b"vide" {
            continue;
        }
        let minf = children(child(&mdia, b"minf")?)?;
        let table = children(child(&minf, b"stbl")?)?;
        let stsd = child(&table, b"stsd")?;
        if word(stsd, 4)? != 1 {
            return None;
        }
        let entry = stsd.get(8..)?.get(..word(stsd, 8)?)?;
        let codec = entry.get(4..8)?;
        field(fields, "Video codec", &String::from_utf8_lossy(codec));
        if let Some(exts) = entry.get(86..).and_then(children) {
            for (kind, payload) in exts {
                match kind {
                    b"colr"
                        if payload.len() >= 10 && matches!(&payload[..4], b"nclc" | b"nclx") =>
                    {
                        let id = |i: usize| u16::from_be_bytes([payload[i], payload[i + 1]]);
                        field(
                            fields,
                            "Video color space",
                            &format!(
                                "Primaries {} · transfer {} · matrix {}",
                                id(4),
                                id(6),
                                id(8)
                            ),
                        );
                        if matches!(id(6), 16 | 18) {
                            field(
                                fields,
                                "HDR transfer",
                                if id(6) == 16 { "PQ" } else { "HLG" },
                            )
                        }
                    }
                    b"clli" if payload.len() >= 4 => field(
                        fields,
                        "HDR light levels",
                        &format!(
                            "MaxCLL {} · MaxFALL {}",
                            uint(&payload[..2])?,
                            uint(&payload[2..4])?
                        ),
                    ),
                    _ => (),
                }
            }
        }
        let mdhd = child(&mdia, b"mdhd")?;
        let scale = word(mdhd, if mdhd.first() == Some(&1) { 20 } else { 12 })?;
        if scale == 0 {
            return None;
        }
        let stts = child(&table, b"stts")?;
        let mut times = vec![];
        for i in 0..word(stts, 4)?.min(240) {
            let n = word(stts, 8 + i * 8)?;
            let delta = word(stts, 12 + i * 8)?;
            if delta == 0 || n == 0 {
                return None;
            }
            let ms = delta as f64 * 1000. / scale as f64;
            times.extend(std::iter::repeat_n(ms, n.min(240 - times.len())));
            if times.len() == 240 {
                break;
            }
        }
        if times.is_empty() {
            return None;
        }
        field(
            fields,
            "Sampled frames per second",
            &format!(
                "{:.3}",
                times.len() as f64 * 1000. / times.iter().sum::<f64>()
            ),
        );
        if !matches!(codec, b"jpeg" | b"mjpa" | b"mjpb" | b"mjpg") {
            return None;
        }
        let sizes = child(&table, b"stsz")?;
        let default = word(sizes, 4)?;
        let count = word(sizes, 8)?;
        let offsets = child(&table, b"stco")?;
        let groups = child(&table, b"stsc")?;
        let entries = word(groups, 4)?;
        if entries == 0 || entries > 4096 || word(groups, 8)? != 1 {
            return None;
        }
        let mut frames = vec![];
        let mut budget = 32 * 1024 * 1024;
        let mut group = 0;
        let mut encoded = 0usize;
        'chunks: for i in 0..word(offsets, 4)?.min(240) {
            if group + 1 < entries && word(groups, 8 + 12 * (group + 1))? == i + 1 {
                group += 1
            }
            if word(groups, 16 + 12 * group)? != 1 {
                return None;
            }
            let mut at = word(offsets, 8 + i * 4)?;
            let n = word(groups, 12 + 12 * group)?;
            if n == 0 {
                return None;
            }
            for _ in 0..n {
                let j = frames.len();
                if j >= times.len() || j >= count {
                    break 'chunks;
                }
                let len = if default == 0 {
                    word(sizes, 12 + j * 4)?
                } else {
                    default
                };
                encoded = encoded.checked_add(len)?;
                if encoded > data.len() {
                    return None;
                }
                let end = at.checked_add(len)?;
                if !top.iter().filter(|item| item.0 == b"mdat").any(|item| {
                    let pos = item.1.as_ptr() as usize - data.as_ptr() as usize;
                    at >= pos && end <= pos + item.1.len()
                }) {
                    return None;
                }
                if !avi::append(
                    &mut frames,
                    fields,
                    data.get(at..end)?,
                    times[j],
                    &mut budget,
                )? {
                    break 'chunks;
                }
                at = end;
            }
        }
        if frames.is_empty() {
            return None;
        }
        field(
            fields,
            "Playback",
            "Silent JPEG samples · no edit list or rotation applied",
        );
        field(
            fields,
            "Decoded seconds",
            &format!("{:.3}", frames.iter().map(|f| f.ms).sum::<f64>() / 1000.),
        );
        return Some(Plot::Animation(frames));
    }
    None
}
#[test]
fn local_jpeg_samples() {
    fn atom(name: &[u8], bytes: &[u8]) -> Vec<u8> {
        let mut out = ((bytes.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend(name);
        out.extend(bytes);
        out
    }
    let words = |v: &[u32]| v.iter().flat_map(|n| n.to_be_bytes()).collect::<Vec<_>>();
    let mut frame = std::io::Cursor::new(vec![]);
    image::RgbImage::new(4, 2)
        .write_to(&mut frame, image::ImageFormat::Jpeg)
        .unwrap();
    let jpg = frame.into_inner();
    let mut entry = vec![0; 78];
    entry.extend(atom(b"colr", b"nclx\0\x09\0\x10\0\x09\0"));
    let tables = [
        atom(b"stsd", &[words(&[0, 1]), atom(b"jpeg", &entry)].concat()),
        atom(b"stts", &words(&[0, 1, 1, 40])),
        atom(b"stsz", &words(&[0, jpg.len() as u32, 1])),
        atom(b"stsc", &words(&[0, 1, 1, 1, 1])),
        atom(b"stco", &words(&[0, 1, 8])),
    ]
    .concat();
    let media = [
        atom(b"mdhd", &words(&[0, 0, 0, 1000, 40])),
        atom(b"hdlr", b"\0\0\0\0\0\0\0\0vide"),
        atom(b"minf", &atom(b"stbl", &tables)),
    ]
    .concat();
    let mut bytes = [
        atom(b"mdat", &jpg),
        atom(b"moov", &atom(b"trak", &atom(b"mdia", &media))),
    ]
    .concat();
    let mut f = Fields::new();
    let Plot::Animation(frames) = video(&bytes, &mut f).unwrap() else {
        panic!()
    };
    assert_eq!(frames[0].ms, 40.);
    assert_eq!(f["HDR transfer"], "PQ");
    bytes[4] = 0;
    assert!(video(&bytes, &mut f).is_none());
}
