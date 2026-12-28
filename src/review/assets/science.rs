use super::*;
use formats::field;
use plot::Plot;
use serde_json::Value;
fn long(data: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(i..)?.get(..4)?.try_into().ok()?) as usize)
}
pub(super) fn vox(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    if data.get(8..12)? != b"MAIN" {
        return None;
    }
    let mut rest = data.get(20..)?;
    for _ in 0..1024 {
        let len = long(rest, 4)?;
        let chunk = rest.get(12..)?.get(..len)?;
        match rest.get(..4)? {
            b"SIZE" => field(
                fields,
                "Voxel dimensions",
                &format!(
                    "{} × {} × {}",
                    long(chunk, 0)?,
                    long(chunk, 4)?,
                    long(chunk, 8)?
                ),
            ),
            b"XYZI" => {
                let count = long(chunk, 0)?;
                if count != (len - 4) / 4 {
                    return None;
                }
                field(fields, "Voxels", &count.to_string());
                for v in chunk[4..].chunks_exact(4).take(3000) {
                    field(
                        fields,
                        &format!("Voxel · {},{},{}", v[0], v[1], v[2]),
                        &format!("Palette {}", v[3]),
                    );
                }
                let mut more = rest.get(12 + len..)?;
                for _ in 0..1024 {
                    if more.len() < 12 {
                        break;
                    }
                    let n = long(more, 4)?;
                    let body = more.get(12..)?.get(..n)?;
                    if more.starts_with(b"RGBA") {
                        for (i, c) in body.chunks_exact(4).take(255).enumerate() {
                            field(
                                fields,
                                &format!("Palette {:03}", i + 1),
                                &format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3]),
                            );
                        }
                        break;
                    }
                    more = more.get(12 + n..)?;
                }
                let points = chunk[4..]
                    .chunks_exact(4)
                    .take(8192)
                    .map(|p| [p[0] as f32, p[2] as f32, p[1] as f32])
                    .collect();
                return Some(Plot::Points(points));
            }
            _ => {}
        }
        rest = rest.get(12 + len..)?;
    }
    None
}
pub(super) fn tensors(data: &[u8], fields: &mut Fields) -> Option<()> {
    let len = u64::from_le_bytes(data.get(..8)?.try_into().ok()?);
    if len > 1024 * 1024 {
        return None;
    }
    let end = 8 + len as usize;
    let header: Value = bounded::json(data.get(8..end)?)?;
    let body = data.get(end..)?;
    let mut spent = 0;
    let mut total = 0u64;
    for (name, v) in header.as_object()?.iter().take(2048) {
        if name == "__metadata__" {
            field(fields, "Model metadata", &v.to_string());
            continue;
        }
        let count = v["shape"]
            .as_array()?
            .iter()
            .try_fold(1u64, |n, d| n.checked_mul(d.as_u64()?))?;
        total = total.checked_add(count)?;
        field(fields, &format!("Parameters · {name}"), &count.to_string());
        let n = |idx: usize| usize::try_from(v["data_offsets"][idx].as_u64()?).ok();
        let bytes = body.get(n(0)?..n(1)?)?;
        spent += bytes.len();
        if spent > data.len() {
            return None;
        }
        field(
            fields,
            &format!("Tensor · {name}"),
            &format!(
                "{} {} · {:x}",
                v["dtype"].as_str()?,
                v["shape"],
                Sha256::digest(bytes)
            ),
        );
    }
    field(fields, "Sampled parameter count", &total.to_string());
    Some(())
}
pub(super) fn numpy(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let (start, len) = match data.get(6)? {
        1 => (
            10,
            u16::from_le_bytes(data.get(8..10)?.try_into().ok()?) as usize,
        ),
        2 | 3 => (12, long(data, 8)?),
        _ => return None,
    };
    if len > 65536 {
        return None;
    }
    let header = std::str::from_utf8(data.get(start..)?.get(..len)?).ok()?;
    field(fields, "NumPy header", header.trim());
    let size = if header.contains("'<f4'") {
        4
    } else if header.contains("'<f8'") {
        8
    } else {
        return None;
    };
    let mut values = vec![];
    let mut invalid = 0;
    field(
        fields,
        "Data type",
        if size == 4 { "float32" } else { "float64" },
    );
    if let Some((_, tail)) = header.split_once("shape") {
        if let Some((_, shape)) = tail.split_once('(') {
            field(fields, "Shape", shape.split(')').next().unwrap_or(""));
        }
    }
    for (index, item) in data[start + len..]
        .chunks_exact(size)
        .take(8192)
        .enumerate()
    {
        let v = if size == 4 {
            f32::from_le_bytes(item.try_into().ok()?) as f64
        } else {
            f64::from_le_bytes(item.try_into().ok()?)
        };
        if index < 1024 {
            field(fields, &format!("Value {index:04}"), &v.to_string())
        }
        if v.is_finite() {
            values.push((index, v))
        } else {
            invalid += 1;
        }
    }
    field(fields, "Nonfinite samples", &invalid.to_string());
    if values.is_empty() {
        return None;
    }
    let min = values.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    let max = values.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    field(
        fields,
        "Sample range",
        &format!("{min} to {max} · {} finite samples", values.len()),
    );
    let normalized =
        |v: f64| (v * 0.5 - min * 0.5) / (max * 0.5 - min * 0.5).max(f64::MIN_POSITIVE);
    let mut bins = [0usize; 16];
    let mut sum = 0.;
    for &(_, v) in &values {
        bins[((normalized(v) * 16.) as usize).min(15)] += 1;
        sum += v / values.len() as f64;
    }
    field(fields, "Finite mean", &format!("{:.6}", sum));
    field(fields, "Histogram · 16 bins", &format!("{bins:?}"));
    let len = (values.last()?.0 + 1) as f32;
    Some(Plot::Points(
        values
            .iter()
            .map(|&(i, v)| [i as f32 / len, normalized(v) as f32, 0.])
            .collect(),
    ))
}
#[test]
fn tensor_offsets() {
    let json = br#"{"A":{"dtype":"U8","shape":[1],"data_offsets":[0,1]}}"#;
    let mut data = (json.len() as u64).to_le_bytes().to_vec();
    data.extend(json);
    assert!(tensors(&data, &mut Fields::new()).is_none());
    data.push(42);
    let mut fields = Fields::new();
    tensors(&data, &mut fields).unwrap();
    assert!(fields.contains_key("Tensor · A"))
}

pub(super) fn npz(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let names = fields
        .keys()
        .filter_map(|key| key.strip_prefix("Entry · "))
        .filter(|name| name.ends_with(".npy"))
        .take(16)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut budget = 8 * 1024 * 1024;
    let mut view = None;
    for name in names {
        let Some(bytes) = composite::member(data, name.as_bytes(), budget) else {
            field(
                fields,
                &format!("Array · {name}"),
                "Unavailable or over budget",
            );
            continue;
        };
        budget -= bytes.len();
        let mut local = Fields::new();
        let plot = numpy(&bytes, &mut local);
        if view.is_none() && plot.is_some() {
            view = plot;
            field(fields, "Displayed array", &name)
        }
        for (k, v) in local {
            if !k.starts_with("Value ") || k.as_str() < "Value 0064" {
                field(fields, &format!("Array · {name}/{k}"), &v)
            }
        }
    }
    view
}
// Only read the protobuf wire types needed by ONNX. External tensor resources are never opened.
fn varint(input: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for n in 0..10 {
        let (&b, rest) = input.split_first()?;
        *input = rest;
        if n == 9 && b > 1 {
            return None;
        }
        value |= u64::from(b & 127) << (7 * n);
        if b < 128 {
            return Some(value);
        }
    }
    None
}
fn proto<'a>(
    mut bytes: &'a [u8],
    mut visit: impl FnMut(u64, u64, &'a [u8]) -> Option<()>,
) -> Option<()> {
    for _ in 0..32768 {
        if bytes.is_empty() {
            return Some(());
        }
        let tag = varint(&mut bytes)?;
        if tag < 8 {
            return None;
        }
        let mut n = 0;
        let len = match tag & 7 {
            0 => {
                n = varint(&mut bytes)?;
                0
            }
            1 => 8,
            2 => usize::try_from(varint(&mut bytes)?).ok()?,
            5 => 4,
            _ => return None,
        };
        let (value, rest) = bytes.split_at_checked(len)?;
        visit(tag >> 3, n, value)?;
        bytes = rest;
    }
    None
}
fn label(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(192)]).into_owned()
}
pub(super) fn onnx(data: &[u8], fields: &mut Fields) -> Option<Plot> {
    let mut graph = None;
    proto(data, |id, n, value| {
        match id {
            1 => field(fields, "IR version", &n.to_string()),
            2 => field(fields, "Producer", &label(value)),
            3 => field(fields, "Producer version", &label(value)),
            7 => graph = Some(value),
            _ => {}
        }
        Some(())
    })?;
    let (mut nodes, mut tensors, mut total) = (0, 0, 0u64);
    let mut diagram = diagram::Graph::default();
    let mut producers = BTreeMap::<String, String>::new();
    proto(graph?, |id, _, bytes| {
        match id {
            1 if nodes < 2048 => {
                let mut name = String::new();
                let mut op = String::new();
                let mut inputs = vec![];
                let mut outputs = vec![];
                proto(bytes, |key, _, v| {
                    match key {
                        1 if inputs.len() < 12 => inputs.push(label(v)),
                        2 if outputs.len() < 12 => outputs.push(label(v)),
                        3 => name = label(v),
                        4 => op = label(v),
                        _ => {}
                    }
                    Some(())
                })?;
                field(
                    fields,
                    &format!("Layer {nodes:04} · {name}"),
                    &format!("{op} · {} → {}", inputs.join(", "), outputs.join(", ")),
                );
                if nodes < 256 {
                    let id = format!("L{nodes:04}");
                    diagram.add(&id, &format!("{op} {name}"));
                    for input in inputs.iter().filter(|v| !v.is_empty()) {
                        if let Some(from) = producers.get(input) {
                            diagram.connect(from, &id)
                        }
                    }
                    for output in outputs.into_iter().filter(|v| !v.is_empty()) {
                        producers.insert(output, id.clone());
                    }
                }
                nodes += 1;
            }
            2 => field(fields, "Graph", &label(bytes)),
            5 if tensors < 2048 => {
                let mut name = String::new();
                let mut shape = vec![];
                let mut dtype = 0;
                proto(bytes, |key, n, mut v| {
                    match key {
                        1 => {
                            if v.is_empty() {
                                shape.push(n)
                            } else {
                                while !v.is_empty() && shape.len() <= 64 {
                                    shape.push(varint(&mut v)?)
                                }
                            }
                            if shape.len() > 64 {
                                return None;
                            }
                        }
                        2 => dtype = n,
                        8 => name = label(v),
                        _ => {}
                    }
                    Some(())
                })?;
                let count = shape.iter().try_fold(1u64, |n, d| n.checked_mul(*d))?;
                total = total.checked_add(count)?;
                field(
                    fields,
                    &format!("Tensor · {name}"),
                    &format!("ONNX type {dtype} · {shape:?} · {count} values"),
                );
                tensors += 1;
            }
            _ => {}
        }
        Some(())
    })?;
    field(fields, "Sampled parameter count", &total.to_string());
    field(fields, "Layers inspected", &nodes.to_string());
    Some(diagram::finish(diagram, fields).unwrap_or_default())
}
#[test]
fn model_headers() {
    let mut f = Fields::new();
    let model = b"\x08\x08\x3a\x0e\x0a\x05\x22\x03Add\x2a\x05\x08\x06\x42\x01w";
    assert!(matches!(onnx(model, &mut f), Some(Plot::Graph(_))));
    assert_eq!(f["Sampled parameter count"], "6");
    assert!(onnx(&model[..model.len() - 1], &mut f).is_none());
    assert!(varint(&mut &[255u8; 12][..]).is_none());
}

#[derive(Default)]
pub(super) struct Slice {
    index: usize,
    numbers: bool,
    grid: bool,
    data: HistoryLoad<[Option<Volume>; 2]>,
}
enum Volume {
    Array {
        w: usize,
        h: usize,
        d: usize,
        start: usize,
        size: usize,
    },
    Voxels(BTreeMap<usize, Vec<[u8; 4]>>),
}
impl Volume {
    fn read(data: &[u8]) -> Option<Self> {
        if data.starts_with(b"VOX ") && data.get(8..12)? == b"MAIN" {
            let mut rest = data.get(20..)?;
            for _ in 0..1024 {
                let len = long(rest, 4)?;
                let chunk = rest.get(12..)?.get(..len)?;
                if rest.starts_with(b"XYZI") {
                    if long(chunk, 0)?.checked_mul(4)?.checked_add(4)? != len {
                        return None;
                    }
                    let mut layers = BTreeMap::<usize, Vec<[u8; 4]>>::new();
                    for p in chunk[4..].chunks_exact(4).take(65536) {
                        layers
                            .entry(p[2] as usize)
                            .or_default()
                            .push(p.try_into().ok()?);
                    }
                    return Some(Self::Voxels(layers));
                }
                rest = rest.get(12 + len..)?;
            }
            return None;
        }
        if !data.starts_with(b"\x93NUMPY") {
            return None;
        }
        let (start, len) = match data.get(6)? {
            1 => (
                10,
                u16::from_le_bytes(data.get(8..10)?.try_into().ok()?) as usize,
            ),
            2 | 3 => (12, long(data, 8)?),
            _ => return None,
        };
        if len > 65536 {
            return None;
        }
        let header = std::str::from_utf8(data.get(start..)?.get(..len)?).ok()?;
        if !header
            .split_once("fortran_order")?
            .1
            .split_once(':')?
            .1
            .trim_start()
            .starts_with("False")
        {
            return None;
        }
        let size = if header.contains("'<f4'") {
            4
        } else if header.contains("'<f8'") {
            8
        } else {
            return None;
        };
        let shape = header
            .split_once("shape")?
            .1
            .split_once('(')?
            .1
            .split_once(')')?
            .0;
        let dims = shape
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .take(4)
            .map(str::parse::<usize>)
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let (d, h, w) = match dims.as_slice() {
            [w] => (1, 1, *w),
            [h, w] => (1, *h, *w),
            [d, h, w] => (*d, *h, *w),
            _ => return None,
        };
        let bytes = d.checked_mul(h)?.checked_mul(w)?.checked_mul(size)?;
        if bytes == 0 || bytes != data.len() - start - len {
            return None;
        }
        Some(Self::Array {
            w,
            h,
            d,
            start: start + len,
            size,
        })
    }
    fn depth(&self) -> usize {
        match self {
            Self::Array { d, .. } => *d,
            Self::Voxels(v) => v.keys().next_back().map_or(1, |k| k + 1),
        }
    }
    fn cells(&self, data: &[u8], z: usize) -> Vec<(usize, usize, f64)> {
        match self {
            Self::Voxels(layers) => layers
                .get(&z)
                .into_iter()
                .flatten()
                .map(|p| (p[0] as usize, p[1] as usize, p[3] as f64))
                .collect(),
            &Self::Array {
                w,
                h,
                d,
                start,
                size,
            } => {
                let mut out = vec![];
                if z >= d {
                    return out;
                }
                for y in 0..h.min(64) {
                    for x in 0..w.min(64) {
                        let at = start + ((z * h + y) * w + x) * size;
                        let Some(chunk) = data.get(at..at + size) else {
                            return out;
                        };
                        let v = if size == 4 {
                            f32::from_le_bytes(chunk.try_into().unwrap()) as f64
                        } else {
                            f64::from_le_bytes(chunk.try_into().unwrap())
                        };
                        out.push((x, y, v))
                    }
                }
                out
            }
        }
    }
}
impl Slice {
    pub(super) fn draw(&mut self, ui: &mut Ui, tools: &mut Ui, sides: &[Asset; 2]) {
        if !sides
            .iter()
            .any(|s| s.fields.contains_key("Voxels") || s.fields.contains_key("NumPy header"))
        {
            return;
        }
        ui.collapsing("Slice inspection",|ui|{
            let inputs=sides.each_ref().map(|s|s.bytes.clone());
            let Some(volumes)=self.data.get(ui,move||Ok(inputs.map(|data|Volume::read(&data))))else{return};
            let depth=volumes.iter().flatten().map(Volume::depth).max().unwrap_or(0);
            if depth==0{ui.weak("Requires C-order float arrays of rank 1–3 or XYZI voxels.");return}
            chrome::heading(tools,"Slice");
            tools.horizontal_wrapped(|ui|{
                ui.add(egui::Slider::new(&mut self.index,0..=depth-1).text("Slice"));
                ui.checkbox(&mut self.grid,"Grid");
                ui.checkbox(&mut self.numbers,"Table");
            });
            ui.weak("First 64 × 64 array cells or first 65536 voxels · hover for coordinates and value or palette index");
            let cells:[Vec<_>;2]=std::array::from_fn(|i|volumes[i].as_ref().map(|v|v.cells(&sides[i].bytes,self.index)).unwrap_or_default());
            let dim=cells.iter().flatten().map(|(x,y,_)|(*x).max(*y)+1).max().unwrap_or(1);
            let mut low=f64::MAX;
            let mut high=f64::MIN;
            for &(_,_,v) in cells.iter().flatten(){
                if v.is_finite(){low=low.min(v);high=high.max(v)}
            }
            if self.numbers{
                ScrollArea::both().id_salt("slices").max_height(160.).show_rows(ui,18.,cells[0].len().max(cells[1].len()),|ui,range|{
                    for row in range{
                        ui.horizontal(|ui|{
                            for side in &cells{
                                ui.monospace(side.get(row).map_or_else(||"—".into(),|(x,y,v)|format!("({x},{y}) {v}")));
                            }
                        });
                    }
                });
                return
            }
            ui.columns(2,|cols|{
                for (i,ui) in cols.iter_mut().enumerate(){
                    ui.label(["Before","After"][i]);
                    if volumes[i].is_none(){ui.weak("Unavailable");continue}
                    let edge=ui.available_width().clamp(1.,256.);
                    let step=edge/dim as f32;
                    let (r,response)=ui.allocate_exact_size(egui::vec2(edge,edge),egui::Sense::hover());
                    let painter=ui.painter_at(r);
                    for &(x,y,v) in &cells[i]{
                        let c=if matches!(&volumes[i],Some(Volume::Voxels(_))){
                            sides[i].fields.get(&format!("Palette {:03}",v as usize)).and_then(|s|u32::from_str_radix(s.strip_prefix('#')?,16).ok().map(|n|{
                                let [r,g,b,a]=n.to_be_bytes();
                                Color32::from_rgba_unmultiplied(r,g,b,a)
                            })).unwrap_or_else(||Color32::from_gray(v as u8))
                        }else if !v.is_finite(){Color32::GRAY}else{
                            let n=((v*0.5-low*0.5)/(high*0.5-low*0.5).max(f64::MIN_POSITIVE)*255.) as u8;
                            Color32::from_rgb(n,96,255-n)
                        };
                        let cell=egui::Rect::from_min_size(r.min+egui::vec2(x as f32*step,y as f32*step),egui::vec2(step,step));
                        painter.rect_filled(if self.grid&&step>=4.{cell.shrink(0.5)}else{cell},0.,c);
                        if response.hover_pos().is_some_and(|p|cell.contains(p)){
                            response.clone().on_hover_text(format!("({x},{y}) {v}"));
                        }
                    }
                }
            });
        });
    }
}
#[test]
fn finite_samples_retain_indices_and_slice_bounds() {
    let header = b"{'descr': '<f4', 'fortran_order': False, 'shape': (2,1,2)}";
    let mut data = b"\x93NUMPY\x01\x00".to_vec();
    data.extend((header.len() as u16).to_le_bytes());
    data.extend(header);
    for v in [f32::NAN, 1., 2., 3.] {
        data.extend(v.to_le_bytes())
    }
    let volume = Volume::read(&data).unwrap();
    assert_eq!(volume.cells(&data, 1), vec![(0, 0, 2.), (1, 0, 3.)]);
    assert!(volume.cells(&data, 2).is_empty());
    let mut f = Fields::new();
    numpy(&data, &mut f).unwrap();
    assert_eq!(f["Value 0001"], "1");
    data.pop();
    assert!(Volume::read(&data).is_none());
}

pub(super) fn binvox(data: &[u8], f: &mut Fields) -> Option<Plot> {
    let end = data
        .get(..data.len().min(1024))?
        .windows(5)
        .position(|w| w == b"data\n")?;
    let mut header = std::str::from_utf8(&data[..end]).ok()?.lines();
    if header.next()? != "#binvox 1" {
        return None;
    }
    let mut dim = header
        .find_map(|s| s.strip_prefix("dim "))?
        .split_whitespace();
    let mut next = || {
        dim.next()?
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=1024).contains(n))
    };
    let (x, y, z) = (next()?, next()?, next()?);
    let volume = x * y * z;
    let mut index = 0usize;
    let mut filled = 0usize;
    let mut points = Vec::new();
    let records = &data[end + 5..];
    if records.len() % 2 != 0 || records.len() > 4 * 1024 * 1024 {
        return None;
    }
    for pair in records.chunks_exact(2) {
        let n = usize::from(pair[1]);
        if n == 0 || pair[0] > 1 || index + n > volume {
            return None;
        }
        if pair[0] == 1 {
            filled += n;
            for k in (index..index + n).take(32000 - points.len()) {
                points.push([(k / (y * z)) as f32, (k % y) as f32, ((k / y) % z) as f32]);
            }
        }
        index += n;
    }
    if index != volume {
        return None;
    }
    formats::field(f, "Voxel grid", &format!("{x} × {y} × {z}"));
    formats::field(f, "Occupied voxels", &filled.to_string());
    formats::field(f, "Points shown", &points.len().to_string());
    Some(Plot::Points(points))
}
#[test]
fn voxel_runs_respect_dimensions() {
    let mut f = Fields::new();
    assert!(binvox(b"#binvox 1\ndim 2 2 2\ndata\n\0\x06\x01\x02", &mut f).is_some());
    assert_eq!(f["Occupied voxels"], "2");
    assert!(binvox(b"#binvox 1\ndim 2 2 2\ndata\n\x01\x09", &mut f).is_none());
}
