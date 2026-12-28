//! Classic 8-bit XCF. Follow a fixed image → layer → hierarchy → level → tile
//! path only. Masks, groups, indexed layers and custom blend modes are omitted.
use super::*;
use formats::field;
fn take<'a>(src: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (value, tail) = src.split_at_checked(n)?;
    *src = tail;
    Some(value)
}
fn word(src: &mut &[u8]) -> Option<usize> {
    Some(u32::from_be_bytes(take(src, 4)?.try_into().ok()?) as usize)
}
fn properties(src: &mut &[u8], mut visit: impl FnMut(usize, &[u8]) -> Option<()>) -> Option<()> {
    for _ in 0..256 {
        let key = word(src)?;
        let n = word(src)?;
        if key == 0 {
            return (n == 0).then_some(());
        }
        visit(key, take(src, n)?)?;
    }
    None
}
fn tile(mut src: &[u8], n: usize, bpp: usize, rle: bool) -> Option<Vec<u8>> {
    if !rle {
        return Some(take(&mut src, n * bpp)?.to_vec());
    }
    let mut dst = vec![0; n * bpp];
    for channel in 0..bpp {
        let mut pos = 0;
        while pos < n {
            let marker = usize::from(take(&mut src, 1)?[0]);
            let literal = marker >= 128;
            let mut run = if literal { 256 - marker } else { marker + 1 };
            if run == 128 {
                run = u16::from_be_bytes(take(&mut src, 2)?.try_into().ok()?) as usize;
            }
            if run == 0 || run > n - pos {
                return None;
            }
            let bytes = take(&mut src, if literal { run } else { 1 })?;
            for i in 0..run {
                dst[(pos + i) * bpp + channel] = bytes[if literal { i } else { 0 }];
            }
            pos += run;
        }
    }
    Some(dst)
}
fn dimensions(src: &mut &[u8]) -> Option<[usize; 2]> {
    let size = [word(src)?, word(src)?];
    size.iter().all(|n| (1..=4096).contains(n)).then_some(size)
}
fn pointer<'a>(data: &'a [u8], src: &mut &[u8]) -> Option<&'a [u8]> {
    let at = word(src)?;
    if at == 0 {
        return None;
    }
    data.get(at..)
}
pub(super) fn render(
    data: &[u8],
    fields: &mut Fields,
    solo: Option<u32>,
) -> Option<Vec<animation::Frame>> {
    let mut src = data.strip_prefix(b"gimp xcf ")?;
    if !matches!(
        take(&mut src, 5)?,
        b"file\0" | b"v001\0" | b"v002\0" | b"v003\0"
    ) {
        return None;
    }
    let [w, h] = dimensions(&mut src)?;
    if word(&mut src)? > 1 || w * h * 4 > settings::current().frame_limit() {
        return None;
    }
    let mut rle = false;
    properties(&mut src, |key, bytes| {
        if key == 17 {
            rle = match bytes {
                [0] => false,
                [1] => true,
                _ => return None,
            };
        }
        Some(())
    })?;
    let mut layers = vec![];
    loop {
        let offset = word(&mut src)?;
        if offset == 0 {
            break;
        }
        if layers.len() >= 128 {
            return None;
        }
        layers.push(offset);
    }
    if layers.is_empty() || solo.is_some_and(|n| n as usize >= layers.len()) {
        return None;
    }
    let mut canvas = egui::ColorImage::new([w, h], Color32::TRANSPARENT);
    let mut budget = 16_777_216usize;
    for (id, offset) in layers.into_iter().enumerate().rev() {
        if solo.is_some_and(|n| n as usize != id) {
            continue;
        }
        let mut layer = data.get(offset..)?;
        let [width, height] = dimensions(&mut layer)?;
        let kind = word(&mut layer)?;
        let bpp = *[3, 4, 1, 2].get(kind)?;
        let n = word(&mut layer)?;
        if n > 1024 {
            return None;
        }
        let name = String::from_utf8_lossy(take(&mut layer, n)?);
        let mut origin = [0i32; 2];
        let mut opacity = 255;
        let mut visible = true;
        properties(&mut layer, |key, mut val| {
            match key {
                6 => opacity = word(&mut val)?.min(255),
                7 if word(&mut val)? != 0 => return None,
                8 => visible = word(&mut val)? != 0,
                15 => origin = [word(&mut val)? as i32, word(&mut val)? as i32],
                29 => return None,
                _ => {}
            }
            Some(())
        })?;
        field(
            fields,
            &format!("Layer {id:03}"),
            &format!(
                "{} · {width} × {height} · opacity {opacity} · visible {visible} · {origin:?}",
                name.trim_end_matches('\0')
            ),
        );
        if !visible && solo.is_none() {
            continue;
        }
        let mut hierarchy = pointer(data, &mut layer)?;
        if word(&mut layer)? != 0
            || dimensions(&mut hierarchy)? != [width, height]
            || word(&mut hierarchy)? != bpp
        {
            return None;
        }
        let mut level = pointer(data, &mut hierarchy)?;
        if dimensions(&mut level)? != [width, height] {
            return None;
        }
        budget = budget.checked_sub(width * height)?;
        for y in (0..height).step_by(64) {
            for x in (0..width).step_by(64) {
                let cols = 64.min(width - x);
                let rows = 64.min(height - y);
                let pixels = tile(pointer(data, &mut level)?, cols * rows, bpp, rle)?;
                for (i, p) in pixels.chunks_exact(bpp).enumerate() {
                    let tx = origin[0] as i64 + (x + i % cols) as i64;
                    let ty = origin[1] as i64 + (y + i / cols) as i64;
                    if !(0..w as i64).contains(&tx) || !(0..h as i64).contains(&ty) {
                        continue;
                    }
                    let [r, g, b] = if kind >= 2 {
                        [p[0]; 3]
                    } else {
                        [p[0], p[1], p[2]]
                    };
                    let a = if kind % 2 == 1 {
                        usize::from(p[bpp - 1])
                    } else {
                        255
                    };
                    let top =
                        Color32::from_rgba_unmultiplied(r, g, b, ((a * opacity + 127) / 255) as u8)
                            .to_array();
                    let dest = &mut canvas[(tx as usize, ty as usize)];
                    let under = dest.to_array();
                    let [r, g, b, a] = std::array::from_fn(|j| {
                        top[j].saturating_add(
                            ((u16::from(under[j]) * u16::from(255 - top[3]) + 127) / 255) as u8,
                        )
                    });
                    *dest = Color32::from_rgba_premultiplied(r, g, b, a);
                }
            }
        }
        if word(&mut level)? != 0 {
            return None;
        }
    }
    Some(vec![animation::Frame {
        pixels: std::sync::Arc::new(canvas),
        ms: 0.,
    }])
}
#[test]
fn classic_layers_and_planes() {
    assert_eq!(tile(&[1, 8, 254, 3, 5], 2, 2, true).unwrap(), [8, 3, 8, 5]);
    assert!(tile(&[127, 0, 0], 1, 1, true).is_none());
    let mut file = b"gimp xcf file\0".to_vec();
    for v in [
        1u32, 1, 0, 0, 0, 42, 0, 1, 1, 1, 0, 0, 0, 74, 0, 1, 1, 4, 94, 0, 1, 1, 110, 0,
    ] {
        file.extend(v.to_be_bytes());
    }
    file.extend([128, 0, 0, 255]);
    let frames = render(&file, &mut Fields::new(), None).unwrap();
    assert_eq!(frames[0].pixels.pixels[0].r(), 128);
    file.pop();
    assert!(render(&file, &mut Fields::new(), Some(0)).is_none());
}
