use super::*;
use formats::field;
use quick_xml::{events::Event, Reader};
fn manifest(data: &[u8], krita: bool, fields: &mut Fields, want: Option<u32>) -> Option<String> {
    let xml = composite::member(
        data,
        if krita { b"maindoc.xml" } else { b"stack.xml" },
        2 * 1024 * 1024,
    )?;
    let mut reader = Reader::from_reader(xml.as_slice());
    let mut depth = 0usize;
    let mut count = 0;
    let mut names = BTreeMap::new();
    for _ in 0..32000 {
        let event = reader.read_event().ok()?;
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                let name = tag.local_name();
                if name.as_ref() == b"layer" || name.as_ref() == b"stack" {
                    let mut parts = vec![];
                    let mut src = None;
                    for attr in tag.attributes().take(40).flatten() {
                        let key = std::str::from_utf8(attr.key.as_ref()).ok()?;
                        let value = std::str::from_utf8(&attr.value).ok()?;
                        if value.len() > 256 {
                            continue;
                        }
                        if key == "name" && want.is_none() {
                            let n = names.entry(value.to_owned()).or_insert(0);
                            *n += 1;
                            field(
                                fields,
                                &format!("Layer order · {value} #{}", n),
                                &count.to_string(),
                            );
                        }
                        if key == "src" {
                            src = Some(value.to_owned())
                        }
                        if matches!(
                            key,
                            "x" | "y"
                                | "width"
                                | "height"
                                | "w"
                                | "h"
                                | "name"
                                | "visibility"
                                | "visible"
                                | "opacity"
                                | "composite-op"
                                | "compositeop"
                                | "filename"
                                | "nodetype"
                                | "src"
                        ) {
                            parts.push(format!("{key}={value}"))
                        }
                    }
                    if let Some(path) = src {
                        if want == Some(count) {
                            return Some(path);
                        }
                        if let Some(details) = fields.get(&format!("Entry · {path}")) {
                            parts.push(details.clone())
                        }
                    }
                    let kind = if !krita && name.as_ref() == b"layer" {
                        "Layer"
                    } else {
                        "Group or layer"
                    };
                    field(
                        fields,
                        &format!("{kind} {count:03}"),
                        &format!("Depth {depth} · {}", parts.join(" · ")),
                    );
                    count += 1;
                    if count > 512 {
                        return None;
                    }
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                    if depth > 64 {
                        return None;
                    }
                }
            }
            Event::End(_) => depth = depth.checked_sub(1)?,
            Event::Eof => break,
            _ => {}
        }
    }
    field(fields, "Layer and group records", &count.to_string());
    None
}
pub(super) fn inspect(data: &[u8], krita: bool, fields: &mut Fields) -> Option<plot::Plot> {
    manifest(data, krita, fields, None);
    Some(plot::Plot::Animation(frame(composite::png(data)?)?))
}
fn frame(bytes: Vec<u8>) -> Option<Vec<animation::Frame>> {
    let (img, _) = images::decode_format(bytes, false).ok()?;
    Some(vec![animation::Frame {
        pixels: std::sync::Arc::new(img),
        ms: 0.,
    }])
}
pub(super) fn isolate(data: &[u8], id: u32) -> Option<Vec<animation::Frame>> {
    let path = manifest(data, false, &mut Fields::new(), Some(id))?;
    let bytes = composite::member(data, path.as_bytes(), 16 * 1024 * 1024)?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    frame(bytes)
}

// PDN3 places a UTF-8 XML header before a serialized .NET object graph.
// Only read the thumbnail and scalar dimensions. Never deserialize the body.
pub(super) fn paint_net(data: &[u8], fields: &mut Fields) -> Option<plot::Plot> {
    let d = data.strip_prefix(b"PDN3")?;
    let n = u32::from_le_bytes([*d.first()?, *d.get(1)?, *d.get(2)?, 0]) as usize;
    if n > 2 * 1024 * 1024 {
        return None;
    }
    let mut xml = Reader::from_reader(d.get(3..3 + n)?);
    for _ in 0..256 {
        match xml.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.name();
                for attr in e.attributes().take(32) {
                    let attr = attr.ok()?;
                    match (name.as_ref(), attr.key.as_ref()) {
                        (b"pdnImage", b"width" | b"height" | b"layers") => {
                            let v = std::str::from_utf8(&attr.value).ok()?.parse::<u32>().ok()?;
                            field(
                                fields,
                                &format!(
                                    "Paint.NET {}",
                                    std::str::from_utf8(attr.key.as_ref()).ok()?
                                ),
                                &v.to_string(),
                            );
                        }
                        (b"thumb", b"png") => {
                            let bytes = scene::base64(std::str::from_utf8(&attr.value).ok()?)?;
                            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                                return None;
                            }
                            for dim in bytes.get(16..24)?.chunks_exact(4) {
                                if !(1..=1024).contains(&u32::from_be_bytes(dim.try_into().ok()?)) {
                                    return None;
                                }
                            }
                            field(fields, "Paint.NET preview", "Saved PNG thumbnail only");
                            return Some(plot::Plot::Animation(frame(bytes)?));
                        }
                        _ => {}
                    }
                }
            }
            Event::DocType(_) | Event::Eof => return None,
            _ => {}
        }
    }
    None
}

#[test]
fn paint_net_only_reads_header() {
    let xml=br#"<pdnImage width="128" layers="3"><thumb png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="/></pdnImage>"#;
    let mut data = b"PDN3".to_vec();
    data.extend([xml.len() as u8, 0, 0]);
    data.extend(xml);
    data.extend(b"opaque payload");
    let mut f = Fields::new();
    assert!(paint_net(&data, &mut f).is_some());
    assert_eq!(f["Paint.NET layers"], "3");
    data[6] = 255;
    assert!(paint_net(&data, &mut f).is_none());
}
