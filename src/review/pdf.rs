use super::*;
#[cfg(not(feature = "pdf-preview"))]
pub(super) fn render(_: Vec<u8>, _: usize) -> Result<(egui::ColorImage, String), String> {
    Err("PDF pages require a build with the pdf-preview feature.".into())
}
#[cfg(feature = "pdf-preview")]
pub(super) fn render(bytes: Vec<u8>, number: usize) -> Result<(egui::ColorImage, String), String> {
    use hayro::{hayro_syntax::Pdf, PixmapSettings, RenderCache};
    if !bytes.starts_with(b"%PDF-") {
        return Err("Missing PDF header".into());
    }
    let doc = Pdf::new(bytes).map_err(|_| "Cannot open this PDF")?;
    let pages = doc.pages();
    let count = pages.len();
    let page = pages
        .iter()
        .nth(number.saturating_sub(1))
        .ok_or_else(|| format!("Page {number} unavailable · {count} pages"))?;
    let (w, h) = page.render_dimensions();
    let scale = 1400. / w.max(h);
    if !(w * scale >= 1. && h * scale >= 1. && scale.is_finite()) {
        return Err("Invalid PDF page dimensions".into());
    }
    let settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let pix = hayro::render(
        page,
        &RenderCache::new(),
        &Default::default(),
        &Default::default(),
        &settings,
    );
    let size = [pix.width() as usize, pix.height() as usize];
    Ok((
        egui::ColorImage::from_rgba_premultiplied(size, pix.data_as_u8_slice()),
        format!("Page {number} of {count} · embedded fonts only"),
    ))
}
#[cfg(all(test, feature = "pdf-preview"))]
#[test]
fn page_bounds() {
    let mut doc = String::from("%PDF-1.4\n");
    let mut xref = String::from("xref\n0 4\n0000000000 65535 f \n");
    for (i, value) in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> >>",
    ]
    .iter()
    .enumerate()
    {
        xref += &format!("{:010} 00000 n \n", doc.len());
        doc += &format!("{} 0 obj\n{value}\nendobj\n", i + 1);
    }
    let offset = doc.len();
    doc += &format!("{xref}trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF\n");
    assert_eq!(
        render(doc.clone().into_bytes(), 1).unwrap().0.size,
        [1400, 700]
    );
    let strip = thumbnails(doc.clone().into_bytes(), 1, &|| false).unwrap();
    assert_eq!(strip[0].1.size, [96, 48]);
    assert!(render(doc.into_bytes(), 2).is_err());
}

#[cfg(feature = "pdf-preview")]
pub(super) fn thumbnails(
    bytes: Vec<u8>,
    first: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(usize, egui::ColorImage)>, String> {
    use hayro::{hayro_syntax::Pdf, PixmapSettings, RenderCache};
    let doc = Pdf::new(bytes).map_err(|_| "Cannot open this PDF")?;
    let mut result = vec![];
    let cache = RenderCache::new();
    for (index, page) in doc
        .pages()
        .iter()
        .enumerate()
        .skip(first.saturating_sub(1))
        .take(5)
    {
        if cancelled() {
            return Err("Page previews cancelled".into());
        }
        let (w, h) = page.render_dimensions();
        let scale = 96. / w.max(h);
        if !(scale.is_finite() && w * scale >= 1. && h * scale >= 1.) {
            continue;
        }
        let settings = PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        };
        let pix = hayro::render(
            page,
            &cache,
            &Default::default(),
            &Default::default(),
            &settings,
        );
        let image = egui::ColorImage::from_rgba_premultiplied(
            [pix.width() as usize, pix.height() as usize],
            pix.data_as_u8_slice(),
        );
        result.push((index + 1, image));
    }
    Ok(result)
}

#[cfg(all(test, not(feature = "pdf-preview")))]
#[test]
fn missing_renderer_explains_build_option() {
    assert!(render(vec![], 1).unwrap_err().contains("pdf-preview"));
}
