//! Embedded PNG/JPEG resources, opened one at a time without resolving links.
use super::*;
use formats::field;
fn syncsafe(b: &[u8]) -> Option<usize> {
    b.iter()
        .try_fold(0usize, |a, &x| (x < 128).then_some((a << 7) | x as usize))
}
fn art(data: &[u8]) -> Option<&[u8]> {
    if !data.starts_with(b"ID3") || !matches!(data.get(3)?, 3 | 4) || data.get(5)? & 0xc0 != 0 {
        return None;
    }
    let size = syncsafe(data.get(6..10)?)?;
    let mut frames = data.get(10..)?.get(..size)?;
    for _ in 0..512 {
        let len = if data[3] == 4 {
            syncsafe(frames.get(4..8)?)?
        } else {
            u32::from_be_bytes(frames.get(4..8)?.try_into().ok()?) as usize
        };
        let body = frames.get(10..)?.get(..len)?;
        if frames.starts_with(b"APIC") && frames[9] == 0 && len <= 4 * 1024 * 1024 {
            let wide = matches!(body.first()?, 1 | 2);
            let mime = body.get(1..)?.iter().position(|b| *b == 0)?;
            let desc = body.get(mime + 3..)?;
            let pic = if wide {
                desc.get((desc.chunks_exact(2).position(|b| b == [0, 0])? + 1) * 2..)?
            } else {
                desc.get(desc.iter().position(|b| *b == 0)? + 1..)?
            };
            return Some(pic);
        }
        frames = frames.get(10 + len..)?;
    }
    None
}
fn outputs(bytes: &[u8], mut visit: impl FnMut(String, &str)) {
    if bytes.len() > 2 * 1024 * 1024 {
        return;
    }
    let Some(v) = bounded::json(bytes) else {
        return;
    };
    let mut remaining = 64;
    for (i, cell) in v["cells"]
        .as_array()
        .into_iter()
        .flatten()
        .take(512)
        .enumerate()
    {
        for (j, output) in cell["outputs"]
            .as_array()
            .into_iter()
            .flatten()
            .take(32)
            .enumerate()
        {
            for kind in ["image/png", "image/jpeg"] {
                if let Some(text) = output["data"][kind].as_str() {
                    visit(format!("Cell {} · output {} · {kind}", i + 1, j + 1), text);
                    remaining -= 1;
                    if remaining == 0 {
                        return;
                    }
                }
            }
        }
    }
}
const PREFIX: &str = "Embedded picture · ";
pub(super) fn metadata(bytes: &[u8], f: &mut Fields) {
    resources::inspect(bytes, f, PREFIX);
    if let Some(pic) = art(bytes) {
        field(
            f,
            &format!("{PREFIX}Album artwork"),
            &format!("{:x}", Sha256::digest(pic)),
        )
    }
    if f.contains_key("Notebook cells") {
        outputs(bytes, |name, raw| {
            field(
                f,
                &format!("{PREFIX}{name}"),
                &format!("{:x}", Sha256::digest(raw.as_bytes())),
            )
        });
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let names = f
            .iter()
            .filter_map(|(k, v)| {
                let name = k.strip_prefix("Entry · ")?;
                (archive::safe(name)
                    && matches!(registry::extension(name).as_str(), "png" | "jpg" | "jpeg"))
                .then(|| (name.to_owned(), v.clone()))
            })
            .take(128)
            .collect::<Vec<_>>();
        for (name, desc) in names {
            field(f, &format!("{PREFIX}{name}"), &desc)
        }
    }
}
fn picture(bytes: &[u8], name: &str) -> Option<egui::ColorImage> {
    let data = if bytes.starts_with(b"PK\x03\x04") && archive::safe(name) {
        composite::member(bytes, name.as_bytes(), 4 * 1024 * 1024)?
    } else if bytes.starts_with(b"MZ") {
        resources::icon(bytes, name)?
    } else if name == "Album artwork" {
        art(bytes)?.to_vec()
    } else {
        let mut decoded = None;
        outputs(bytes, |id, text| {
            if id == name {
                decoded = scene::base64(
                    &text
                        .chars()
                        .filter(|c| !c.is_ascii_whitespace())
                        .collect::<String>(),
                )
            }
        });
        decoded?
    };
    if !matches!(
        image::guess_format(&data).ok()?,
        image::ImageFormat::Png | image::ImageFormat::Jpeg
    ) {
        return None;
    }
    Some(images::decode_format(data, false).ok()?.0)
}
#[derive(Default)]
pub(super) struct View {
    name: String,
    load: HistoryLoad<[Option<egui::ColorImage>; 2]>,
    textures: [Option<egui::TextureHandle>; 2],
}
impl View {
    pub fn draw(&mut self, ui: &mut Ui, tools: &mut Ui, sides: &[Asset; 2]) {
        let names = sides
            .iter()
            .flat_map(|s| s.fields.keys().filter_map(|k| k.strip_prefix(PREFIX)))
            .collect::<BTreeSet<_>>();
        let Some(&first) = names.first() else { return };
        ui.collapsing("Embedded pictures", |ui| {
            if self.name.is_empty() {
                self.name = first.into()
            }
            chrome::heading(tools, "Embedded picture");
            let old = self.name.clone();
            chrome::combo(tools, "picture name")
                .selected_text(&self.name)
                .show_ui(tools, |ui| {
                    for name in names {
                        ui.selectable_value(&mut self.name, name.into(), name);
                    }
                });
            if old != self.name {
                self.load = Default::default();
                self.textures = Default::default();
            }
            let name = self.name.clone();
            let data = sides.each_ref().map(|s| s.bytes.clone());
            let Some(pics) = self
                .load
                .get(ui, move || Ok(data.map(|d| picture(&d, &name))))
            else {
                return;
            };
            ui.columns(2, |cols| {
                for (i, col) in cols.iter_mut().enumerate() {
                    col.label(["Before", "After"][i]);
                    if let Some(img) = &pics[i] {
                        if self.textures[i].is_none() && !upload_fits(col.ctx(), img.size, None) {
                            col.weak("Embedded picture exceeds the texture budget.");
                            continue;
                        }
                        let tex = self.textures[i].get_or_insert_with(|| {
                            col.ctx()
                                .load_texture("embedded", img.clone(), Default::default())
                        });
                        let size = tex.size_vec2();
                        let scale =
                            chrome::fit(size, egui::vec2(col.available_width(), 220.)).min(1.);
                        col.add(egui::Image::new(&*tex).fit_to_exact_size(size * scale));
                    } else {
                        col.weak("Missing, invalid or over budget");
                    }
                }
            });
        });
    }
}
#[test]
fn album_and_notebook() {
    let mut id3 =
        b"ID3\x03\x00\x00\x00\x00\x00\x1aAPIC\x00\x00\x00\x10\x00\x00\x00image/png\x00\x03\x00abc"
            .to_vec();
    assert_eq!(art(&id3).unwrap(), b"abc");
    id3.pop();
    assert!(art(&id3).is_none());
    let notebook = |text: &str| {
        serde_json::json!({"cells":[{"outputs":[{"data":{"image/png":text}}]}]}).to_string()
    };
    let hashes = ["AQID", "BAUG"].map(|s| {
        let mut f = Fields::new();
        field(&mut f, "Notebook cells", "1");
        metadata(notebook(s).as_bytes(), &mut f);
        f
    });
    assert_ne!(hashes[0], hashes[1]);
}
