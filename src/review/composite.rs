//! Read explicitly named members in memory. Never extract archive paths to disk.
use std::io::Read;
fn short(data: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(i..i + 2)?.try_into().ok()?) as usize)
}
fn long(data: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?) as usize)
}
pub(super) fn png(data: &[u8]) -> Option<Vec<u8>> {
    member(data, b"mergedimage.png", 16 * 1024 * 1024)
        .filter(|out| out.starts_with(b"\x89PNG\r\n\x1a\n"))
}
pub(super) fn member(data: &[u8], wanted: &[u8], limit: usize) -> Option<Vec<u8>> {
    let end = data.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let header = data.get(end..end + 22)?;
    let start = long(header, 16)?;
    let mut dir = data.get(start..end)?;
    let count = short(header, 10)?;
    if count > 4096 || short(header, 4)? != 0 || short(header, 6)? != 0 {
        return None;
    }
    for _ in 0..count {
        if !dir.starts_with(b"PK\x01\x02") {
            return None;
        }
        let name = dir.get(46..46 + short(dir, 28)?)?;
        if name == wanted {
            let size = long(dir, 24)?;
            let method = short(dir, 10)?;
            let packed = long(dir, 20)?;
            if size > limit.min(32 * 1024 * 1024)
                || size > packed.saturating_mul(1024).max(64 * 1024)
                || short(dir, 8)? & 0x41 != 0
                || (long(dir, 38)? >> 16) & 0xf000 == 0xa000
            {
                return None;
            }
            let local = data.get(long(dir, 42)?..start)?;
            if !local.starts_with(b"PK\x03\x04")
                || short(local, 6)? & 0x41 != 0
                || short(local, 8)? != method
                || local.get(30..30 + short(local, 26)?)? != name
            {
                return None;
            }
            let bytes = local
                .get(30 + name.len() + short(local, 28)?..)?
                .get(..long(dir, 20)?)?;
            let mut out = Vec::new();
            match method {
                0 if bytes.len() == size => out.extend_from_slice(bytes),
                8 => {
                    flate2::read::DeflateDecoder::new(bytes)
                        .take(size as u64 + 1)
                        .read_to_end(&mut out)
                        .ok()?;
                }
                _ => return None,
            }
            let mut crc = flate2::Crc::new();
            crc.update(&out);
            return (out.len() == size && crc.sum() as usize == long(dir, 16)?).then_some(out);
        }
        dir = dir.get(46 + name.len() + short(dir, 30)? + short(dir, 32)?..)?;
    }
    None
}
#[test]
fn stored_member_and_bad_crc() {
    let name = b"mergedimage.png";
    let mut buf = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 3)
        .write_to(&mut buf, image::ImageFormat::Png)
        .unwrap();
    let bytes = buf.into_inner();
    let mut crc = flate2::Crc::new();
    crc.update(&bytes);
    let mut zip = vec![0; 30];
    zip[..4].copy_from_slice(b"PK\x03\x04");
    zip[26] = name.len() as u8;
    zip.extend(name);
    zip.extend(&bytes);
    let pos = zip.len();
    let mut entry = vec![0; 46];
    entry[..4].copy_from_slice(b"PK\x01\x02");
    entry[16..20].copy_from_slice(&crc.sum().to_le_bytes());
    for offset in [20, 24] {
        entry[offset..offset + 4].copy_from_slice(&(bytes.len() as u32).to_le_bytes())
    }
    entry[28] = name.len() as u8;
    zip.extend(entry);
    zip.extend(name);
    let mut end = vec![0; 22];
    end[..4].copy_from_slice(b"PK\x05\x06");
    end[10] = 1;
    end[16..20].copy_from_slice(&(pos as u32).to_le_bytes());
    zip.extend(end);
    assert_eq!(png(&zip), Some(bytes));
    for (at, bad) in [
        (6, 1),
        (pos + 8, 1),
        (pos + 41, 0xa0),
        (pos + 46 + name.len() + 11, 17),
    ] {
        zip[at] = bad;
        assert!(png(&zip).is_none());
        zip[at] = 0;
    }
    assert!(member(&zip, name, 1).is_none());
    let mut inflated = zip.clone();
    inflated[pos + 24..pos + 28].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(member(&inflated, name, usize::MAX).is_none());
    inflated[pos + 24..pos + 28].copy_from_slice(&1000000u32.to_le_bytes());
    inflated[pos + 20..pos + 24].copy_from_slice(&1u32.to_le_bytes());
    assert!(member(&inflated, name, usize::MAX).is_none());
    zip[pos + 16] ^= 1;
    assert!(png(&zip).is_none());
}
