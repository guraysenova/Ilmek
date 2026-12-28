use super::*;
use std::io::Cursor;
fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..)?.get(..2)?.try_into().ok()?) as usize)
}
fn long(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..)?.get(..4)?.try_into().ok()?) as usize)
}

// Bound compressed output before asefile allocates or inflates cel contents.
fn validate(data: &[u8]) -> Option<()> {
    validate_cels(data, &mut Fields::new())
}
fn validate_cels(data: &[u8], fields: &mut Fields) -> Option<()> {
    scan(data, fields, &mut Vec::new())
}
fn scan(data: &[u8], fields: &mut Fields, offsets: &mut Vec<usize>) -> Option<()> {
    let frames = word(data, 6)?;
    let (w, h) = (word(data, 8)?, word(data, 10)?);
    let depth = match word(data, 12)? {
        8 => 1,
        16 => 2,
        32 => 4,
        _ => return None,
    };
    if word(data, 4)? != 0xa5e0
        || long(data, 0)? != data.len()
        || !(1..=240).contains(&frames)
        || w.min(h) == 0
        || w.max(h) > 2048
        || w * h * frames > settings::current().frame_limit() / 4
    {
        return None;
    }
    let mut rest = data.get(128..)?;
    let mut budget = settings::current().frame_limit();
    let mut layers = 0;
    let mut chunks = 0;
    for frame in 0..frames {
        let len = long(rest, 0)?;
        let header = rest.get(..len)?;
        if word(header, 4)? != 0xf1fa {
            return None;
        }
        let mut body = header.get(16..)?;
        let count = match long(header, 12)? {
            0 => word(header, 6)?,
            x => x,
        };
        if count > 16384 {
            return None;
        }
        for _ in 0..count {
            chunks += 1;
            if chunks > 16384 {
                return None;
            }
            let n = long(body, 0)?;
            let chunk = body.get(..n)?;
            let info = chunk.get(6..)?;
            match word(chunk, 4)? {
                0x2004 => {
                    offsets.push(data.len() - body.len() + 6);
                    layers += 1;
                    if layers > 256 || word(info, 2)? > 1 || word(info, 4)? > 32 {
                        return None;
                    }
                }
                0x2005 => {
                    if word(info, 0)? >= layers {
                        return None;
                    }
                    match word(info, 7)? {
                        1 if word(info, 16)? < frame => {}
                        kind @ (0 | 2) => {
                            let pixels = word(info, 16)?.checked_mul(word(info, 18)?)?;
                            if fields.len() < 1024 {
                                formats::field(
                                    fields,
                                    &format!(
                                        "Cel · layer {} · frame {}",
                                        word(info, 0)?,
                                        frame + 1
                                    ),
                                    &format!(
                                        "{} × {} · {:x}",
                                        word(info, 16)?,
                                        word(info, 18)?,
                                        Sha256::digest(info)
                                    ),
                                );
                            }
                            if pixels == 0 {
                                return None;
                            }
                            let size = pixels.checked_mul(depth)?;
                            budget = budget.checked_sub(size)?;
                            let payload = info.get(20..)?;
                            if kind == 0 {
                                if payload.len() != size {
                                    return None;
                                }
                            } else {
                                let mut reader =
                                    flate2::read::ZlibDecoder::new(payload).take(size as u64 + 1);
                                if std::io::copy(&mut reader, &mut std::io::sink()).ok()?
                                    != size as u64
                                {
                                    return None;
                                }
                            }
                        }
                        _ => return None,
                    }
                }
                0x2019 if long(info, 0)? <= 4096 && long(info, 8)? < 4096 => {}
                0x2018 if word(info, 0)? <= 1024 => {}
                0x2022 if long(info, 0)? <= 1024 => {}
                0x2020 if long(info, 0)? & !3 == 0 => {}
                4 | 17 | 0x2006 | 0x2007 => {}
                _ => return None,
            }
            body = body.get(n..)?;
        }
        if !body.is_empty() {
            return None;
        }
        rest = rest.get(len..)?;
    }
    rest.is_empty().then_some(())
}
pub(super) fn decode(data: &[u8], fields: &mut Fields) -> Option<plot::Plot> {
    validate_cels(data, fields)?;
    let file = asefile::AsepriteFile::read(Cursor::new(data)).ok()?;
    fields.insert(
        "Canvas".into(),
        format!(
            "{} × {} · {:?}",
            file.width(),
            file.height(),
            file.pixel_format()
        ),
    );
    if let Some(palette) = file.palette() {
        for i in 0..palette.num_colors().min(512) {
            if let Some(c) = palette.color(i) {
                fields.insert(
                    format!("Palette {i:03}"),
                    format!("{:?} {}", c.raw_rgba8(), c.name().unwrap_or("")),
                );
            }
        }
    }
    for (i, slice) in file.slices().iter().take(256).enumerate() {
        formats::field(
            fields,
            &format!("Slice {i:03}"),
            &format!("{} · {} keys", slice.name, slice.keys.len()),
        );
    }
    let mut names = BTreeMap::new();
    for layer in file.layers() {
        let n = names.entry(layer.name().to_owned()).or_insert(0);
        *n += 1;
        formats::field(
            fields,
            &format!("Layer order · {} #{}", layer.name(), n),
            &layer.id().to_string(),
        );
        if let Some(parent) = layer.parent() {
            fields.insert(
                format!("Parent {:03}", layer.id()),
                format!("{} · {}", parent.id(), parent.name()),
            );
        }
        fields.insert(
            format!("Layer {:03}", layer.id()),
            format!(
                "{} · {} · opacity {} · {:?}",
                layer.name(),
                if layer.is_visible() {
                    "Visible"
                } else {
                    "Hidden"
                },
                layer.opacity(),
                layer.blend_mode()
            ),
        );
    }
    for id in 0..file.num_tags().min(1024) {
        let tag = file.tag(id);
        fields.insert(
            format!("Tag · {}", tag.name()),
            format!(
                "{}–{} · {:?}",
                tag.from_frame() + 1,
                tag.to_frame() + 1,
                tag.animation_direction()
            ),
        );
    }
    let mut frames = vec![];
    for i in 0..file.num_frames() {
        let f = file.frame(i);
        let img = f.image();
        let ms = f.duration() as f64;
        fields.insert(
            format!("Frame {:03}", i + 1),
            format!("{ms} ms · {:x}", Sha256::digest(img.as_raw())),
        );
        frames.push(animation::Frame {
            pixels: std::sync::Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                [file.width(), file.height()],
                img.as_raw(),
            )),
            ms,
        });
    }
    Some(plot::Plot::Animation(frames))
}
#[test]
fn invalid_size() {
    let mut data = vec![0; 128];
    data[4..6].copy_from_slice(&0xa5e0u16.to_le_bytes());
    assert!(validate(&data).is_none());
}

#[test]
fn one_pixel_layer() {
    let mut data = vec![0; 128];
    data[4..6].copy_from_slice(&0xa5e0u16.to_le_bytes());
    data[6] = 1;
    data[8] = 1;
    data[10] = 1;
    data[12] = 32;
    data[14] = 1;
    let mut frame = vec![0; 16];
    frame[4..6].copy_from_slice(&0xf1fau16.to_le_bytes());
    frame[6] = 3;
    frame[8] = 75;
    frame[12] = 3;
    let mut layer = vec![0; 19];
    layer[0] = 1;
    layer[12] = 255;
    layer[16] = 1;
    layer[18] = b'A';
    let mut cel = vec![0; 20];
    cel[6] = 255;
    cel[16] = 1;
    cel[18] = 1;
    cel.extend([255, 0, 0, 255]);
    let mut tag = vec![0; 29];
    tag[0] = 1;
    tag[27] = 4;
    tag.extend(b"Idle");
    for (id, bytes) in [(0x2004u16, layer), (0x2005, cel), (0x2018, tag)] {
        frame.extend(((6 + bytes.len()) as u32).to_le_bytes());
        frame.extend(id.to_le_bytes());
        frame.extend(bytes)
    }
    let len = frame.len() as u32;
    frame[..4].copy_from_slice(&len.to_le_bytes());
    data.extend(frame);
    let len = data.len() as u32;
    data[..4].copy_from_slice(&len.to_le_bytes());
    let mut fields = Fields::new();
    let plot::Plot::Animation(frames) = decode(&data, &mut fields).unwrap() else {
        panic!()
    };
    assert_eq!(frames[0].pixels.pixels[0], Color32::RED);
    assert_eq!(frames[0].ms, 75.);
    assert_eq!(isolate(&data, 0).unwrap()[0].pixels.pixels[0], Color32::RED);
    let hidden = visible(&data, &BTreeMap::from([(0, false)]), &|| false).unwrap();
    assert_eq!(hidden[0].pixels.pixels[0].a(), 0);
    assert_eq!(isolate(&data, 0).unwrap()[0].pixels.pixels[0], Color32::RED);
    assert!(fields["Layer 000"].starts_with("A"));
    assert!(fields["Tag · Idle"].starts_with("1–1"));
    assert!(fields["Cel · layer 0 · frame 1"].starts_with("1 × 1"));
}

pub(super) fn isolate(data: &[u8], id: u32) -> Option<Vec<animation::Frame>> {
    validate(data)?;
    let file = asefile::AsepriteFile::read(Cursor::new(data)).ok()?;
    let layer = file.layers().find(|l| l.id() == id)?;
    let mut frames = vec![];
    for i in 0..file.num_frames() {
        let img = layer.frame(i).image();
        frames.push(animation::Frame {
            pixels: std::sync::Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            )),
            ms: file.frame(i).duration() as f64,
        });
    }
    Some(frames)
}

// Override only visibility bits in a validated, private preview buffer.
// Let asefile apply its usual group, blend, opacity and linked cel rules.
pub(super) fn visible(
    data: &[u8],
    changes: &BTreeMap<u32, bool>,
    cancelled: &dyn Fn() -> bool,
) -> Option<Vec<animation::Frame>> {
    let mut offsets = Vec::new();
    scan(data, &mut Fields::new(), &mut offsets)?;
    let mut copy = data.to_vec();
    for (&id, &on) in changes {
        if let Some(&position) = offsets.get(id as usize) {
            copy[position] = (copy[position] & !1) | u8::from(on);
        }
    }
    let file = asefile::AsepriteFile::read(Cursor::new(copy)).ok()?;
    let mut frames = vec![];
    for i in 0..file.num_frames() {
        if cancelled() {
            return None;
        }
        let frame = file.frame(i);
        frames.push(animation::Frame {
            pixels: std::sync::Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                [file.width(), file.height()],
                frame.image().as_raw(),
            )),
            ms: frame.duration() as f64,
        });
    }
    Some(frames)
}
