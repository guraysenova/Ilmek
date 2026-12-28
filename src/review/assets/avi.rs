//! In-memory AVI reader for self-contained JPEG frames and optional PCM streams.
use super::*;
use formats::field;
use std::{io::Cursor, sync::Arc};
fn long(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..)?.get(..4)?.try_into().ok()?) as usize)
}
fn chunk<'a>(data: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let id = data.get(..4)?;
    let n = long(data, 4)?;
    let rest = data.get(8..)?;
    let payload = rest.get(..n)?;
    *data = rest.get(n.checked_add(n % 2)?..)?;
    Some((id, payload))
}
fn list<'a>(data: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
    let mut rest = data;
    for _ in 0..4096 {
        let (id, payload) = chunk(&mut rest)?;
        if id == b"LIST" && payload.starts_with(kind) {
            return payload.get(4..);
        }
    }
    None
}
pub(super) fn decode(data: &[u8], fields: &mut Fields) -> Option<plot::Plot> {
    let mut all = data;
    let (id, riff) = chunk(&mut all)?;
    if id != b"RIFF" || !riff.starts_with(b"AVI ") {
        return None;
    }
    let rest = riff.get(4..)?;
    let mut hdrl = list(rest, b"hdrl")?;
    let mut movie = list(rest, b"movi")?;
    let mut frame_ms = 0.;
    let mut count = 0;
    for _ in 0..256 {
        if hdrl.is_empty() {
            break;
        }
        let (id, item) = chunk(&mut hdrl)?;
        if id == b"avih" {
            frame_ms = long(item, 0)? as f64 / 1000.;
            count = long(item, 16)?
        }
    }
    if !(1.0..=60000.).contains(&frame_ms) {
        return None;
    }
    field(fields, "Container", "AVI · JPEG video");
    for (id, fmt) in tracks(rest) {
        field(
            fields,
            &format!("AVI PCM · {id:02}"),
            &format!("{} Hz · {} ch · {} bit", long(fmt, 4)?, fmt[2], fmt[14]),
        );
    }
    field(fields, "Declared frames", &count.to_string());
    field(
        fields,
        "Frames per second",
        &format!("{:.3}", 1000. / frame_ms),
    );
    field(fields, "Codec", "Motion JPEG");
    field(
        fields,
        "Container bitrate",
        &format!(
            "{:.1} kb/s",
            data.len() as f64 * 8. / (count.max(1) as f64 * frame_ms)
        ),
    );
    let mut frames = vec![];
    let mut budget = settings::current().frame_limit();
    for _ in 0..5000 {
        if movie.is_empty() || frames.len() == 240 {
            break;
        }
        let (id, item) = chunk(&mut movie)?;
        if id != b"00dc" && id != b"00db" {
            continue;
        }
        if !append(&mut frames, fields, item, frame_ms, &mut budget)? {
            break;
        }
    }
    field(
        fields,
        "Decoded seconds",
        &format!("{:.3}", frames.len() as f64 * frame_ms / 1000.),
    );
    if frames.len() != count {
        field(
            fields,
            "Partial video",
            &format!("{} decoded frames", frames.len()),
        )
    }
    (!frames.is_empty()).then_some(plot::Plot::Animation(frames))
}
#[test]
fn video_timing() {
    fn pack(id: &[u8], data: &[u8]) -> Vec<u8> {
        let mut bytes = id.to_vec();
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        if data.len() % 2 == 1 {
            bytes.push(0)
        }
        bytes
    }
    let mut header = [0; 56];
    header[..4].copy_from_slice(&40000u32.to_le_bytes());
    header[16] = 2;
    let mut body = b"AVI ".to_vec();
    let mut hdrl = b"hdrl".to_vec();
    hdrl.extend(pack(b"avih", &header));
    hdrl.extend(pack(b"LIST", b"strl"));
    let mut audio = b"strl".to_vec();
    audio.extend(pack(b"strh", b"auds"));
    audio.extend(pack(
        b"strf",
        &[1, 0, 1, 0, 64, 31, 0, 0, 128, 62, 0, 0, 2, 0, 16, 0],
    ));
    hdrl.extend(pack(b"LIST", &audio));
    body.extend(pack(b"LIST", &hdrl));
    let mut movi = b"movi".to_vec();
    for v in [0u8, 255] {
        let mut frame = Cursor::new(vec![]);
        image::RgbImage::from_pixel(4, 2, image::Rgb([v, 0, 0]))
            .write_to(&mut frame, image::ImageFormat::Jpeg)
            .unwrap();
        movi.extend(pack(b"00dc", frame.get_ref()));
    }
    movi.extend(pack(b"01wb", &[0, 0, 1, 0]));
    body.extend(pack(b"LIST", &movi));
    let clip = pack(b"RIFF", &body);
    let plot::Plot::Animation(f) = decode(&clip, &mut Fields::new()).unwrap() else {
        panic!()
    };
    assert_eq!(&wave(&clip, 1).unwrap()[44..], &[0, 0, 1, 0]);
    assert!(wave(&clip, 0).is_none());
    assert_eq!(f.len(), 2);
    assert_eq!(f[1].ms, 40.);
    assert_ne!(f[0].pixels.pixels, f[1].pixels.pixels);
    assert!(decode(&clip[..clip.len() - 10], &mut Fields::new()).is_none())
}

pub(super) fn ranges(sides: &mut [Asset; 2]) {
    let [a, b] = sides;
    if !a.fields.contains_key("Video dimensions") || !b.fields.contains_key("Video dimensions") {
        return;
    }
    let (plot::Plot::Animation(left), plot::Plot::Animation(right)) = (&a.plot, &b.plot) else {
        return;
    };
    let mut i = 0;
    let mut j = 0;
    let mut t = 0.;
    let mut l = 0.;
    let mut r = 0.;
    let mut intervals = vec![];
    while i < left.len() || j < right.len() {
        if i < left.len() && l <= t {
            l += left[i].ms
        }
        if j < right.len() && r <= t {
            r += right[j].ms
        }
        let end = if i == left.len() {
            r
        } else if j == right.len() {
            l
        } else {
            f64::min(l, r)
        };
        if end <= t || !end.is_finite() {
            break;
        }
        if i >= left.len()
            || j >= right.len()
            || left[i].pixels.size != right[j].pixels.size
            || a.fields.get(&format!("Frame {:03}", i + 1))
                != b.fields.get(&format!("Frame {:03}", j + 1))
        {
            match intervals.last_mut() {
                Some((_, last)) if *last == t => *last = end,
                _ => intervals.push((t, end)),
            }
        }
        if l <= end && i < left.len() {
            i += 1
        }
        if r <= end && j < right.len() {
            j += 1
        }
        t = end;
    }
    for (n, (start, end)) in intervals.into_iter().enumerate() {
        field(
            &mut b.fields,
            &format!("Changed video interval {n:03}"),
            &format!("{start:.2}–{end:.2} ms"),
        );
    }
}
#[test]
fn time_aligned_changes() {
    let mut pair = [Asset::default(), Asset::default()];
    for (side, ms) in pair.iter_mut().zip([40., 50.]) {
        field(&mut side.fields, "Video dimensions", "1x1");
        let mut frames = vec![];
        for id in 1..=2 {
            field(&mut side.fields, &format!("Frame {id:03}"), &id.to_string());
            frames.push(animation::Frame {
                pixels: Arc::new(egui::ColorImage::new([1, 1], Color32::WHITE)),
                ms,
            });
        }
        side.plot = plot::Plot::Animation(frames);
    }
    ranges(&mut pair);
    assert_eq!(
        pair[1].fields["Changed video interval 000"],
        "40.00–50.00 ms"
    );
    assert_eq!(
        pair[1].fields["Changed video interval 001"],
        "80.00–100.00 ms"
    );
}

pub(super) fn append(
    frames: &mut Vec<animation::Frame>,
    fields: &mut Fields,
    item: &[u8],
    frame_ms: f64,
    budget: &mut usize,
) -> Option<bool> {
    if !item.starts_with(b"\xff\xd8") || !(1.0..=60000.0).contains(&frame_ms) {
        return None;
    }
    append_image(
        frames,
        fields,
        item,
        frame_ms,
        budget,
        image::ImageFormat::Jpeg,
    )
}
pub(super) fn append_image(
    frames: &mut Vec<animation::Frame>,
    fields: &mut Fields,
    item: &[u8],
    frame_ms: f64,
    budget: &mut usize,
    format: image::ImageFormat,
) -> Option<bool> {
    if !(1.0..=60000.).contains(&frame_ms) {
        return None;
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(item), format);
    let mut limits = image::Limits::default();
    limits.max_image_height = Some(2048);
    limits.max_image_width = Some(2048);
    limits.max_alloc = Some(settings::current().raster_limit().min(32 * 1024 * 1024));
    reader.limits(limits);
    let frame = reader.decode().ok()?.to_rgba8();
    if frame.len() > *budget {
        return Some(false);
    }
    *budget -= frame.len();
    let size = [frame.width() as usize, frame.height() as usize];
    if frames.is_empty() {
        field(
            fields,
            "Video dimensions",
            &format!("{} × {}", size[0], size[1]),
        );
    }
    field(
        fields,
        &format!("Frame {:03}", frames.len() + 1),
        &format!("{:x}", Sha256::digest(frame.as_raw())),
    );
    if !frames.is_empty()
        && fields.get(&format!("Frame {:03}", frames.len()))
            == fields.get(&format!("Frame {:03}", frames.len() + 1))
    {
        field(
            fields,
            &format!("Repeated frame {:03}", frames.len() + 1),
            "Identical to preceding decoded frame",
        )
    }
    frames.push(animation::Frame {
        pixels: Arc::new(egui::ColorImage::from_rgba_unmultiplied(size, &frame)),
        ms: frame_ms,
    });
    Some(true)
}

fn tracks(rest: &[u8]) -> Vec<(usize, &[u8])> {
    let Some(mut headers) = list(rest, b"hdrl") else {
        return vec![];
    };
    let mut result = vec![];
    let mut index = 0;
    for _ in 0..256 {
        let Some((id, item)) = chunk(&mut headers) else {
            break;
        };
        if id != b"LIST" || !item.starts_with(b"strl") {
            continue;
        }
        let mut stream = &item[4..];
        let mut audio = false;
        for _ in 0..64 {
            let Some((kind, value)) = chunk(&mut stream) else {
                break;
            };
            if kind == b"strh" {
                audio = value.starts_with(b"auds")
            }
            if audio
                && kind == b"strf"
                && value.len() >= 16
                && value[..2] == [1, 0]
                && matches!(value[2], 1 | 2)
                && value[3] == 0
                && matches!(value[14], 8 | 16 | 24 | 32)
                && value[15] == 0
            {
                let align = value[2] * (value[14] / 8);
                let rate = long(value, 4).unwrap_or(0);
                if (8000..=192000).contains(&rate)
                    && value[12..14] == [align, 0]
                    && long(value, 8) == Some(rate * usize::from(align))
                {
                    result.push((index, &value[..16]));
                }
                break;
            }
        }
        index += 1;
        if index >= 100 || result.len() >= 8 {
            break;
        }
    }
    result
}

#[cfg(any(test, feature = "audio-output"))]
pub(super) fn wave(data: &[u8], index: usize) -> Option<Vec<u8>> {
    let mut all = data;
    let (id, riff) = chunk(&mut all)?;
    if id != b"RIFF" || !riff.starts_with(b"AVI ") {
        return None;
    }
    let rest = &riff[4..];
    let (_, fmt) = tracks(rest).into_iter().find(|t| t.0 == index)?;
    let mut movie = list(rest, b"movi")?;
    let tag = format!("{index:02}wb");
    let mut wave = b"RIFF0000WAVEfmt ".to_vec();
    wave.extend(16u32.to_le_bytes());
    wave.extend(fmt);
    wave.extend(b"data0000");
    for _ in 0..32768 {
        if movie.is_empty() {
            break;
        }
        let (id, payload) = chunk(&mut movie)?;
        if id == tag.as_bytes() {
            if wave.len() + payload.len() > 8 * 1024 * 1024 {
                return None;
            }
            wave.extend(payload);
        }
    }
    let n = wave.len() - 44;
    if !movie.is_empty() || n == 0 || n % usize::from(fmt[12]) != 0 {
        return None;
    }
    if n % 2 == 1 {
        wave.push(0);
    }
    let size = (wave.len() - 8) as u32;
    wave[4..8].copy_from_slice(&size.to_le_bytes());
    wave[40..44].copy_from_slice(&(n as u32).to_le_bytes());
    Some(wave)
}
