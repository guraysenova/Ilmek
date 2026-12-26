use super::*;
use egui::Ui;
use serde::{Deserialize, Serialize};
use std::io::Read;

type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    background: Rgb,
    surface: Rgb,
    controls: Rgb,
    text: Rgb,
    accent: Rgb,
    selection: Rgb,
}

const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

const fn palette(values: [u32; 6]) -> Palette {
    Palette {
        background: rgb(values[0]),
        surface: rgb(values[1]),
        controls: rgb(values[2]),
        text: rgb(values[3]),
        accent: rgb(values[4]),
        selection: rgb(values[5]),
    }
}

const BUILTINS: &[(&str, Palette)] = &[
    (
        "Dark",
        palette([0x161d28, 0x1d2634, 0x2c394b, 0xdce5f2, 0x6be1b5, 0x25486c]),
    ),
    (
        "Light",
        palette([0xf7f9fc, 0xebf0f7, 0xe1e9f3, 0x1c2c42, 0x006853, 0xbcdbf9]),
    ),
    (
        "Midnight",
        palette([0x0a1020, 0x111c34, 0x1c2d4e, 0xe4edff, 0x79bfff, 0x203d71]),
    ),
    (
        "Forest",
        palette([0x10201e, 0x192d27, 0x293f36, 0xe1eee5, 0xb3dd86, 0x365637]),
    ),
    (
        "Plum",
        palette([0x231a2c, 0x31243d, 0x443153, 0xf6eafa, 0xe4a1ff, 0x603869]),
    ),
    (
        "Sand",
        palette([0xfaf5e9, 0xf3ebdc, 0xe7dac6, 0x3c3127, 0x92411f, 0xf3cea8]),
    ),
];

fn color([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn luminance(c: Color32) -> f32 {
    let [r, g, b, _] = egui::Rgba::from(c).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn on_accent(c: Color32) -> Color32 {
    if luminance(c) > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let a = luminance(color(a));
    let b = luminance(color(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Palette {
    fn readable(&self) -> Result<(), &'static str> {
        for (bg, msg) in [
            (
                self.background,
                "Increase text contrast against the background.",
            ),
            (self.surface, "Increase text contrast against panels."),
            (self.controls, "Increase text contrast against buttons."),
            (
                self.selection,
                "Increase text contrast against the selection.",
            ),
        ] {
            if contrast(self.text, bg) < 3.0 {
                return Err(msg);
            }
        }
        if contrast(self.accent, self.background) < 2.0 {
            return Err("Choose an accent that stands out from the background.");
        }
        Ok(())
    }

    fn light(self) -> bool {
        luminance(color(self.background)) > luminance(color(self.text))
    }

    fn visuals(self) -> egui::Visuals {
        let mut v = if self.light() {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        let bg = color(self.background);
        let panel = color(self.surface);
        let button = color(self.controls);
        let text = color(self.text);
        let accent = color(self.accent);
        let border = bg.lerp_to_gamma(text, 0.24);
        v.panel_fill = bg;
        v.window_fill = bg;
        v.faint_bg_color = panel;
        v.extreme_bg_color = bg;
        v.code_bg_color = panel;
        v.window_stroke.color = border;
        v.override_text_color = Some(text);
        v.hyperlink_color = accent;
        v.selection.bg_fill = color(self.selection);
        v.selection.stroke.color = text;
        let widgets = &mut v.widgets;
        for (widget, fill) in [
            (&mut widgets.noninteractive, panel),
            (&mut widgets.inactive, button),
            (&mut widgets.hovered, button.lerp_to_gamma(accent, 0.16)),
            (&mut widgets.active, color(self.selection)),
            (&mut widgets.open, color(self.selection)),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke.color = border;
            widget.fg_stroke.color = text;
        }
        widgets.hovered.bg_stroke.color = accent;
        widgets.active.bg_stroke.color = accent;
        v
    }
}

impl desk::Prefs {
    fn selected_theme(&self) -> (&str, Palette) {
        BUILTINS
            .iter()
            .copied()
            .find(|(name, _)| *name == self.theme)
            .or_else(|| {
                self.themes
                    .get(&self.theme)
                    .filter(|p| p.readable().is_ok())
                    .map(|p| (self.theme.as_str(), *p))
            })
            .unwrap_or(BUILTINS[usize::from(self.light)])
    }

    fn select_theme(&mut self, name: &str) {
        self.theme = name.into();
        self.light = self.selected_theme().1.light();
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    version: u8,
    name: String,
    palette: Palette,
}

const LIMIT: u64 = 512 * 1024;

fn parse_theme(reader: impl Read) -> Result<ThemeFile, String> {
    let mut bytes = Vec::new();
    reader
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT as usize {
        return Err("Theme exceeds 512 KiB.".into());
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
            .map_err(|_| "Expected JSON without comments or trailing commas.")?;
    if value.get("palette").is_some() {
        let file: ThemeFile = serde_json::from_value(value).map_err(|_| {
            "Invalid Ilmek theme. Use an exported theme file, not a settings backup."
        })?;
        if file.version != 1 {
            return Err("Unsupported Ilmek theme version.".into());
        }
        return Ok(file);
    }
    let colors = value
        .get("colors")
        .and_then(|v| v.as_object())
        .ok_or("Expected an Ilmek theme or a VS Code color theme.")?;
    let get = |key: &str| -> Option<Rgb> {
        let hex = colors.get(key)?.as_str()?.strip_prefix('#')?;
        if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        Some(rgb(u32::from_str_radix(&hex[..6], 16).ok()?))
    };
    let background = get("editor.background").ok_or("Missing editor.background (#RRGGBB).")?;
    let text = get("editor.foreground")
        .or_else(|| get("foreground"))
        .ok_or("Missing editor.foreground (#RRGGBB).")?;
    let mix = |other: Rgb, t| {
        let [r, g, b, _] = color(background).lerp_to_gamma(color(other), t).to_array();
        [r, g, b]
    };
    let accent = get("textLink.foreground")
        .or_else(|| get("focusBorder"))
        .or_else(|| get("button.background"))
        .unwrap_or(text);
    Ok(ThemeFile {
        version: 1,
        name: value
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("Imported theme")
            .into(),
        palette: Palette {
            background,
            text,
            accent,
            surface: get("sideBar.background").unwrap_or_else(|| mix(text, 0.05)),
            controls: get("input.background").unwrap_or_else(|| mix(text, 0.1)),
            selection: get("list.activeSelectionBackground").unwrap_or_else(|| mix(accent, 0.25)),
        },
    })
}

#[derive(Default)]
pub struct Editor {
    applied: Option<Palette>,
    draft: Option<ThemeFile>,
    original: Option<String>,
    message: String,
}

impl Dashboard {
    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        let prefs = &self.settings.prefs;
        let mut palette = prefs.selected_theme().1;
        if prefs.options.layout.accent != [0; 3] {
            palette.selection = prefs.options.layout.accent;
        }
        if self.theme_editor.applied == Some(palette) {
            return;
        }
        ctx.style_mut(|s| {
            s.visuals = palette.visuals();
            s.spacing.button_padding = egui::vec2(9., 5.);
            for kind in [egui::TextStyle::Body, egui::TextStyle::Button] {
                s.text_styles.insert(kind, egui::FontId::proportional(14.));
            }
        });
        self.theme_editor.applied = Some(palette);
    }

    pub fn theme_controls(&mut self, ui: &mut Ui) {
        let prefs = &mut self.settings.prefs;
        let editor = &mut self.theme_editor;
        let (selected, palette) = prefs.selected_theme();
        let selected = selected.to_owned();
        let custom = prefs.themes.contains_key(&selected);
        let mut pick = None;
        let mut dirty = false;
        ui.strong("Theme");
        if editor.draft.is_none() {
            ui.horizontal_wrapped(|ui| {
                for (name, colors) in BUILTINS
                    .iter()
                    .copied()
                    .chain(prefs.themes.iter().map(|(name, p)| (name.as_str(), *p)))
                {
                    let active = selected == name;
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(108., 52.), egui::Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            active,
                            name,
                        )
                    });
                    let border = if active || response.hovered() || response.has_focus() {
                        egui::Stroke::new(if active { 2_f32 } else { 1_f32 }, interface::accent(ui))
                    } else {
                        ui.visuals().window_stroke
                    };
                    ui.painter().rect(
                        rect,
                        6.,
                        color(colors.background),
                        border,
                        egui::StrokeKind::Inside,
                    );
                    for (idx, swatch) in [
                        colors.surface,
                        colors.controls,
                        colors.selection,
                        colors.accent,
                        colors.text,
                    ]
                    .iter()
                    .enumerate()
                    {
                        let left = rect.min + egui::vec2(9. + idx as f32 * 18., 9.);
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(left, egui::vec2(16., 11.)),
                            2.,
                            color(*swatch),
                        );
                    }
                    let title = if active {
                        format!("• {name}")
                    } else {
                        name.to_owned()
                    };
                    let galley = ui.painter().layout_job(egui::text::LayoutJob {
                        wrap: egui::text::TextWrapping::truncate_at_width(92.),
                        ..egui::text::LayoutJob::simple_singleline(
                            title,
                            egui::FontId::proportional(13.),
                            color(colors.text),
                        )
                    });
                    ui.painter()
                        .galley(rect.min + egui::vec2(9., 26.), galley, color(colors.text));
                    if response.on_hover_text(name).clicked() {
                        pick = Some(name.to_owned());
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Customize…").clicked() {
                    editor.message.clear();
                    editor.original = custom.then(|| selected.clone());
                    editor.draft = Some(ThemeFile {
                        version: 1,
                        name: if custom {
                            selected.clone()
                        } else {
                            format!("{selected} copy")
                        },
                        palette,
                    });
                }
                if ui.button("Import theme…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSON themes", &["json"])
                        .pick_file()
                    {
                        match fs::File::open(path)
                            .map_err(|e| e.to_string())
                            .and_then(parse_theme)
                        {
                            Ok(mut imported) => {
                                imported.name = imported
                                    .name
                                    .chars()
                                    .filter(|c| !c.is_control())
                                    .take(48)
                                    .collect();
                                editor.message.clear();
                                editor.original = None;
                                editor.draft = Some(imported);
                            }
                            Err(e) => editor.message = e,
                        }
                    }
                }
                if ui.button("Export theme…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Ilmek theme", &["json"])
                        .set_file_name("ilmek-theme.json")
                        .save_file()
                    {
                        let file = ThemeFile {
                            version: 1,
                            name: selected.clone(),
                            palette,
                        };
                        editor.message =
                            match fs::write(path, serde_json::to_vec_pretty(&file).unwrap()) {
                                Ok(()) => "Theme exported.".into(),
                                Err(e) => e.to_string(),
                            };
                    }
                }
                if custom {
                    ui.menu_button("Delete…", |ui| {
                        ui.label(format!("Delete {selected}?"));
                        if ui.button("Delete theme").clicked() {
                            prefs.themes.remove(&selected);
                            pick = Some(BUILTINS[usize::from(prefs.light)].0.to_owned());
                            ui.close_menu();
                        }
                    });
                }
            });
            if !editor.message.is_empty() {
                ui.label(&editor.message);
            }
        }
        if let Some(name) = pick {
            prefs.select_theme(&name);
            editor.message.clear();
            dirty = true;
        }
        if let Some(file) = &mut editor.draft {
            ui.horizontal_wrapped(|ui| {
                ui.label("Theme name");
                ui.add(
                    egui::TextEdit::singleline(&mut file.name)
                        .char_limit(48)
                        .desired_width(185.),
                );
            });
            let p = &mut file.palette;
            let columns = (ui.available_width() / 145.).floor().clamp(1., 3.) as usize;
            egui::Grid::new("theme colors")
                .num_columns(columns * 2)
                .min_col_width(18.)
                .show(ui, |ui| {
                    for (i, (label, field)) in [
                        ("Background", &mut p.background),
                        ("Panels", &mut p.surface),
                        ("Buttons", &mut p.controls),
                        ("Text", &mut p.text),
                        ("Accent", &mut p.accent),
                        ("Selection", &mut p.selection),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        ui.color_edit_button_srgb(field)
                            .on_hover_text(color(*field).to_hex());
                        ui.label(label);
                        if (i + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
            ui.scope(|ui| {
                ui.style_mut().visuals = p.visuals();
                egui::Frame::new()
                    .fill(color(p.background))
                    .inner_margin(12)
                    .corner_radius(6)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.strong("Repositories");
                            let _ = ui.button("Scan");
                            let _ = interface::primary(ui, "Push");
                        });
                        egui::Frame::new()
                            .fill(color(p.surface))
                            .inner_margin(6)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let _ = ui.selectable_label(true, "Sample project");
                                    ui.colored_label(color(p.accent), "main");
                                    ui.label("3 changes");
                                });
                            });
                    });
            });
            let name = file.name.trim();
            let update = editor.original.as_deref() == Some(name);
            let valid = if name.is_empty() || name.chars().any(char::is_control) {
                Err("Enter a theme name.")
            } else if !update
                && (BUILTINS.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
                    || prefs.themes.keys().any(|n| n.eq_ignore_ascii_case(name)))
            {
                Err("This name is taken. Choose another name to save a copy.")
            } else {
                p.readable()
            };
            if let Err(msg) = valid {
                ui.colored_label(ui.visuals().warn_fg_color, msg);
            }
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        valid.is_ok(),
                        egui::Button::new(if update {
                            "Update theme"
                        } else {
                            "Save & apply"
                        }),
                    )
                    .clicked()
                {
                    prefs.themes.insert(name.to_owned(), *p);
                    prefs.select_theme(name);
                    dirty = true;
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
            if close {
                editor.draft = None;
                editor.original = None;
            }
        }
        if prefs.options.layout.accent != [0; 3] {
            ui.weak("The layout overrides the selection color. Choose Use theme color below to clear it.");
        }
        if dirty {
            self.persist();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_loop_follows_theme_switches() {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        let sample = parse_theme(&include_bytes!("../docs/themes/harbor.json")[..]).unwrap();
        app.settings
            .prefs
            .themes
            .insert(sample.name, sample.palette);
        for (name, width) in [("Light", 470.), ("Harbor", 920.), ("Dark", 470.)] {
            app.settings.prefs.select_theme(name);
            app.apply_theme(&ctx);
            let expected = color(app.settings.prefs.selected_theme().1.text);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 720.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| app.navigation(ctx, true));
            let texture = ctx.data(|d| {
                d.get_temp::<egui::TextureHandle>(egui::Id::new("ilmek-brand"))
                    .unwrap()
            });
            assert!(frame.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.fill_texture_id() == texture.id()
                    && r.fill == expected
            )));
        }
    }

    #[test]
    fn old_settings_and_custom_themes_round_trip() {
        for light in [false, true] {
            let prefs: desk::Prefs =
                serde_json::from_value(serde_json::json!({"light":light})).unwrap();
            assert_eq!(prefs.selected_theme(), BUILTINS[usize::from(light)]);
            assert!(
                !prefs.preview_pixel_perfect
                    && !prefs.preview_wireframe
                    && !prefs.preview_perspective
                    && !prefs.preview_grid
                    && !prefs.preview_reduced_motion
                    && !prefs.preview_independent
            );
        }
        let sample = parse_theme(&include_bytes!("../docs/themes/harbor.json")[..]).unwrap();
        sample.palette.readable().unwrap();
        let mut prefs = desk::Prefs::default();
        prefs.themes.insert(sample.name.clone(), sample.palette);
        prefs.select_theme(&sample.name);
        let restored: desk::Prefs =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        assert_eq!(restored.selected_theme(), ("Harbor", sample.palette));
        let bytes = serde_json::to_vec(&sample).unwrap();
        assert_eq!(
            parse_theme(bytes.as_slice()).unwrap().palette,
            sample.palette
        );
    }

    #[test]
    fn external_palette_import_is_bounded_and_color_only() {
        let file = parse_theme(br##"{"name":"Night","colors":{"editor.background":"#101020","editor.foreground":"#eeeeee","textLink.foreground":"#44ffcc"},"tokenColors":[]}"##.as_slice()).unwrap();
        assert_eq!(file.palette.accent, [68, 255, 204]);
        file.palette.readable().unwrap();
        assert!(!serde_json::to_string(&file)
            .unwrap()
            .contains("tokenColors"));
        assert!(parse_theme(br#"{"prefs":{},"root":"somewhere"}"#.as_slice()).is_err());
        assert!(parse_theme(vec![b' '; LIMIT as usize + 1].as_slice()).is_err());
        assert!(parse_theme(br#"{"colors":{"editor.background":"broken"}}"#.as_slice()).is_err());
        assert!(palette([0; 6]).readable().is_err());
    }

    #[test]
    fn themes_apply_and_editor_fits_without_saving_draft() {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        for &(name, p) in BUILTINS {
            p.readable().unwrap();
            app.settings.prefs.select_theme(name);
            app.apply_theme(&ctx);
            assert_eq!(ctx.style().visuals.panel_fill, color(p.background));
            assert_eq!(ctx.style().visuals.hyperlink_color, color(p.accent));
            assert_ne!(ctx.style().visuals.dark_mode, p.light());
            for width in [340., 920.] {
                for editing in [false, true] {
                    app.theme_editor.draft = editing.then(|| ThemeFile {
                        version: 1,
                        name: "New theme".into(),
                        palette: p,
                    });
                    let frame = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width, 800.),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                app.theme_controls(ui);
                                assert!(
                                    ui.min_rect().right() <= width + 1.,
                                    "{width} {editing} {:?}",
                                    ui.min_rect()
                                );
                            });
                        },
                    );
                    let expected = if editing {
                        "Save & apply"
                    } else {
                        "Customize…"
                    };
                    assert!(frame.shapes.iter().any(
                        |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==expected)
                    ));
                    assert!(app.settings.prefs.themes.is_empty());
                }
            }
        }
    }
}
