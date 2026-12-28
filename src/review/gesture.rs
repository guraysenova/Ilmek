//! Keep ordinary wheel and two-finger scrolling available to enclosing scroll areas.
use super::*;

pub(super) fn factor(response: &egui::Response) -> Option<f32> {
    if !response.enabled() || !response.hovered() || response.ctx.memory(|m| m.any_popup_open()) {
        return None;
    }
    let delta = response.ctx.input(|i| i.zoom_delta());
    if !delta.is_finite() || delta <= 0. || delta == 1. {
        return None;
    }
    response.ctx.request_repaint();
    Some(delta.clamp(0.25, 4.))
}

// Keep the point under the pointer stationary for centered canvases.
pub(super) fn canvas(
    response: &egui::Response,
    zoom: &mut f32,
    pan: &mut egui::Vec2,
    range: std::ops::RangeInclusive<f32>,
) {
    if let Some(delta) = factor(response) {
        let next = (*zoom + delta.log2()).clamp(*range.start(), *range.end());
        let anchor =
            response.hover_pos().unwrap_or(response.rect.center()) - response.rect.center();
        *pan = anchor + (*pan - anchor) * (next - *zoom).exp2();
        *zoom = next;
    }
}

// Arrow navigation belongs to the focused canvas. Tab and Escape still leave it.
pub(super) fn arrows(ui: &Ui, response: &egui::Response, name: &str) -> egui::Vec2 {
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, ui.is_enabled(), name));
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Image);
        node.set_label(name);
        node.set_description(if name.ends_with("diagram") {
            "Arrow keys pan this diagram. Find node searches both revisions."
        } else {
            "Arrow keys orbit this model. Orientation offers preset views."
        });
    });
    if response.clicked() {
        response.request_focus();
    }
    if !response.has_focus() || !response.enabled() || ui.memory(|m| m.any_popup_open()) {
        return egui::Vec2::ZERO;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    ui.painter_at(response.rect).rect_stroke(
        response.rect.shrink(1.),
        2.,
        (2., ui.visuals().selection.stroke.color),
        egui::StrokeKind::Inside,
    );
    ui.input_mut(|input| {
        let mut step = egui::Vec2::ZERO;
        for (key, dir) in [
            (egui::Key::ArrowRight, egui::Vec2::X),
            (egui::Key::ArrowLeft, -egui::Vec2::X),
            (egui::Key::ArrowDown, egui::Vec2::Y),
            (egui::Key::ArrowUp, -egui::Vec2::Y),
        ] {
            if input.consume_key(egui::Modifiers::NONE, key) {
                step += dir;
            }
        }
        step
    })
}

#[test]
fn only_hovered_canvas_zooms_and_preserves_anchor() {
    let ctx = egui::Context::default();
    let mut zoom = 0.;
    let mut pan = egui::Vec2::ZERO;
    let mut center = egui::Pos2::ZERO;
    let mut draw = |events: Vec<egui::Event>| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (r, _) = ui.allocate_painter(egui::vec2(200., 100.), egui::Sense::drag());
                    center = r.rect.center();
                    canvas(&r, &mut zoom, &mut pan, -2.0..=3.);
                });
            },
        );
        (center, zoom, pan)
    };
    let c = draw(vec![]).0;
    let offset = egui::vec2(30., -10.);
    let (_, z, p) = draw(vec![
        egui::Event::PointerMoved(c + offset),
        egui::Event::Zoom(2.),
    ]);
    assert_eq!((z, p), (1., -offset));
    let (_, z, p) = draw(vec![
        egui::Event::PointerMoved(c + egui::vec2(250., 0.)),
        egui::Event::Zoom(2.),
    ]);
    assert_eq!((z, p), (1., -offset));
    let wheel = |modifiers| egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0., 6.),
        modifiers,
    };
    assert_eq!(
        draw(vec![
            egui::Event::PointerMoved(c),
            wheel(egui::Modifiers::NONE)
        ])
        .1,
        1.
    );
    assert!(draw(vec![wheel(egui::Modifiers::CTRL)]).1 > 1.);
}

#[test]
fn arrows_only_move_the_focused_canvas() {
    let ctx = egui::Context::default();
    for frame in 0..3 {
        let mut input = egui::RawInput::default();
        if frame == 2 {
            input.events.push(egui::Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            });
        }
        let mut deltas = [egui::Vec2::ZERO; 2];
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for (i, delta) in deltas.iter_mut().enumerate() {
                    let (r, _) =
                        ui.allocate_painter(egui::vec2(130., 60.), egui::Sense::click_and_drag());
                    if i == 1 && frame == 0 {
                        r.request_focus();
                    }
                    *delta = arrows(ui, &r, "Diagram");
                }
            });
        });
        assert_eq!(deltas[0], egui::Vec2::ZERO);
        if frame == 2 {
            assert_eq!(deltas[1], egui::Vec2::X);
        }
    }
}
