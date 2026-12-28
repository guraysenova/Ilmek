//! Bounded composite readers for formats outside the image crate.
fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (v, rest) = input.split_at_checked(n)?;
    *input = rest;
    Some(v)
}
fn be(input: &mut &[u8], n: usize) -> Option<usize> {
    take(input, n)?
        .iter()
        .try_fold(0usize, |a, b| a.checked_mul(256)?.checked_add(*b as usize))
}
fn row(mut data: &[u8], dst: &mut [u8]) -> Option<()> {
    let mut pos = 0;
    while !data.is_empty() {
        let n = be(&mut data, 1)?;
        if n == 128 {
            continue;
        }
        let count = if n < 128 { n + 1 } else { 257 - n };
        let part = dst.get_mut(pos..pos + count)?;
        if n < 128 {
            part.copy_from_slice(take(&mut data, count)?)
        } else {
            part.fill(be(&mut data, 1)? as u8)
        }
        pos += count;
    }
    (pos == dst.len()).then_some(())
}
pub(super) fn photoshop(mut data: &[u8]) -> Option<image::RgbaImage> {
    if take(&mut data, 4)? != b"8BPS" {
        return None;
    }
    let large = match be(&mut data, 2)? {
        1 => false,
        2 => true,
        _ => return None,
    };
    take(&mut data, 6)?;
    let channels = be(&mut data, 2)?;
    let h = be(&mut data, 4)?;
    let w = be(&mut data, 4)?;
    let depth = be(&mut data, 2)?;
    let mode = be(&mut data, 2)?;
    if !matches!(depth, 8 | 16)
        || !matches!(mode, 1 | 3)
        || channels < mode
        || channels > 56
        || w.min(h) == 0
        || w.max(h) > 16384
        || w * h > 16_777_216
    {
        return None;
    }
    for size in [4, 4, if large { 8 } else { 4 }] {
        let n = be(&mut data, size)?;
        take(&mut data, n)?;
    }
    let codec = be(&mut data, 2)?;
    let mut sizes = if codec == 1 {
        take(&mut data, h * channels * if large { 4 } else { 2 })?
    } else if codec == 0 {
        &[][..]
    } else {
        return None;
    };
    let mut out = vec![255u8; w * h * 4];
    let mut line = vec![0; w * depth / 8];
    for c in 0..channels.min(mode + 1) {
        for y in 0..h {
            if codec == 0 {
                line.copy_from_slice(take(&mut data, w * depth / 8)?)
            } else {
                let n = be(&mut sizes, if large { 4 } else { 2 })?;
                row(take(&mut data, n)?, &mut line)?;
            }
            for x in 0..w {
                let v = line[x * (depth / 8)];
                let i = (y * w + x) * 4;
                if c == mode {
                    out[i + 3] = v
                } else if mode == 1 {
                    out[i..i + 3].fill(v)
                } else {
                    out[i + c] = v
                }
            }
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, out)
}
pub(super) fn icon(mut data: &[u8], index: usize) -> Option<Vec<u8>> {
    if take(&mut data, 4)? != b"icns" {
        return None;
    }
    let n = be(&mut data, 4)?;
    if n != data.len() + 8 {
        return None;
    }
    let mut best = None;
    let mut seen = 0;
    let mut size = 0;
    for _ in 0..512 {
        if data.is_empty() {
            break;
        }
        take(&mut data, 4)?;
        let n = be(&mut data, 4)?.checked_sub(8)?;
        let entry = take(&mut data, n)?;
        if entry.starts_with(b"\x89PNG\r\n\x1a\n") && entry.len() >= 24 {
            let w = u32::from_be_bytes(entry[16..20].try_into().ok()?);
            seen += 1;
            if index == seen && w <= 4096 {
                return Some(entry.to_vec());
            }
            if w > size && w <= 4096 {
                best = Some(entry);
                size = w;
            }
        }
    }
    if index == 0 {
        best.map(<[u8]>::to_vec)
    } else {
        None
    }
}
pub(super) fn texture(
    data: &[u8],
    mip: usize,
    layer: usize,
    face: usize,
) -> Option<image::RgbaImage> {
    let le = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?) as usize);
    if face == 6 {
        if !data.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n")
            || le(36)? != 6
            || le(20)? != le(24)?
            || mip >= 15
        {
            return None;
        }
        let edge = (le(20)? >> mip).max(1);
        let width = edge.saturating_mul(4).clamp(64, 1024);
        let pixels = edge
            .checked_mul(edge)?
            .checked_mul(6)?
            .checked_add(width * width / 2)?;
        if pixels > super::settings::current().raster_limit() as usize / 4 {
            return None;
        }
        let faces = (0..6)
            .map(|i| texture(data, mip, layer, i))
            .collect::<Option<Vec<_>>>()?;
        let w = width as u32;
        return Some(image::RgbaImage::from_fn(w, w / 2, |x, y| {
            let (sin, cos) =
                ((x as f32 + 0.5 - w as f32 / 2.) * std::f32::consts::TAU / w as f32).sin_cos();
            let (up, radius) =
                ((w as f32 / 4. - y as f32 - 0.5) * std::f32::consts::TAU / w as f32).sin_cos();
            let (x, y, z) = (sin * radius, up, cos * radius);
            let (face, u, v, m) = if x.abs() >= y.abs().max(z.abs()) {
                if x >= 0. {
                    (0, -z, -y, x)
                } else {
                    (1, z, -y, -x)
                }
            } else if y.abs() >= z.abs() {
                if y >= 0. {
                    (2, x, z, y)
                } else {
                    (3, x, -z, -y)
                }
            } else if z >= 0. {
                (4, x, -y, z)
            } else {
                (5, -x, -y, -z)
            };
            let coord = |a: f32| (((a / m + 1.) * 0.5 * edge as f32) as u32).min(edge as u32 - 1);
            *faces[face].get_pixel(coord(u), coord(v))
        }));
    }
    let (w, h, channels, start, stride, bgra) = if data.starts_with(b"\xabKTX 11\xbb\r\n\x1a\n") {
        if le(12)? != 0x04030201
            || le(16)? != 0x1401
            || le(20)? != 1
            || le(44)? != 0
            || le(48)? != 0
            || le(52)? != 1
            || layer != 0
            || face != 0
            || mip >= le(56)?.max(1).min(15)
        {
            return None;
        }
        let channels = match le(24)? {
            0x1907 => 3,
            0x1908 | 0x80e1 => 4,
            _ => return None,
        };
        let w = (le(36)? >> mip).max(1);
        let h = (le(40)? >> mip).max(1);
        if le(36)? == 0 || le(40)? == 0 {
            return None;
        }
        if w.max(h) > 16384 {
            return None;
        }
        let stride = (w * channels).next_multiple_of(4);
        let mut header = 64usize.checked_add(le(60)?)?;
        for _ in 0..mip {
            header = header.checked_add(4 + le(header)?.next_multiple_of(4))?
        }
        if le(header)? < stride * h {
            return None;
        }
        (w, h, channels, header + 4, stride, le(24)? == 0x80e1)
    } else if data.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n") {
        if !matches!(le(12)?, 37 | 43 | 44 | 50)
            || le(16)? != 1
            || le(28)? != 0
            || layer >= le(32)?.max(1).min(4096)
            || mip >= le(40)?.max(1).min(15)
            || !matches!(le(36)?, 1 | 6)
            || face >= le(36)?
            || le(44)? != 0
        {
            return None;
        }
        if le(20)? == 0 || le(24)? == 0 {
            return None;
        }
        let w = (le(20)? >> mip).max(1);
        let h = (le(24)? >> mip).max(1);
        let offset = 80 + 24 * mip;
        if w.max(h) > 16384 || le(offset + 4)? != 0 || le(offset + 12)? != 0 {
            return None;
        }
        let image = w * h * 4;
        let n = layer * le(36)? + face;
        if le(offset + 8)? < image.checked_mul(n + 1)? {
            return None;
        }
        (
            w,
            h,
            4,
            le(offset)?.checked_add(n * image)?,
            w * 4,
            le(12)? > 43,
        )
    } else {
        return None;
    };
    if w.min(h) == 0 || w.max(h) > 16384 || w * h > 16_777_216 {
        return None;
    }
    let bytes = data.get(start..)?.get(..stride * h)?;
    let mut out = Vec::with_capacity(w * h * 4);
    for line in bytes.chunks_exact(stride) {
        for v in line.chunks_exact(channels).take(w) {
            out.extend(if bgra {
                [v[2], v[1], v[0], v[3]]
            } else {
                [v[0], v[1], v[2], v.get(3).copied().unwrap_or(255)]
            })
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, out)
}
#[test]
fn composites_and_bounds() {
    let mut b = b"8BPS\0\x01".to_vec();
    b.extend([0; 6]);
    b.extend([0, 3, 0, 0, 0, 1, 0, 0, 0, 1, 0, 8, 0, 3]);
    b.extend([0; 14]);
    b.extend([2, 3, 4]);
    assert_eq!(photoshop(&b).unwrap().as_raw(), &[2, 3, 4, 255]);
    for i in 0..b.len() {
        assert!(photoshop(&b[..i]).is_none())
    }
    let mut dst = [0; 4];
    row(&[254, 6, 0, 7], &mut dst).unwrap();
    assert_eq!(dst, [6, 6, 6, 7]);
    assert!(row(&[252, 2], &mut dst).is_none());
    let mut tex = b"\xabKTX 11\xbb\r\n\x1a\n".to_vec();
    for n in [
        0x04030201u32,
        0x1401,
        1,
        0x1908,
        0x8058,
        0x1908,
        1,
        1,
        0,
        0,
        1,
        1,
        0,
        4,
    ] {
        tex.extend(n.to_le_bytes())
    }
    tex.extend([1, 2, 3, 4]);
    assert_eq!(texture(&tex, 0, 0, 0).unwrap().as_raw(), &[1, 2, 3, 4]);
}

#[test]
fn array_cube_mips() {
    let mut d = vec![0u8; 128 + 12 * 4];
    d[..12].copy_from_slice(b"\xabKTX 20\xbb\r\n\x1a\n");
    for (k, v) in [
        (12, 37u32),
        (16, 1),
        (20, 2),
        (24, 2),
        (32, 2),
        (36, 6),
        (40, 2),
        (104, 128),
        (112, 48),
    ] {
        d[k..k + 4].copy_from_slice(&v.to_le_bytes())
    }
    d[172..].copy_from_slice(&[10, 20, 30, 255]);
    assert_eq!(texture(&d, 1, 1, 5).unwrap().as_raw(), &[10, 20, 30, 255]);
    let panorama = texture(&d, 1, 1, 6).unwrap();
    assert_eq!(panorama.get_pixel(0, 16).0, [10, 20, 30, 255]);
    assert_eq!(panorama.get_pixel(32, 16).0, [0; 4]);
    assert!(texture(&d, 1, 2, 0).is_none());
    assert!(texture(&d, 2, 0, 0).is_none());
}
