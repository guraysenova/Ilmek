use super::*;
use animation::Frame;
use formats::field;
use serde_json::Value;
use std::sync::Arc;

fn crop(
    image: &egui::ColorImage,
    [x, y, w, h]: [usize; 4],
    ms: f64,
    budget: &mut usize,
) -> Option<Frame> {
    if w == 0 || h == 0 || x.checked_add(w)? > image.width() || y.checked_add(h)? > image.height() {
        return None;
    }
    *budget = budget.checked_sub(w * h)?;
    let mut pixels = egui::ColorImage::new([w, h], Color32::TRANSPARENT);
    for j in 0..h {
        let start = (y + j) * image.width() + x;
        pixels.pixels[j * w..(j + 1) * w].copy_from_slice(&image.pixels[start..start + w]);
    }
    Some(Frame {
        pixels: Arc::new(pixels),
        ms,
    })
}

pub(super) fn sheet(data: &[u8]) -> Option<egui::ColorImage> {
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if w.min(h) == 0 || w.max(h) > 1600 {
        return None;
    }
    let (img, _) = images::decode_format(data.to_vec(), false).ok()?;
    (img.size == [w as usize, h as usize]).then_some(img)
}

pub(super) fn atlas(
    root: &Path,
    src: &Source,
    value: &Value,
    fields: &mut Fields,
) -> Option<plot::Plot> {
    let name = value["meta"]["image"].as_str()?;
    let path = src.related(name)?;
    let bytes = match path.bytes(root, 8) {
        Ok(v) => v,
        Err(_) => {
            field(
                fields,
                &format!("Resource · {name}"),
                "Missing or over 8 MiB",
            );
            return None;
        }
    };
    field(
        fields,
        &format!("Resource · {name}"),
        &format!("{} B · {:x}", bytes.len(), Sha256::digest(&bytes)),
    );
    let img = sheet(&bytes)?;
    let mut budget = settings::current().frame_limit() / 4;
    let mut frames = vec![];
    let mut seen = BTreeSet::new();
    let mut append = |label: &str, item: &Value| -> Option<()> {
        if label.is_empty()
            || label.len() > 180
            || !seen.insert(label.to_owned())
            || item["rotated"].as_bool() == Some(true)
            || frames.len() >= 240
        {
            return None;
        }
        let part = |key: &str| usize::try_from(item["frame"][key].as_u64()?).ok();
        let rect = [part("x")?, part("y")?, part("w")?, part("h")?];
        let ms = item["duration"].as_u64().unwrap_or(100).clamp(10, 60000) as f64;
        let frame = crop(&img, rect, ms, &mut budget)?;
        let mut hash = Sha256::new();
        for pixel in &frame.pixels.pixels {
            hash.update(pixel.to_array())
        }
        let info = format!("{rect:?} · {ms} ms · {:x}", hash.finalize());
        field(fields, &format!("Region · {label}"), &info);
        field(fields, &format!("Sprite {:03}", frames.len() + 1), label);
        field(fields, &format!("Frame {:03}", frames.len() + 1), &info);
        frames.push(frame);
        Some(())
    };
    if let Some(map) = value["frames"].as_object() {
        for (name, item) in map {
            append(name, item)?;
        }
    } else {
        for item in value["frames"].as_array()? {
            append(item["filename"].as_str()?, item)?;
        }
    }
    (!frames.is_empty()).then_some(plot::Plot::Animation(frames))
}

fn grid(data: &[u8], columns: usize, rows: usize, delay: usize) -> Result<Vec<Frame>, String> {
    if columns == 0 || rows == 0 || columns.saturating_mul(rows) > 240 {
        return Err("Select 1–240 frames.".into());
    }
    let img = sheet(data).ok_or("Use a raster sheet up to 1600 pixels on each edge.")?;
    if img.width() % columns != 0 || img.height() % rows != 0 {
        return Err("The grid must divide the image exactly.".into());
    }
    let (w, h) = (img.width() / columns, img.height() / rows);
    let mut budget = settings::current().frame_limit() / 4;
    (0..columns * rows)
        .map(|i| {
            crop(
                &img,
                [i % columns * w, i / columns * h, w, h],
                delay as f64,
                &mut budget,
            )
            .ok_or_else(|| "Invalid sprite region.".into())
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Sheets {
    config: Option<[usize; 3]>,
    slices: HistoryLoad<[Vec<Frame>; 2]>,
    active: bool,
    sequence: bool,
    automatic: bool,
}
impl Sheets {
    pub(super) fn controls<'a>(
        &'a mut self,
        ui: &mut Ui,
        sides: &[Asset; 2],
        root: &Path,
        sources: &[Source; 2],
    ) -> (bool, Option<&'a [Vec<Frame>; 2]>) {
        let mut reset = false;
        if !sides.iter().any(|s| {
            s.capabilities.image
                && s.fields.contains_key("Dimensions")
                && matches!(s.plot, plot::Plot::None)
        }) {
            return (false, None);
        }
        ui.collapsing("Sprite sheet", |ui| {
            let [cols, rows, ms] = self.config.get_or_insert([1, 1, 100]);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(cols).range(1..=240).prefix("Columns "));
                ui.add(egui::DragValue::new(rows).range(1..=240).prefix("Rows "));
                ui.add(egui::DragValue::new(ms).range(10..=60000).suffix(" ms"));
                if sources.iter().any(|s|numbered(s.name(),1).is_some()) && ui.button("Load sequence").on_hover_text("Read up to 32 consecutive numbered siblings from this version, stopping at a gap").clicked(){
                    self.automatic=false;
                    self.sequence=true;
                    self.active=true;
                    self.slices=Default::default();
                    reset=true;
                }
                if ui.button("Auto slice").on_hover_text("Detect equally sized frames separated by fully transparent gutters").clicked() {
                    self.automatic=true;
                    self.sequence=false;
                    self.active=true;
                    self.slices=Default::default();
                    reset=true;
                }
                if ui.button("Slice").clicked() {
                    self.automatic=false;
                    self.sequence=false;
                    self.active = true;
                    self.slices = Default::default();
                    reset = true;
                }
                if self.active && ui.button("Clear").clicked() {
                    self.active = false;
                    self.slices = Default::default();
                    reset = true;
                }
            });
            ui.weak("Row order · up to 240 frames · 1600 px per edge");
        });
        if !self.active {
            return (reset, None);
        }
        let [cols, rows, delay] = self.config.unwrap();
        let data = sides.each_ref().map(|a| a.bytes.clone());
        let automatic = self.automatic;
        let sequence = self.sequence;
        let root = root.to_owned();
        let sources = sources.clone();
        let result = self.slices.request(ui, false, move |cancelled| {
            let mut pair = [Vec::new(), Vec::new()];
            for ((output, input), source) in pair.iter_mut().zip(data).zip(sources) {
                if !input.is_empty() {
                    if automatic {
                        let image = sheet(&input).ok_or("Use a raster sheet up to 1600 pixels on each edge.")?;
                        *output = automatic_frames(&image,delay).ok_or("No uniform grid with transparent gutters found. Set columns and rows and choose Slice.")?;
                    } else if sequence {
                        *output = sequence_frames(&root, &source, &input, delay, cancelled)?;
                    } else {
                        *output = grid(&input, cols, rows, delay)?
                    }
                }
            }
            Ok(pair)
        });
        (reset, result.map(|v| &*v))
    }
}
#[test]
fn grid_and_atlas_regions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheet.png");
    let img = image::RgbaImage::from_fn(4, 2, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
    img.save(&path).unwrap();
    let data = fs::read(path).unwrap();
    let frames = grid(&data, 2, 2, 90).unwrap();
    assert_eq!(frames[3].pixels[(0, 0)].to_array(), [2, 1, 0, 255]);
    assert!(grid(&data, 3, 1, 90).is_err());
    assert!(grid(&data, 241, 1, 90).is_err());
    let mut value = serde_json::json!({"meta":{"image":"sheet.png"},"frames":{"idle":{"frame":{"x":2,"y":1,"w":2,"h":1}}}});
    let src = Source::Disk("atlas.json".into());
    let mut f = Fields::new();
    assert!(atlas(dir.path(), &src, &value, &mut f).is_some());
    let first = f["Region · idle"].clone();
    value["frames"]["idle"]["frame"]["x"] = 0.into();
    assert!(atlas(dir.path(), &src, &value, &mut f).is_some());
    assert_ne!(f["Region · idle"], first);
    value["frames"]["idle"]["frame"]["x"] = u64::MAX.into();
    assert!(atlas(dir.path(), &src, &value, &mut f).is_none());
}

// Only the numeric suffix changes. Source::related pins siblings to the
// originating index stage or commit without enumerating the checkout.
fn numbered(path: &str, delta: u32) -> Option<String> {
    let (stem, ext) = path.rsplit('/').next()?.rsplit_once('.')?;
    if !matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "webp"
    ) {
        return None;
    }
    let base = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &stem[base.len()..];
    if !(1..=9).contains(&digits.len()) {
        return None;
    }
    let n = digits.parse::<u32>().ok()?.checked_add(delta)?;
    Some(format!("{base}{n:0width$}.{ext}", width = digits.len()))
}
fn sequence_frames(
    root: &Path,
    src: &Source,
    first: &[u8],
    delay: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Frame>, String> {
    let mut frames = grid(first, 1, 1, delay)?;
    let size = frames[0].pixels.size;
    let mut limit = (32 * 1024 * 1024usize).saturating_sub(first.len());
    for i in 1..32 {
        if cancelled() {
            return Err("Cancelled".into());
        }
        let Some(other) = numbered(src.name(), i).and_then(|name| src.related(&name)) else {
            break;
        };
        if size[0] * size[1] * (i as usize + 1) > settings::current().frame_limit() / 4
            || limit == 0
        {
            break;
        }
        let Ok(bytes) = other.bytes(root, 8) else {
            break;
        };
        if bytes.len() > limit {
            break;
        }
        limit -= bytes.len();
        let next = sheet(&bytes).ok_or("Invalid sequence frame or image exceeds 1600 pixels")?;
        if next.size != size {
            return Err("Sequence images must have matching dimensions.".into());
        }
        frames.push(Frame {
            pixels: Arc::new(next),
            ms: delay as f64,
        });
    }
    Ok(frames)
}
#[test]
fn numbered_siblings_and_gaps() {
    assert_eq!(numbered("art/idle009.PNG", 1).unwrap(), "idle010.PNG");
    assert_eq!(numbered("art1/a.png", 1), None);
    let dir = tempfile::tempdir().unwrap();
    for i in [1, 2, 4] {
        image::RgbaImage::new(4, 4)
            .save(dir.path().join(format!("idle{i}.png")))
            .unwrap();
    }
    let src = Source::Disk("idle1.png".into());
    let bytes = src.bytes(dir.path(), 1).unwrap();
    let frames = sequence_frames(dir.path(), &src, &bytes, 50, &|| false).unwrap();
    assert_eq!(frames.len(), 2);
    assert!(sequence_frames(dir.path(), &src, &bytes, 50, &|| true).is_err());
}

// Accept only a regular Cartesian grid with a nonempty sprite in each cell.
fn automatic_frames(image: &egui::ColorImage, delay: usize) -> Option<Vec<Frame>> {
    fn runs(mask: Vec<bool>) -> Option<Vec<(usize, usize)>> {
        let mut regions = Vec::new();
        let mut start = None;
        for (i, on) in mask.into_iter().chain([false]).enumerate() {
            if on {
                start.get_or_insert(i);
            } else if let Some(x) = start.take() {
                regions.push((x, i - x));
            }
        }
        let width = regions.first()?.1;
        if regions.iter().any(|r| r.1 != width)
            || regions
                .windows(3)
                .any(|r| r[1].0 - r[0].0 != r[2].0 - r[1].0)
        {
            return None;
        }
        Some(regions)
    }
    let columns = runs(
        (0..image.width())
            .map(|x| (0..image.height()).any(|y| image[(x, y)].a() > 0))
            .collect(),
    )?;
    let rows = runs(
        (0..image.height())
            .map(|y| (0..image.width()).any(|x| image[(x, y)].a() > 0))
            .collect(),
    )?;
    if !(2..=240).contains(&columns.len().checked_mul(rows.len())?) {
        return None;
    }
    let mut frames = Vec::new();
    let mut budget = settings::current().frame_limit() / 4;
    for (y, h) in rows {
        for &(x, w) in &columns {
            let frame = crop(image, [x, y, w, h], delay as f64, &mut budget)?;
            if !frame.pixels.pixels.iter().any(|c| c.a() > 0) {
                return None;
            }
            frames.push(frame);
        }
    }
    Some(frames)
}

#[test]
fn automatic_slicing_rejects_ambiguous_gutters() {
    let mut img = egui::ColorImage::new([5, 5], Color32::WHITE);
    assert!(automatic_frames(&img, 100).is_none());
    for i in 0..5 {
        img[(2, i)] = Color32::TRANSPARENT;
        img[(i, 2)] = Color32::TRANSPARENT;
    }
    let frames = automatic_frames(&img, 95).unwrap();
    assert_eq!(frames.len(), 4);
    assert_eq!(frames[3].pixels.size, [2, 2]);
    assert_eq!(frames[0].ms, 95.);
    for y in 0..2 {
        for x in 0..2 {
            img[(x, y)] = Color32::TRANSPARENT;
        }
    }
    assert!(automatic_frames(&img, 100).is_none());
}
