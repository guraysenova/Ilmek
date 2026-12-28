use super::*;
use resvg::{tiny_skia, usvg};

pub(super) fn render(bytes: &[u8]) -> Result<(egui::ColorImage, String), String> {
    const MAX: usize = 2 * 1024 * 1024;
    let mut inflated = Vec::new();
    let data = if bytes.starts_with(&[31, 139]) {
        flate2::read::GzDecoder::new(bytes)
            .take(MAX as u64 + 1)
            .read_to_end(&mut inflated)
            .map_err(|_| "Invalid compressed SVG")?;
        inflated.as_slice()
    } else {
        bytes
    };
    if data.len() > MAX {
        return Err("SVG exceeds 2 MiB after decompression".into());
    }
    let text = std::str::from_utf8(data).map_err(|_| "SVG requires UTF-8")?;
    if text.contains("<!ENTITY") || text.contains("<!DOCTYPE") {
        return Err("SVG document types and entities are disabled".into());
    }
    bounded_instances(data).ok_or("Invalid SVG structure or excessive local references")?;
    let mut resolvers = usvg::Resolvers::default();
    resolvers.image_href.resolve_data = Box::new(|_, _, _, _| None);
    resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_str(text, &Default::default(), &resolvers)
        .map_err(|_| "Cannot read SVG paths")?;
    let size = tree.size();
    let scale = 1600. / size.width().max(size.height());
    if !scale.is_finite() {
        return Err("Invalid SVG size".into());
    }
    let w = (size.width() * scale).round().clamp(1., 1600.) as u32;
    let h = (size.height() * scale).round().clamp(1., 1600.) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or("Invalid SVG bounds")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok((
        egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data()),
        format!("{} × {} · vector shapes only", size.width(), size.height()),
    ))
}
#[test]
fn shapes_only() {
    let (img,_)=render(br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="5"><rect width="5" height="5" fill="red"/></svg>"#).unwrap();
    assert_eq!(img.size, [1600, 800]);
    assert_eq!(img[(5, 5)], Color32::RED);
    assert_eq!(img[(1599, 0)], Color32::TRANSPARENT);
    assert!(render(b"<!DOCTYPE svg><svg/>").is_err());
}

// Check repeated <use> expansion before building the renderer's scene tree.
// Every copy pays for the referenced subtree, including nested instances.
fn bounded_instances(data: &[u8]) -> Option<()> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_reader(data);
    let mut children = vec![Vec::<usize>::new()];
    let mut stack = vec![0usize];
    let mut ids = BTreeMap::new();
    let mut links = Vec::new();
    for _ in 0..100_000 {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Start(node) | Event::Empty(node) => {
                if stack.len() > 96 || children.len() > 32768 {
                    return None;
                }
                let id = children.len();
                children[*stack.last()?].push(id);
                children.push(vec![]);
                let instance = node.local_name().as_ref() == b"use";
                for (n, a) in node.attributes().enumerate() {
                    if n >= 128 {
                        return None;
                    }
                    let a = a.ok()?;
                    match a.key.local_name().as_ref() {
                        b"id" => {
                            if a.value.len() > 512 {
                                return None;
                            }
                            if ids
                                .insert(
                                    a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                        .ok()?
                                        .into_owned(),
                                    id,
                                )
                                .is_some()
                            {
                                return None;
                            }
                        }
                        b"href" if instance => {
                            if a.value.len() > 513 || links.len() >= 4096 {
                                return None;
                            }
                            let href = a
                                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                .ok()?;
                            links.push((id, href.strip_prefix('#')?.to_owned()));
                        }
                        _ => (),
                    }
                }
                if matches!(event, Event::Start(_)) {
                    stack.push(id)
                }
            }
            Event::End(_) => {
                stack.pop()?;
                if stack.is_empty() {
                    return None;
                }
            }
            Event::DocType(_) => return None,
            Event::Eof if stack.len() == 1 => {
                for (node, target) in links {
                    if let Some(&child) = ids.get(&target) {
                        children[node].push(child)
                    }
                }
                fn visit(
                    i: usize,
                    children: &[Vec<usize>],
                    active: &mut [bool],
                    depth: usize,
                    budget: &mut usize,
                ) -> Option<()> {
                    if depth > 96 || active[i] {
                        return None;
                    }
                    *budget = budget.checked_sub(1)?;
                    active[i] = true;
                    for &child in &children[i] {
                        visit(child, children, active, depth + 1, budget)?;
                    }
                    active[i] = false;
                    Some(())
                }
                return visit(
                    0,
                    &children,
                    &mut vec![false; children.len()],
                    0,
                    &mut 65536,
                );
            }
            Event::Eof => return None,
            _ => (),
        }
    }
    None
}

#[test]
fn local_instances_have_depth_and_expansion_limits() {
    assert!(bounded_instances(br##"<svg><use href="#a"/><g id="a"><path/></g></svg>"##).is_some());
    for bad in [
        br##"<svg><use id="a" href="#a"/></svg>"##.as_slice(),
        br##"<svg><g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g></svg>"##,
        br#"<svg><use href="file:///private/file.svg"/></svg>"#,
    ] {
        assert!(bounded_instances(bad).is_none())
    }
    let mut copies = String::from("<svg><g id='g0'/>");
    for i in 1..18 {
        copies.push_str(&format!(
            "<g id='g{i}'><use href='#g{}'/><use href='#g{}'/></g>",
            i - 1,
            i - 1
        ));
    }
    copies.push_str("</svg>");
    assert!(bounded_instances(copies.as_bytes()).is_none());
}
#[test]
fn compressed_vector_output_is_capped() {
    use std::io::Write;
    let mut stream = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    stream.write_all(&vec![b' '; 2 * 1024 * 1024 + 1]).unwrap();
    assert!(render(&stream.finish().unwrap())
        .err()
        .is_some_and(|e| e.contains("decompression")));
}
