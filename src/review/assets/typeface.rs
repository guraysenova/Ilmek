use super::*;
#[derive(Clone)]
pub(super) struct Sample {
    pub text: String,
    pub size: u16,
    pub grid: bool,
    face: u32,
    weight: Option<f32>,
    pub paper: [u8; 3],
    pub ink: [u8; 3],
}
impl Default for Sample {
    fn default() -> Self {
        Self {
            text: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!?".into(),
            size: 64,
            grid: false,
            face: 0,
            weight: None,
            paper: [255; 3],
            ink: [20, 25, 42],
        }
    }
}
#[derive(Default)]
pub(super) struct View {
    sample: Sample,
    pending: Option<HistoryLoad<[Option<(plot::Plot, Fields)>; 2]>>,
}
impl View {
    pub(super) fn controls(&mut self, ui: &mut Ui, pair: &mut Pair) -> bool {
        if !pair.sides.iter().any(|s| s.fields.contains_key("Glyphs")) {
            return false;
        }
        ui.collapsing("Font specimen",|ui|{
            ui.add(chrome::field(&mut self.sample.text).char_limit(128).desired_width(ui.available_width()));
            ui.horizontal_wrapped(|ui|{
                for (name,text) in [("Latin","Aa Bb Cc 0123456789 !?.,:;"),("Unicode","İlmek çğıöşü Ą É Å Ω Ж 漢字"),("Bidirectional","ABC אבג 123"),("Punctuation","!@#$%&*(){}[]<>/+=?")]{if ui.button(name).clicked(){self.sample.text=text.into()}}
                ui.add(egui::Slider::new(&mut self.sample.size,12..=160).suffix(" px"));
                let faces=pair.sides.iter().filter_map(|a|a.fields.get("Faces")?.parse::<u32>().ok()).min().unwrap_or(1).min(256);
                if faces>1{ui.add(egui::Slider::new(&mut self.sample.face,0..=faces-1).text("Face index"));}
                if pair.sides.iter().any(|a|a.fields.contains_key("Axis · wght")){
                    ui.add(egui::Slider::new(self.sample.weight.get_or_insert(400.),1.0..=1000.).text("Weight"));
                }
                ui.checkbox(&mut self.sample.grid,"Glyph grid");
                ui.label("Ink");ui.color_edit_button_srgb(&mut self.sample.ink);
                ui.label("Paper");ui.color_edit_button_srgb(&mut self.sample.paper);
                if ui.button("Swap colors").clicked(){std::mem::swap(&mut self.sample.ink,&mut self.sample.paper);}
                if ui.button("Render sample").clicked(){self.pending=Some(HistoryLoad::Idle);}
            });
            ui.weak("Unicode visual order · sampled kerning · no contextual shaping · search U+ in properties to inspect characters");
        });
        let Some(load) = &mut self.pending else {
            return false;
        };
        let input = pair.sides.each_ref().map(|s| s.bytes.clone());
        let sample = self.sample.clone();
        let Some(output) = load.get(ui, move || {
            Ok(input.map(|data| {
                let font = unpack(&data)?;
                let mut face = ttf_parser::Face::parse(&font, sample.face).ok()?;
                if let Some(w) = sample.weight {
                    let _ = face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), w);
                }
                let mut fields = Fields::new();
                formats::field(&mut fields, "Rendered face", &sample.face.to_string());
                let picture = drawing::specimen(&face, &mut fields, &sample);
                Some((picture, fields))
            }))
        }) else {
            return false;
        };
        for (asset, result) in pair.sides.iter_mut().zip(output) {
            if let Some((picture, fields)) = result.take() {
                asset.plot = picture;
                asset.fields.retain(|key, _| {
                    !key.starts_with("U+")
                        && !key.starts_with("Outline · ")
                        && !key.starts_with("Kerning · ")
                });
                asset.fields.extend(fields);
            }
        }
        pair.keys = pair
            .sides
            .iter()
            .flat_map(|a| a.fields.keys().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.pending = None;
        true
    }
}
#[test]
fn bundled_outline_sample() {
    let fonts = egui::FontDefinitions::default();
    let face = fonts
        .font_data
        .values()
        .filter_map(|f| ttf_parser::Face::parse(f.font.as_ref(), 0).ok())
        .find(|f| f.glyph_index('A').is_some())
        .unwrap();
    let mut fields = Fields::new();
    let sample = Sample {
        text: "A".into(),
        ..Default::default()
    };
    let picture = drawing::specimen(&face, &mut fields, &sample);
    assert!(matches!(picture, plot::Plot::Animation(_)));
    assert!(fields.contains_key("U+0041"));
    assert!(fields.contains_key("Outline · A"));
    let mut other = Fields::new();
    drawing::specimen(
        &face,
        &mut other,
        &Sample {
            text: "B".into(),
            ..sample
        },
    );
    assert_ne!(fields["Outline · A"], other["Outline · B"]);
}

pub(super) fn unpack(d: &[u8]) -> Option<std::borrow::Cow<'_, [u8]>> {
    use std::io::Read;
    if d.starts_with(b"wOF2") {
        return woff2(d).map(std::borrow::Cow::Owned);
    }
    if !d.starts_with(b"wOFF") {
        return Some(std::borrow::Cow::Borrowed(d));
    }
    let u32at =
        |at: usize| Some(u32::from_be_bytes(d.get(at..)?.get(..4)?.try_into().ok()?) as usize);
    let n = u16::from_be_bytes(d.get(12..14)?.try_into().ok()?) as usize;
    let size = u32at(16)?;
    if !(1..=256).contains(&n) || size > 16 * 1024 * 1024 || u32at(8)? != d.len() {
        return None;
    }
    let mut out = vec![0u8; 12 + n * 16];
    out[..4].copy_from_slice(d.get(4..8)?);
    let power = n.ilog2();
    let range = 16usize << power;
    for (i, v) in [n, range, power as usize, n * 16 - range]
        .into_iter()
        .enumerate()
    {
        out[4 + i * 2..6 + i * 2].copy_from_slice(&(v as u16).to_be_bytes())
    }
    let mut compressed = 0usize;
    for i in 0..n {
        let j = 44 + 20 * i;
        let dest = 12 + 16 * i;
        let offset = u32at(j + 4)?;
        let len = u32at(j + 8)?;
        let raw = u32at(j + 12)?;
        let start = out.len();
        compressed = compressed.checked_add(len)?;
        if compressed > d.len() || raw < len || start + raw > size {
            return None;
        }
        let data = d.get(offset..)?.get(..len)?;
        out[dest..dest + 4].copy_from_slice(d.get(j..)?.get(..4)?);
        out[dest + 4..dest + 8].copy_from_slice(d.get(j + 16..j + 20)?);
        out[dest + 8..dest + 12].copy_from_slice(&(start as u32).to_be_bytes());
        out[dest + 12..dest + 16].copy_from_slice(&(raw as u32).to_be_bytes());
        if len == raw {
            out.extend_from_slice(data)
        } else {
            flate2::read::ZlibDecoder::new(data)
                .take(raw as u64 + 1)
                .read_to_end(&mut out)
                .ok()?;
            if out.len() != start + raw {
                return None;
            }
        }
        out.resize(out.len().next_multiple_of(4), 0);
    }
    (size == out.len()).then_some(std::borrow::Cow::Owned(out))
}
pub(super) fn bitmap(root: &Path, src: &Source, d: &[u8], f: &mut Fields) -> Option<plot::Plot> {
    let mut page = None;
    for line in std::str::from_utf8(d).ok()?.lines().take(4096) {
        let line = line.trim();
        if line.len() > 2048 {
            continue;
        }
        if line.starts_with("page id=0 ") {
            page = line.split_once("file=\"")?.1.split_once('"').map(|p| p.0)
        }
        if let Some(value) = line.strip_prefix("char id=") {
            let id = value.split_whitespace().next()?.parse::<u32>().ok()?;
            formats::field(f, &format!("U+{id:04X}"), line)
        } else if let Some(v) = line.strip_prefix("kerning first=") {
            if let Some((pair, amount)) = v.split_once(" amount=") {
                formats::field(f, &format!("Kerning · {pair}"), amount)
            }
        } else if line.starts_with("info ") || line.starts_with("common ") {
            formats::field(f, line.split_whitespace().next()?, line)
        }
    }
    let name = page?;
    let key = format!("Resource · {name}");
    formats::field(f, &key, "Missing or unavailable bitmap font atlas");
    let bytes = src.related(name)?.bytes(root, 8).ok()?;
    let image = sprites::sheet(&bytes)?;
    formats::field(f, &key, &format!("{:x}", Sha256::digest(&bytes)));
    Some(plot::Plot::Animation(vec![animation::Frame {
        pixels: std::sync::Arc::new(image),
        ms: 0.,
    }]))
}
#[test]
fn woff_directory_and_limit() {
    let mut d = vec![0; 68];
    d[..4].copy_from_slice(b"wOFF");
    d[13] = 1;
    d[44..48].copy_from_slice(b"test");
    for (p, n) in [(8, 68u32), (16, 32), (48, 64), (52, 4), (56, 4)] {
        d[p..p + 4].copy_from_slice(&n.to_be_bytes())
    }
    assert_eq!(&unpack(&d).unwrap()[12..16], b"test");
    d[16] = 2;
    assert!(unpack(&d).is_none());
}

pub(super) fn visual_order(text: &str) -> String {
    let info = unicode_bidi::BidiInfo::new(text, None);
    let mut out = String::new();
    for para in &info.paragraphs {
        out.push_str(&info.reorder_line(para, para.range.clone()));
    }
    out
}
#[test]
fn mixed_direction_sample() {
    assert_eq!(visual_order("ABC אבג"), "ABC גבא");
    assert_eq!(visual_order("a😀b"), "a😀b");
}

// Rebuild a transient SFNT directory for ttf-parser. Only untransformed WOFF2
// tables are copied. Never install the font or pass it to a system font API.
fn woff2(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    const TAGS: &[&[u8; 4]] = &[
        b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"OS/2", b"post", b"cvt ", b"fpgm",
        b"glyf", b"loca", b"prep", b"CFF ", b"VORG", b"EBDT", b"EBLC", b"gasp", b"hdmx", b"kern",
        b"LTSH", b"PCLT", b"VDMX", b"vhea", b"vmtx", b"BASE", b"GDEF", b"GPOS", b"GSUB", b"EBSC",
        b"JSTF", b"MATH", b"CBDT", b"CBLC", b"COLR", b"CPAL", b"SVG ", b"sbix", b"acnt", b"avar",
        b"bdat", b"bloc", b"bsln", b"cvar", b"fdsc", b"feat", b"fmtx", b"fvar", b"gvar", b"hsty",
        b"just", b"lcar", b"mort", b"morx", b"opbd", b"prop", b"trak", b"Zapf", b"Silf", b"Glat",
        b"Gloc", b"Feat", b"Sill",
    ];
    let long =
        |i: usize| Some(u32::from_be_bytes(data.get(i..)?.get(..4)?.try_into().ok()?) as usize);
    let n = u16::from_be_bytes(data.get(12..14)?.try_into().ok()?) as usize;
    let size = long(16)?;
    if !(1..=256).contains(&n)
        || size > 16 * 1024 * 1024
        || long(8)? != data.len()
        || !matches!(data.get(4..8)?, b"OTTO" | b"\0\x01\0\0")
    {
        return None;
    }
    let mut input = data.get(48..)?;
    let mut entries = BTreeMap::new();
    let mut length = 0usize;
    let mut expected = 12 + n * 16;
    for _ in 0..n {
        let flags = input.first().copied()?;
        input = &input[1..];
        let tag = if flags & 63 == 63 {
            let (tag, tail) = input.split_at_checked(4)?;
            input = tail;
            tag.try_into().ok()?
        } else {
            *TAGS[(flags & 63) as usize]
        };
        let transform = flags >> 6;
        if transform
            != if matches!(&tag, b"glyf" | b"loca") {
                3
            } else {
                0
            }
        {
            return None;
        }
        let mut len = 0usize;
        for i in 0..5 {
            let b = *input.first()?;
            input = &input[1..];
            if (i == 0 && b == 128) || (i == 4 && b >= 128) {
                return None;
            }
            len = len.checked_mul(128)?.checked_add(usize::from(b & 127))?;
            if len > size {
                return None;
            }
            if b < 128 {
                break;
            }
        }
        if entries.insert(tag, (length, len)).is_some() {
            return None;
        }
        length += len;
        expected += len.next_multiple_of(4);
        if expected > size {
            return None;
        }
    }
    if expected != size {
        return None;
    }
    let mut decoded = Vec::with_capacity(length);
    brotli_decompressor::Decompressor::new(input.get(..long(20)?)?, 8192)
        .take(length as u64 + 1)
        .read_to_end(&mut decoded)
        .ok()?;
    if decoded.len() != length {
        return None;
    }
    let mut sfnt = vec![0; 12 + n * 16];
    sfnt[..4].copy_from_slice(&data[4..8]);
    let power = n.ilog2();
    let range = 16 << power;
    for (i, num) in [n, range, power as usize, n * 16 - range]
        .into_iter()
        .enumerate()
    {
        sfnt[4 + 2 * i..6 + 2 * i].copy_from_slice(&(num as u16).to_be_bytes());
    }
    for (i, (tag, (start, len))) in entries.into_iter().enumerate() {
        let offset = sfnt.len() as u32;
        let dir = 12 + 16 * i;
        sfnt[dir..dir + 4].copy_from_slice(&tag);
        sfnt[dir + 8..dir + 12].copy_from_slice(&offset.to_be_bytes());
        sfnt[dir + 12..dir + 16].copy_from_slice(&(len as u32).to_be_bytes());
        sfnt.extend(&decoded[start..start + len]);
        sfnt.resize(sfnt.len().next_multiple_of(4), 0);
    }
    Some(sfnt)
}
#[test]
fn woff2_plain_table_and_transform_rejection() {
    let mut d = b"wOF2OTTO".to_vec();
    d.resize(48, 0);
    d[11] = 57;
    d[13] = 1;
    d[19] = 32;
    d[23] = 7;
    d.extend([5, 3, 11, 1, 128, 97, 98, 99, 3]);
    let font = unpack(&d).unwrap();
    assert_eq!(&font[12..16], b"name");
    assert_eq!(&font[28..31], b"abc");
    d[48] = 10;
    assert!(unpack(&d).is_none());
    d[48] = 5;
    d[49] = 2;
    assert!(unpack(&d).is_none());
}
