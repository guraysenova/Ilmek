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
