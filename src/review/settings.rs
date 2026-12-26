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
    pub(crate) fn activate(self) {
        CURRENT.with(|c| c.set(self))
    }
    pub(super) fn input_limit(self) -> u64 {
        self.input_mib.clamp(1, 32).into()
    }
    pub(super) fn raster_limit(self) -> u64 {
        u64::from(self.raster_mib.clamp(8, 160)) * 1024 * 1024
    }

    pub fn draw(&mut self, ui: &mut Ui) -> bool {
        let old = *self;
        ui.collapsing("Performance and local files",|ui|{
            ui.add(egui::Slider::new(&mut self.input_mib,1..=32).text("Preview input MiB per side"));
            ui.add(egui::Slider::new(&mut self.raster_mib,8..=160).text("Raster decoder MiB"));
            ui.add(egui::Slider::new(&mut self.cache_percent,0..=100).text("Worker cache %"));
            ui.weak("100% allows up to 59 MiB of estimated cache entries. Zero disables reuse. Limits apply on the next request, excluding active views and GPU textures.");
            ui.checkbox(&mut self.no_thumbnails,"Skip gallery and revision thumbnails");
            ui.checkbox(&mut self.pointer_only,"Show Git LFS pointers without reading local objects");
            ui.weak("Preview never downloads Git LFS objects.");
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
        ui.collapsing("Optional components",|ui|{
            for (label,enabled,feature) in [("PDF page rendering",cfg!(feature="pdf-preview"),"pdf-preview"),("Audio playback and compressed waveforms",cfg!(feature="audio-output"),"audio-output")]{
                ui.label(format!("{label} · {} · {feature}",if enabled{"Included"}else{"Unavailable"}));
            }
            ui.weak("These components are selected at build time. Rebuild with or without the corresponding Cargo feature. No runtime downloads.");
        });
        ui.collapsing("Layout and playback", |ui| {
            for (label, value, choices) in [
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
            ui.checkbox(&mut self.changes_only, "Show changed properties only");
            ui.checkbox(
                &mut self.compact,
                "Collapse properties below visual previews",
            );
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
    prefs.tree_open = true;
    prefs.hide_outputs = true;
    assert_eq!(
        serde_json::from_str::<Options>(&serde_json::to_string(&prefs).unwrap()).unwrap(),
        prefs
    );
}
