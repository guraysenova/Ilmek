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
