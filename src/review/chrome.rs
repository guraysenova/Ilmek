//! Viewer-local design tokens. Keep the repository list and theme editor independent.
use super::*;
use egui::{Button, Frame, Response, Stroke, TextStyle, WidgetText};

pub(crate) fn configure(ui: &mut Ui) {
    let width = ui.available_width();
    let narrow = width < 440.;
    let accent = interface::accent(ui);
    let style = ui.style_mut();
    let spacing = &mut style.spacing;
    spacing.item_spacing = if narrow {
        egui::vec2(6., 7.)
    } else {
        egui::vec2(9., 9.)
    };
    spacing.button_padding = egui::vec2(if narrow { 8. } else { 11. }, 6.);
    spacing.interact_size.y = 30.;
    spacing.combo_width = if narrow { 92. } else { 130. };
    spacing.slider_width = (width * 0.30).clamp(48., 145.);
    spacing.text_edit_width = (width * 0.52).clamp(64., 235.);
    spacing.icon_spacing = 6.;
    spacing.scroll.bar_width = 10.;
    spacing.scroll.floating_width = 5.;
    spacing.scroll.floating_allocated_width = 7.;
    spacing.scroll.handle_min_length = 30.;
    spacing.scroll.dormant_handle_opacity = 0.65;
    spacing.scroll.active_handle_opacity = 0.9;
    spacing.scroll.bar_inner_margin = 4.;
    style
        .text_styles
        .insert(TextStyle::Small, egui::FontId::proportional(12.5));
    style
        .text_styles
        .insert(TextStyle::Button, egui::FontId::proportional(14.));
    let v = &mut style.visuals;
    v.button_frame = true;
    v.slider_trailing_fill = true;
    v.collapsing_header_frame = true;
    let ink = v.text_color();
    let surface = v.panel_fill;
    let border = surface.lerp_to_gamma(ink, 0.30);
    let widgets = &mut v.widgets;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, surface.lerp_to_gamma(ink, 0.18));
    widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border);
    widgets.inactive.weak_bg_fill = widgets.inactive.bg_fill.lerp_to_gamma(ink, 0.045);
    for widget in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
        widget.bg_stroke = Stroke::new(1.5_f32, accent);
        widget.expansion = 0.;
        widget.corner_radius = 6.into();
    }
    widgets.inactive.corner_radius = 6.into();
    v.window_stroke = Stroke::new(1.0_f32, border);
    v.menu_corner_radius = 8.into();
}

pub(crate) fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(egui::Margin::symmetric(7, 7))
}

pub(super) fn combo(ui: &mut Ui, id: impl std::hash::Hash) -> egui::ComboBox {
    if ui.layout().main_wrap && ui.cursor().left() > ui.max_rect().left() + 1. {
        ui.end_row();
    }
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width().clamp(50., 300.))
        .truncate()
}

pub(crate) fn bar(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let v = ui.visuals();
    let inset = if ui.available_width() < 440. { 6 } else { 9 };
    Frame::new()
        .inner_margin(inset)
        .corner_radius(8)
        .fill(v.faint_bg_color)
        .stroke(v.widgets.noninteractive.bg_stroke)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(content);
        });
}

pub(crate) fn heading(ui: &mut Ui, label: &str) {
    ui.add_space(2.);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(15.).strong());
        let r = ui.available_rect_before_wrap();
        if r.width() > 4. {
            ui.painter().hline(
                r.x_range(),
                r.center().y,
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
        }
    });
}

pub(super) trait ViewerControls {
    fn choice(&mut self, selected: bool, text: impl Into<WidgetText>) -> Response;
    fn choose<T: PartialEq>(
        &mut self,
        current: &mut T,
        value: T,
        text: impl Into<WidgetText>,
    ) -> Response;
    fn switch(&mut self, current: &mut bool, text: impl Into<WidgetText>) -> Response;
}
impl ViewerControls for Ui {
    fn choice(&mut self, selected: bool, text: impl Into<WidgetText>) -> Response {
        let accent = interface::accent(self);
        let mut text = text.into();
        if selected {
            text = text.color(crate::themes::on_accent(accent));
        }
        // Measure against a whole row. The remaining space at the end of a
        // wrapped row can be as little as one glyph.
        let width = (self.max_rect().width() - 2. * self.spacing().button_padding.x).max(1.);
        let label = text.clone().into_galley(
            self,
            Some(egui::TextWrapMode::Truncate),
            width,
            TextStyle::Button,
        );
        let truncated = label.elided;
        let mut button = Button::new(label)
            .selected(selected)
            .frame(true)
            .corner_radius(6);
        if selected {
            button = button.fill(accent).stroke(Stroke::new(1.5_f32, accent));
        }
        let response = self.add(button);
        if truncated {
            response.on_hover_text(text.text())
        } else {
            response
        }
    }
    fn choose<T: PartialEq>(
        &mut self,
        current: &mut T,
        value: T,
        text: impl Into<WidgetText>,
    ) -> Response {
        let mut r = self.choice(*current == value, text);
        if r.clicked() && *current != value {
            *current = value;
            r.mark_changed();
        }
        r
    }
    fn switch(&mut self, current: &mut bool, text: impl Into<WidgetText>) -> Response {
        let mut response = self.choice(*current, text);
        if response.clicked() {
            *current = !*current;
            response.mark_changed();
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_places_controls_outside_the_canvas_and_recovers_width() {
        for width in [320., 605., 606., 800., 1280.] {
            let ctx = egui::Context::default();
            for open in [true, false, true] {
                ctx.data_mut(|data| data.insert_temp(egui::Id::new("review-inspector-open"), open));
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width + 16., 780.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let available = ui.available_width();
                            workspace(ui, 440., |canvas, tools| {
                                assert_eq!(tools.is_visible(), open);
                                if !open {
                                    assert_eq!(canvas.available_width(), available);
                                } else if rail_width(available).is_some() {
                                    assert!(canvas.max_rect().right() < tools.max_rect().left());
                                    assert!(canvas.available_width() >= MIN_CANVAS);
                                } else {
                                    assert_eq!(canvas.available_width(), available);
                                    assert!(canvas.max_rect().top() > tools.max_rect().top());
                                }
                            });
                        });
                    },
                );
            }
        }
    }

    #[test]
    fn long_field_and_dropdown_stay_inside_inspector() {
        for width in [320., 606., 1280.] {
            let ctx = egui::Context::default();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width + 16., 760.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        configure(ui);
                        file_header(ui, [&"parent".repeat(100), "After"]);
                        assert!(ui.min_rect().right() <= width + 9.);
                        workspace(ui, 440., |_, tools| {
                            let right = tools.max_rect().right();
                            bar(tools, |ui| {
                                let mut text = "Long worksheet name ".repeat(30);
                                let input = ui.add(field(&mut text));
                                let menu = combo(ui, "sheet")
                                    .selected_text(text)
                                    .show_ui(ui, |_| {})
                                    .response;
                                assert!(input.rect.bottom() < menu.rect.top());
                                assert!(menu.rect.right() <= right + 1.);
                                assert!(menu.rect.height() <= 36.);
                            });
                        });
                    });
                },
            );
        }
    }

    #[test]
    fn viewer_controls_wrap_and_leave_theme_untouched() {
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            for width in [320., 740.] {
                let ctx = egui::Context::default();
                ctx.set_visuals(visuals.clone());
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let before = ui.style().clone();
                        ui.scope(|ui| {
                            configure(ui);
                            assert!(ui.visuals().slider_trailing_fill);
                            assert!(ui.visuals().widgets.inactive.bg_stroke.width >= 1.);
                            assert!(ui.spacing().scroll.floating_width >= 5.);
                            let right = ui.max_rect().right();
                            bar(ui, |ui| {
                                for name in [
                                    "Preview",
                                    "Patch",
                                    "Hex",
                                    "Revisions",
                                    "References",
                                    "Reload",
                                ] {
                                    let r = ui.choice(name == "Preview", name);
                                    assert!(r.rect.height() >= 30.);
                                    assert!(r.rect.right() <= right + 1.);
                                }
                            });
                        });
                        assert_eq!(&before, ui.style());
                    });
                });
            }
        }
    }
}

const MIN_CANVAS: f32 = 352.;
const MIN_INSPECTOR: f32 = 242.;
const GAP: f32 = 12.;

fn rail_width(width: f32) -> Option<f32> {
    (width >= MIN_CANVAS + MIN_INSPECTOR + GAP).then(|| (width * 0.30).clamp(MIN_INSPECTOR, 294.))
}

fn open(ui: &Ui) -> bool {
    ui.ctx()
        .data(|d| d.get_temp(egui::Id::new("review-inspector-open")))
        .unwrap_or(true)
}

pub(super) fn toggle(ui: &mut Ui) {
    let mut show = open(ui);
    if ui
        .switch(&mut show, "Inspector")
        .on_hover_text("Show or hide the file and comparison controls")
        .changed()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("review-inspector-open"), show));
    }
}

/// Reserve a separate scroll viewport for the inspector. Only the stage participates
/// in canvas sizing. Both UIs are built once, including when controls are hidden,
/// so background requests, keyboard handling and playback keep their state.
pub(super) fn workspace<R>(
    ui: &mut Ui,
    height: f32,
    draw: impl FnOnce(&mut Ui, &mut Ui) -> R,
) -> R {
    let bounds = ui.available_rect_before_wrap();
    let visible = open(ui);
    let rail = rail_width(bounds.width());
    let mut canvas = bounds;
    let mut side = bounds;
    if visible {
        if let Some(w) = rail {
            side.min.x = side.right() - w;
            canvas.max.x = side.left() - GAP;
            side.max.y = side.top() + (height + 80.).clamp(310., 880.);
        } else {
            side.max.y = side.top() + (height * 0.44).clamp(156., 226.);
            canvas.min.y = side.bottom() + GAP;
            canvas.max.y = canvas.max.y.max(canvas.min.y + height);
        }
    }
    let mut stage = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("viewer-stage")
            .max_rect(canvas),
    );
    stage.shrink_clip_rect(egui::Rect::from_x_y_ranges(
        canvas.x_range(),
        canvas.top()..=f32::INFINITY,
    ));
    let panel = egui::UiBuilder::new()
        .id_salt("viewer-controls")
        .max_rect(side);
    let mut inspector = ui.new_child(if visible { panel } else { panel.invisible() });
    let output = Frame::new()
        .corner_radius(10)
        .fill(ui.visuals().panel_fill)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .inner_margin(10)
        .show(&mut inspector, |ui| {
            configure(ui);
            ui.spacing_mut().item_spacing.y = 9.;
            egui::ScrollArea::vertical()
                .id_salt("inspector-scroll")
                .auto_shrink([false, false])
                .max_height((side.height() - 22.).clamp(90., 860.))
                .show(ui, |tools| {
                    tools.set_width((tools.available_width() - 10.).max(1.));
                    draw(&mut stage, tools)
                })
                .inner
        })
        .inner;
    let bottom = if visible {
        stage.min_rect().bottom().max(side.bottom())
    } else {
        stage.min_rect().bottom()
    };
    ui.advance_cursor_after_rect(egui::Rect::from_min_max(
        bounds.min,
        egui::pos2(bounds.right(), bottom),
    ));
    output
}

pub(super) fn detail(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.small(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(value).strong()).truncate())
                .on_hover_text(value);
        });
    });
}

pub(super) fn fit(source: egui::Vec2, available: egui::Vec2) -> f32 {
    (available.x.max(1.) / source.x.max(1.)).min(available.y.max(1.) / source.y.max(1.))
}

// Preserve the texture's aspect ratio and use any spare space as a gutter.
pub(super) fn image_rect(view: egui::Rect, size: egui::Vec2) -> egui::Rect {
    egui::Rect::from_min_size(
        view.min + (view.size() - size).max(egui::Vec2::ZERO) * 0.5,
        size,
    )
}

pub(super) fn bytes(len: usize) -> String {
    match len {
        0..=1023 => format!("{len} B"),
        1024..=1048575 => format!("{:.1} KiB", len as f64 / 1024.),
        _ => format!("{:.2} MiB", len as f64 / 1048576.),
    }
}
pub(super) fn file_header(ui: &mut Ui, labels: [&str; 2]) {
    ui.horizontal(|ui| {
        let label = format!("{}  →  {}", labels[0], labels[1]);
        let width = (ui.available_width() - 112.).max(1.);
        ui.allocate_ui_with_layout(
            egui::vec2(width, 30.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(width);
                ui.add(egui::Label::new(RichText::new(&label).size(13.)).truncate())
                    .on_hover_text(&label);
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), toggle);
    });
}
