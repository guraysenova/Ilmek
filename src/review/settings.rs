use super::*;
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    pub background: usize,
    pub layout: usize,
    pub thumbnails: usize,
    pub camera: usize,
    pub lighting: usize,
    pub environment: usize,
    pub document_percent: u16,
    pub hide_outputs: bool,
    pub tree_open: bool,
    pub once: bool,
    pub by_index: bool,
    pub autoplay: bool,
    pub video_play: bool,
    pub volume: u8,
    pub changes_only: bool,
    pub compact: bool,
    pub cache_percent: u8,
    pub input_mib: u8,
    pub pointer_only: bool,
    pub no_thumbnails: bool,
    pub raster_mib: u16,
    pub frame_mib: u8,
    pub texture_mib: u8,
    pub software_graphics: bool,
    pub split_direction: usize,
    pub skip_analysis: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            background: 0,
            layout: 0,
            thumbnails: 0,
            camera: 0,
            lighting: 0,
            environment: 0,
            document_percent: 100,
            hide_outputs: false,
            tree_open: false,
            once: false,
            by_index: false,
            autoplay: false,
            video_play: false,
            volume: 50,
            changes_only: false,
            compact: false,
            input_mib: 32,
            raster_mib: 160,
            frame_mib: 32,
            texture_mib: 32,
            software_graphics: false,
            split_direction: 0,
            skip_analysis: false,
            cache_percent: 100,
            pointer_only: false,
            no_thumbnails: false,
        }
    }
}
pub(super) fn options(ctx: &egui::Context) -> Options {
    ctx.data(|d| d.get_temp(egui::Id::new("preview_options")))
        .unwrap_or_default()
}
thread_local! {
    // Capture per-job settings at submission. No global mutable cache or shared test state.
    static CURRENT:std::cell::Cell<Options>=std::cell::Cell::new(Options::default());
}
pub(super) fn current() -> Options {
    CURRENT.with(|c| c.get())
}
impl Options {
    pub(crate) fn acceleration(self, automatic: bool) -> eframe::HardwareAcceleration {
        if self.software_graphics && !automatic && !cfg!(target_os = "macos") {
            eframe::HardwareAcceleration::Off
        } else {
            eframe::HardwareAcceleration::Preferred
        }
    }
    pub(crate) fn activate(self) {
        CURRENT.with(|c| c.set(self))
    }
    pub(super) fn input_limit(self) -> u64 {
        self.input_mib.clamp(1, 32).into()
    }
    pub(super) fn texture_pixels(self) -> usize {
        usize::from(self.texture_mib.clamp(4, 32)) * 1024 * 1024 / 4
    }
    pub(super) fn frame_limit(self) -> usize {
        usize::from(self.frame_mib.clamp(4, 32)) * 1024 * 1024
    }
    pub(super) fn raster_limit(self) -> u64 {
        u64::from(self.raster_mib.clamp(8, 160)) * 1024 * 1024
    }

    pub fn draw(&mut self, ui: &mut Ui) -> bool {
        ui.scope(|ui| {
            chrome::configure(ui);
            self.draw_groups(ui)
        })
        .inner
    }
    fn draw_groups(&mut self, ui: &mut Ui) -> bool {
        let old = *self;
        ui.collapsing("General",|ui|{
            ui.checkbox(&mut self.changes_only, "Show changed properties only");
            ui.checkbox(
                &mut self.compact,
                "Collapse properties below visual previews",
            );
            ui.weak("New previews use these preferences. Choose Details in an open preview to show the property table.");
        });
        ui.collapsing("Performance and local files",|ui|{
            ui.add(egui::Slider::new(&mut self.input_mib,1..=32).text("Preview input MiB per side"));
            ui.add(egui::Slider::new(&mut self.raster_mib,8..=160).text("Raster decoder MiB"));
            ui.add(egui::Slider::new(&mut self.frame_mib,4..=32).text("Decoded frames MiB per side"));
            ui.add(egui::Slider::new(&mut self.texture_mib,4..=32).text("RGBA texture MiB each")).on_hover_text("Limits each new image, frame and difference texture. The GPU can hold several textures during comparison.");
            if cfg!(target_os="macos"){
                ui.weak("Graphics acceleration is managed by macOS.");
            }else{
                ui.checkbox(&mut self.software_graphics,"Request software graphics after restart").on_hover_text("Applies to the whole window. Requires a software OpenGL driver. Launch Ilmek with --automatic-graphics to bypass this setting.");
            }
            ui.checkbox(&mut self.skip_analysis,"Skip additional model analysis").on_hover_text("Skip connected parts, triangle comparisons, distance maps and solid mesh thumbnails for new previews");
            ui.add(egui::Slider::new(&mut self.cache_percent,0..=100).text("Worker cache %"));
            ui.weak("100% allows up to 83 MiB of estimated cache entries per worker. Zero disables reuse. Limits apply on the next request, excluding active views and GPU textures.");
            ui.checkbox(&mut self.no_thumbnails,"Skip gallery and revision thumbnails");
            ui.checkbox(&mut self.pointer_only,"Show Git LFS pointers without reading local objects");
            assets::lfs::settings(ui);
            ui.weak("Downloads require a direct HTTPS link and an explicit action in Preview.");
        });
        ui.collapsing("Documents and data", |ui| {
            ui.add(
                egui::Slider::new(&mut self.document_percent, 80..=160)
                    .suffix("%")
                    .text("Document text size"),
            );
            ui.checkbox(
                &mut self.hide_outputs,
                "Collapse notebook outputs initially",
            );
            ui.checkbox(&mut self.tree_open, "Open JSON tree initially");
        });
        ui.collapsing("Optional components", |ui| {
            for (label, enabled, feature) in [
                ("FreeCAD, 3DS, FITS, PFM and Unity packages", cfg!(feature="studio-preview"), "studio-preview"),
                ("Theora and MPEG-2 intra pictures", cfg!(feature="video-preview"), "video-preview"),
                ("LAZ point samples", cfg!(feature="laz-preview"), "laz-preview"),
                ("PDF page rendering", cfg!(feature="pdf-preview"), "pdf-preview"),
                ("Audio playback and compressed waveforms", cfg!(feature="audio-output"), "audio-output"),
            ] {
                ui.label(label);
                ui.horizontal_wrapped(|ui|{
                    ui.strong(if enabled {"Included"} else {"Unavailable"});
                    if ui.small_button(feature).on_hover_text("Copy Cargo feature name").clicked(){
                        ui.ctx().copy_text(feature.into());
                    }
                });
                ui.separator();
            }
            ui.label(if cfg!(target_os="macos"){"AVIF, HEIC and HEIF use system ImageIO when available."}else{"AVIF, HEIC and HEIF show metadata only."});
            ui.label("Select a feature name to copy it. Rebuild with the chosen Cargo features to change support.");
            ui.collapsing("Requirements and licensing",|ui|{
                ui.label("Rodio playback requires an audio device and a compiled codec. Linux builds need ALSA. Hayro PDF previews may lack fallback fonts.");
                ui.label("Local previews work offline. Review the packaged viewer notices and codec licenses before redistribution.");
            });
        });
        ui.collapsing("Layout and playback", |ui| {
            for (label, value, choices) in [
                (
                    "Split orientation",
                    &mut self.split_direction,
                    &["Automatic", "Side by side", "Stacked"][..],
                ),
                (
                    "Image comparison",
                    &mut self.layout,
                    &["Split", "Before", "After"][..],
                ),
                (
                    "Image background",
                    &mut self.background,
                    &["Checkerboard", "Black", "White"],
                ),
                (
                    "Gallery thumbnails",
                    &mut self.thumbnails,
                    &["Medium", "Large", "Small"],
                ),
                (
                    "Model camera",
                    &mut self.camera,
                    &["Front", "Top", "Right", "Isometric"],
                ),
                (
                    "Lighting environment",
                    &mut self.environment,
                    &["Neutral", "Warm", "Cool", "Rim"],
                ),
                (
                    "Model shading",
                    &mut self.lighting,
                    &[
                        "Studio",
                        "Unlit",
                        "Face orientation",
                        "Depth",
                        "Silhouette",
                        "Normals",
                        "Clay matcap",
                        "PBR · GGX",
                    ],
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(label);
                    egui::ComboBox::from_id_salt(label)
                        .selected_text(*choices.get(*value).unwrap_or(&choices[0]))
                        .show_ui(ui, |ui| {
                            for (i, &title) in choices.iter().enumerate() {
                                ui.selectable_value(value, i, title);
                            }
                        });
                });
            }
            ui.checkbox(&mut self.once, "Play animations once");
            ui.checkbox(&mut self.by_index, "Match animations by frame number");
            ui.checkbox(&mut self.autoplay, "Autoplay animations");
            ui.checkbox(&mut self.video_play, "Autoplay silent video previews");
            ui.weak("Reduced motion disables autoplay.");
            ui.add(
                egui::Slider::new(&mut self.volume, 0..=100)
                    .text("Audio volume")
                    .suffix("%"),
            );
        });
        old != *self
    }
}
#[test]
fn migrate_and_restore() {
    let old: desk::Prefs = serde_json::from_str("{}").unwrap();
    assert_eq!(old.preview_options, Options::default());
    let mut prefs: desk::Prefs =
        serde_json::from_str(r#"{"preview_options":{"volume":25,"once":true}}"#).unwrap();
    assert!(!prefs.preview_options.autoplay);
    prefs.preview_options.camera = 3;
    let restored: desk::Prefs =
        serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
    assert_eq!(prefs.preview_options, restored.preview_options);
}

#[test]
fn legacy_document_preferences() {
    let mut prefs: Options = serde_json::from_str(r#"{"volume":35}"#).unwrap();
    assert_eq!(prefs.document_percent, 100);
    assert_eq!(prefs.environment, 0);
    assert_eq!(prefs.texture_pixels(), 8 * 1024 * 1024);
    prefs.texture_mib = 0;
    assert_eq!(prefs.texture_pixels(), 1024 * 1024);
    assert_eq!(prefs.frame_limit(), 32 * 1024 * 1024);
    assert_eq!(prefs.split_direction, 0);
    assert!(!prefs.skip_analysis);
    prefs.tree_open = true;
    prefs.hide_outputs = true;
    assert_eq!(
        serde_json::from_str::<Options>(&serde_json::to_string(&prefs).unwrap()).unwrap(),
        prefs
    );
}

#[test]
fn graphics_setting_has_a_startup_escape() {
    use eframe::HardwareAcceleration::{Off, Preferred};
    let mut options: Options = serde_json::from_str("{}").unwrap();
    assert_eq!(options.acceleration(false), Preferred);
    options.software_graphics = true;
    assert_eq!(
        options.acceleration(false),
        if cfg!(target_os = "macos") {
            Preferred
        } else {
            Off
        }
    );
    assert_eq!(options.acceleration(true), Preferred);
}
