use super::*;
use formats::field;
use image::ImageDecoder;

// Header properties refer to the original stream. The histogram is a
// separate, on-demand calculation on the same raster as the comparison.
pub(super) fn inspect(data: &[u8], fields: &mut Fields) -> Option<(u32, u32)> {
    if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        directory(data, fields);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let fmt = reader.format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(settings::current().raster_limit());
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let size = decoder.dimensions();
    let color = decoder.original_color_type();
    field(fields, "Image encoding", &format!("{fmt:?}"));
    field(
        fields,
        "Color depth",
        &format!("{color:?} · {} bits per pixel", color.bits_per_pixel()),
    );
    let raw = decoder.total_bytes();
    if raw > 0 {
        field(
            fields,
            "Encoded / decoded size",
            &format!("{:.2}%", data.len() as f64 * 100. / raw as f64),
        );
    }
    if let Ok(Some(profile)) = decoder.icc_profile() {
        if let Some(space) = profile
            .get(16..20)
            .and_then(|b| std::str::from_utf8(b).ok())
            .filter(|s| s.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
        {
            field(fields, "ICC color space", space.trim());
        }
        field(
            fields,
            "ICC profile SHA-256",
            &format!("{:x}", Sha256::digest(&profile)),
        );
    }
    if let Ok(Some(exif)) = decoder.exif_metadata() {
        directory(exif.strip_prefix(b"Exif\0\0").unwrap_or(&exif), fields);
        field(fields, "EXIF size", &exif.len().to_string());
        if let Some(orientation) = image::metadata::Orientation::from_exif_chunk(&exif) {
            field(fields, "EXIF orientation", &format!("{orientation:?}"));
        }
        field(
            fields,
            "EXIF SHA-256",
            &format!("{:x}", Sha256::digest(&exif)),
        );
    }
    Some(size)
}

#[test]
fn png_properties() {
    let mut buf = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(3, 5)
        .write_to(&mut buf, image::ImageFormat::Png)
        .unwrap();
    let mut fields = Fields::new();
    assert_eq!(inspect(buf.get_ref(), &mut fields), Some((3, 5)));
    assert!(fields["Color depth"].contains("32 bits"));
    assert!(fields.contains_key("Encoded / decoded size"));
}

pub(super) fn directory(d: &[u8], f: &mut Fields) -> Option<()> {
    let little = match d.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |i: usize| {
        let b = d.get(i..i.checked_add(2)?)?.try_into().ok()?;
        Some(
            (if little {
                u16::from_le_bytes(b)
            } else {
                u16::from_be_bytes(b)
            }) as usize,
        )
    };
    let long = |i: usize| {
        let b = d.get(i..i.checked_add(4)?)?.try_into().ok()?;
        Some(
            (if little {
                u32::from_le_bytes(b)
            } else {
                u32::from_be_bytes(b)
            }) as usize,
        )
    };
    let mut offsets = vec![long(4)?];
    let mut visited = BTreeSet::new();
    while let Some(start) = offsets.pop() {
        if !visited.insert(start) || visited.len() > 4 {
            return None;
        }
        for i in 0..short(start)?.min(512) {
            let p = start + 2 + 12 * i;
            let tag = short(p)?;
            let kind = short(p + 2)?;
            let n = long(p + 4)?;
            if n > 2048 || n == 0 {
                continue;
            }
            let width = match kind {
                2 => 1,
                3 => 2,
                4 => 4,
                5 | 12 => 8,
                _ => continue,
            };
            let at = if n * width <= 4 { p + 8 } else { long(p + 8)? };
            let data = d.get(at..at.checked_add(n * width)?)?;
            match (tag, kind) {
                (34665, 4) if offsets.is_empty() => offsets.push(long(at)?),
                (271 | 272 | 305 | 306 | 36867 | 42036, 2) => {
                    let name = match tag {
                        271 => "Make",
                        272 => "Model",
                        305 => "Software",
                        306 => "Modified",
                        36867 => "Captured",
                        _ => "Lens",
                    };
                    field(
                        f,
                        &format!("EXIF · {name}"),
                        String::from_utf8_lossy(data).trim_end_matches('\0'),
                    )
                }
                (34855, 3) => field(f, "EXIF · ISO", &short(at)?.to_string()),
                (33434 | 33437 | 37386, 5) => {
                    let num = long(at)?;
                    let den = long(at + 4)?;
                    if den > 0 {
                        field(
                            f,
                            match tag {
                                33434 => "EXIF · Exposure seconds",
                                33437 => "EXIF · F-number",
                                _ => "EXIF · Focal length mm",
                            },
                            &format!("{num}/{den}"),
                        )
                    }
                }
                (34735, 3) if n >= 4 => {
                    let count = short(at + 6)?.min((n - 4) / 4);
                    for j in 0..count {
                        let key = at + 8 + j * 8;
                        let id = short(key)?;
                        if matches!(id, 2048 | 3072) && short(key + 2)? == 0 && short(key + 4)? == 1
                        {
                            let code = short(key + 6)?;
                            if code != 32767 && code != 0 {
                                field(
                                    f,
                                    if id == 2048 {
                                        "Geographic CRS"
                                    } else {
                                        "Projected CRS"
                                    },
                                    &format!("EPSG:{code}"),
                                )
                            }
                        }
                    }
                }
                (33550 | 33922 | 34264, 12) => {
                    let values = data
                        .chunks_exact(8)
                        .take(16)
                        .map(|b| {
                            let b = b.try_into().unwrap();
                            if little {
                                f64::from_le_bytes(b)
                            } else {
                                f64::from_be_bytes(b)
                            }
                        })
                        .collect::<Vec<_>>();
                    field(
                        f,
                        match tag {
                            33550 => "GeoTIFF pixel scale",
                            33922 => "GeoTIFF tie points",
                            _ => "GeoTIFF transformation",
                        },
                        &format!("{values:?}"),
                    );
                }
                _ => (),
            }
        }
    }
    Some(())
}
#[test]
fn geo_keys_and_short_metadata() {
    let mut d = b"II*\0\x08\0\0\0".to_vec();
    for word in [
        2u16, 34735, 3, 8, 0, 34, 0, 34855, 3, 1, 0, 400, 0, 1, 1, 0, 1, 2048, 0, 1, 4326,
    ] {
        d.extend(word.to_le_bytes())
    }
    let mut f = Fields::new();
    directory(&d, &mut f).unwrap();
    assert_eq!(f["Geographic CRS"], "EPSG:4326");
    assert_eq!(f["EXIF · ISO"], "400");
    assert!(directory(&d[..33], &mut f).is_none());
}

// TIFF-based cameras can store a complete JPEG in an IFD. Follow bounded
// SubIFD lists and next-directory links, never offsets outside this buffer.
pub(in crate::review) fn camera_preview(data: &[u8]) -> Option<&[u8]> {
    let little = match data.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |p: usize| {
        let b = data.get(p..)?.get(..2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        } as usize)
    };
    let long = |p: usize| {
        let b = data.get(p..)?.get(..4)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        } as usize)
    };
    let mut stack = vec![long(4)?];
    let mut seen = BTreeSet::new();
    let mut best = &data[..0];
    while let Some(start) = stack.pop() {
        if start == 0 || !seen.insert(start) {
            continue;
        }
        if seen.len() > 16 {
            break;
        }
        let Some(n) = short(start).filter(|&n| n <= 512) else {
            continue;
        };
        let mut jpeg = [0; 2];
        let mut strip = [0; 2];
        for i in 0..n {
            let p = start + 2 + i * 12;
            let tag = short(p)?;
            let count = long(p + 4)?;
            if short(p + 2)? != 4 {
                continue;
            }
            let value = long(p + 8)?;
            if tag == 330 && (1..=16).contains(&count) {
                if count == 1 {
                    stack.push(value)
                } else {
                    for k in 0..count {
                        stack.push(long(value.checked_add(4 * k)?)?);
                    }
                }
            }
            if count != 1 {
                continue;
            }
            match tag {
                513 => jpeg[0] = value,
                514 => jpeg[1] = value,
                273 => strip[0] = value,
                279 => strip[1] = value,
                _ => (),
            }
        }
        for [offset, len] in [jpeg, strip] {
            if len <= best.len() || len > 16 * 1024 * 1024 {
                continue;
            }
            if let Some(bytes) = data
                .get(offset..)
                .and_then(|d| d.get(..len))
                .filter(|b| b.starts_with(b"\xff\xd8\xff"))
            {
                best = bytes;
            }
        }
        if let Some(next) = long(start + 2 + n * 12) {
            stack.push(next);
        }
    }
    (!best.is_empty()).then_some(best)
}

#[test]
fn camera_ifd_handles_cycles_and_truncation() {
    let mut data = b"II*\0\x08\0\0\0".to_vec();
    for word in [2u16, 513, 4, 1, 0, 38, 0, 514, 4, 1, 0, 4, 0, 8, 0] {
        data.extend(word.to_le_bytes())
    }
    data.extend([255, 216, 255, 217]);
    assert_eq!(camera_preview(&data).unwrap(), &data[38..]);
    assert!(camera_preview(&data[..41]).is_none());
}
