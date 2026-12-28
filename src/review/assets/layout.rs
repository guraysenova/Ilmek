//! Inert layout sketches. Only numeric sizes and literal colors enter the painter.
use super::*;
#[derive(Clone, Default, PartialEq)]
pub(super) struct Block {
    pub label: String,
    pub depth: usize,
    pub width: Option<f32>,
    pub height: Option<f32>,
    ink: Option<Color32>,
    paper: Option<Color32>,
    bold: bool,
}
pub(super) fn dimension(raw: &str) -> Option<f32> {
    raw.trim()
        .trim_end_matches("px")
        .trim_end_matches("dp")
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0. && *n <= 4096.)
}
fn color(s: &str) -> Option<Color32> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}
pub(super) fn readable_ink(paper: Color32, preferred: Color32) -> Color32 {
    fn luminance(color: Color32) -> f32 {
        let c = egui::Rgba::from(color);
        0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
    }
    let bg = luminance(paper) + 0.05;
    let fg = luminance(preferred) + 0.05;
    if bg.max(fg) / bg.min(fg) >= 4.5 {
        preferred
    } else if bg / 0.05 > 1.05 / bg {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}
#[test]
fn swatches_use_readable_ink() {
    for gray in 0..=255 {
        let bg = Color32::from_gray(gray);
        let ink = readable_ink(bg, bg);
        let light = egui::Rgba::from(bg).r() + 0.05;
        let dark = egui::Rgba::from(ink).r() + 0.05;
        assert!(light.max(dark) / light.min(dark) >= 4.5);
    }
    assert_eq!(readable_ink(Color32::RED, Color32::WHITE), Color32::BLACK);
    assert_eq!(readable_ink(Color32::BLUE, Color32::BLACK), Color32::WHITE);
    assert_eq!(
        readable_ink(Color32::BLACK, Color32::YELLOW),
        Color32::YELLOW
    );
}
impl Block {
    pub(super) fn swatch(label: &str, paper: Color32) -> Self {
        let ink = readable_ink(paper, Color32::WHITE);
        Self {
            label: label.chars().take(256).collect(),
            ink: Some(ink),
            paper: Some(paper),
            ..Default::default()
        }
    }
    pub(super) fn html(tag: &str, label: &str, depth: usize) -> Self {
        let mut block = Self {
            label: label.chars().take(256).collect(),
            depth,
            bold: tag.starts_with(['h', 'b'])
                && matches!(
                    tag.split_whitespace().next(),
                    Some("h1" | "h2" | "h3" | "b")
                ),
            ..Default::default()
        };
        let Some((_, value)) = tag.split_once("style=") else {
            return block;
        };
        let Some(quote @ ('\'' | '"')) = value.chars().next() else {
            return block;
        };
        let Some((style, _)) = value[1..].split_once(quote) else {
            return block;
        };
        for item in style.split(';').take(32) {
            let Some((name, v)) = item.split_once(':') else {
                continue;
            };
            match name.trim() {
                "color" => block.ink = color(v.trim()),
                "background-color" | "background" => block.paper = color(v.trim()),
                "font-weight" => block.bold = matches!(v.trim(), "bold" | "700" | "800" | "900"),
                "width" => block.width = dimension(v),
                "height" => block.height = dimension(v),
                _ => {}
            }
        }
        block
    }
}

pub(super) fn draw(ui: &mut Ui, sides: &[Asset; 2]) {
    if sides.iter().all(|s| s.blocks.is_empty()) {
        return;
    }
    ui.collapsing("Static layout comparison",|ui|{
        ui.weak("Source order, indentation and approximate sizes. HTML includes simple inline colors. ≠ marks a changed block.");
        comparison(ui,only_present(sides.each_ref().map(|s|!s.blocks.is_empty())),|col,i|{
            col.strong(["Before","After"][i]);
            ScrollArea::vertical().id_salt(("static layout",i)).max_height(280.).show(col,|ui|{
                for (j,block) in sides[i].blocks.iter().enumerate(){
                    let changed=sides[1-i].blocks.get(j)!=Some(block);
                    let width=ui.available_width().max(1.);
                    let indent=(block.depth as f32*8.).min(width*0.4);
                    let (row,response)=ui.allocate_exact_size(egui::vec2(width,block.height.unwrap_or(28.).clamp(20.,120.)),egui::Sense::hover());
                    if !ui.is_rect_visible(row){continue}
                    let rect=egui::Rect::from_min_size(row.min+egui::vec2(indent,0.),egui::vec2(block.width.unwrap_or(width).max(12.).min(width-indent),row.height()));
                    let bg=block.paper.unwrap_or(ui.visuals().extreme_bg_color);
                    let ink=readable_ink(bg,block.ink.unwrap_or(ui.visuals().text_color()));
                    let painter=ui.painter_at(rect);
                    painter.rect_filled(rect,3.,bg);
                    if changed{painter.rect_stroke(rect,3.,(1.,interface::accent(ui)),egui::StrokeKind::Inside);}
                    let font=if block.bold{16.}else{13.};
                    let label=format!("{}{}",if changed{"≠ "}else{""},block.label);
                    painter.text(rect.left_center()+egui::vec2(5.,0.),egui::Align2::LEFT_CENTER,&label,egui::FontId::proportional(font),ink);
                    response.on_hover_text(label);
                }
            });
        })
    });
}

#[test]
fn literal_styles_only() {
    let b = Block::html(
        "p style='color:#fedd00; background:url(file:///secret);height:32px;width:NaN'",
        "demo",
        1,
    );
    assert_eq!(b.ink, Some(Color32::from_rgb(254, 221, 0)));
    assert_eq!(b.height, Some(32.));
    assert_eq!(b.width, None);
    assert_eq!(b.paper, None);
}
