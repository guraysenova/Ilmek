//! Inspect numeric PE resource IDs without loading the executable.
use super::*;

fn word(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..)?.get(..2)?.try_into().ok()?) as usize)
}
fn long(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..)?.get(..4)?.try_into().ok()?) as usize)
}
fn entries(b: &[u8], offset: usize) -> Option<impl Iterator<Item = (usize, usize)> + '_> {
    let dir = b.get(offset..)?;
    let count = word(dir, 12)? + word(dir, 14)?;
    Some(
        dir.get(16..)?
            .get(..count * 8)?
            .chunks_exact(8)
            .take(256)
            .filter_map(|e| {
                let key = long(e, 0)?;
                if key > 65535 {
                    return None;
                }
                Some((key, long(e, 4)?))
            }),
    )
}
fn visit<'a>(
    bytes: &'a [u8],
    mut callback: impl FnMut(usize, usize, usize, &'a [u8]),
) -> Option<()> {
    if !bytes.starts_with(b"MZ") {
        return None;
    }
    let pe = bytes.get(long(bytes, 60)?..)?;
    if !pe.starts_with(b"PE\0\0") {
        return None;
    }
    let n = word(pe, 6)?;
    let size = word(pe, 20)?;
    if n > 96 {
        return None;
    }
    let opt = pe.get(24..)?.get(..size)?;
    let dir = match word(opt, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    if long(opt, dir - 4)? < 3 {
        return None;
    }
    let rva = long(opt, dir + 16)?;
    let len = long(opt, dir + 20)?;
    if rva == 0 || len == 0 {
        return None;
    }
    let sections = pe.get(24 + size..)?.get(..n * 40)?;
    let get = |addr: usize, size: usize| {
        sections.chunks_exact(40).find_map(|s| {
            let offset = addr.checked_sub(long(s, 12)?)?;
            if offset.checked_add(size)? > long(s, 16)? {
                return None;
            }
            bytes.get(long(s, 20)?.checked_add(offset)?..)?.get(..size)
        })
    };
    let root = get(rva, len)?;
    let flag = 1usize << 31;
    let mut budget = 8 * 1024 * 1024usize;
    let mut left = 512usize;
    for (kind, second) in entries(root, 0)? {
        if !matches!(kind, 3 | 16) || second < flag {
            continue;
        }
        for (id, third) in entries(root, second - flag)? {
            if third < flag {
                continue;
            }
            for (language, leaf) in entries(root, third - flag)? {
                left = left.checked_sub(1)?;
                if leaf >= flag {
                    continue;
                }
                let data = root.get(leaf..)?;
                let size = long(data, 4)?;
                if size > 4 * 1024 * 1024 {
                    continue;
                }
                budget = budget.checked_sub(size)?;
                let payload = get(long(data, 0)?, size)?;
                callback(kind, id, language, payload)
            }
        }
    }
    Some(())
}

fn version(data: &[u8], fields: &mut Fields) {
    let mut stack = vec![(data, 0)];
    let mut budget = 256;
    while let Some((block, depth)) = stack.pop() {
        if depth > 4 || budget == 0 {
            return;
        }
        budget -= 1;
        let Some(n) = word(block, 0) else { continue };
        let Some(block) = block.get(..n).filter(|b| b.len() >= 8) else {
            continue;
        };
        let words = |b: &[u8]| {
            b.chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .take_while(|&v| v != 0)
                .take(512)
                .collect::<Vec<_>>()
        };
        let key = words(&block[6..]);
        let start = (8 + key.len() * 2).next_multiple_of(4);
        let text = word(block, 4) == Some(1);
        let end = start + word(block, 2).unwrap_or_default() * if text { 2 } else { 1 };
        let Some(value) = block.get(start..end) else {
            continue;
        };
        let name = String::from_utf16_lossy(&key);
        if text
            && matches!(
                name.as_str(),
                "FileDescription"
                    | "CompanyName"
                    | "ProductName"
                    | "ProductVersion"
                    | "FileVersion"
                    | "OriginalFilename"
                    | "LegalCopyright"
            )
        {
            formats::field(
                fields,
                &format!("Version info · {name}"),
                &String::from_utf16_lossy(&words(value)),
            );
        }
        let mut pos = end.next_multiple_of(4);
        while let Some(len) = word(block, pos) {
            if len < 8 || pos + len > block.len() || stack.len() >= 256 {
                break;
            }
            stack.push((&block[pos..pos + len], depth + 1));
            pos += len.next_multiple_of(4);
        }
    }
}
pub(super) fn inspect(bytes: &[u8], fields: &mut Fields, prefix: &str) {
    visit(bytes, |kind, id, language, data| {
        if kind == 16 {
            version(data, fields)
        } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            formats::field(
                fields,
                &format!("{prefix}Windows icon {id} · {language}"),
                &format!("{:x}", Sha256::digest(data)),
            );
        }
    });
}
pub(super) fn icon(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut result = None;
    visit(bytes, |kind, id, language, data| {
        if kind == 3
            && name == format!("Windows icon {id} · {language}")
            && data.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            result = Some(data)
        }
    });
    result.map(<[u8]>::to_vec)
}
#[test]
fn version_strings_and_bounded_icons() {
    let mut info = vec![0, 0, 5, 0, 1, 0];
    info.extend("ProductName\0".encode_utf16().flat_map(u16::to_le_bytes));
    info.resize(info.len().next_multiple_of(4), 0);
    info.extend("Demo\0".encode_utf16().flat_map(u16::to_le_bytes));
    info[0] = info.len() as u8;
    let mut fields = Fields::new();
    version(&info, &mut fields);
    assert_eq!(fields["Version info · ProductName"], "Demo");
    let mut bytes = vec![0; 640];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = 64;
    bytes[64..66].copy_from_slice(b"PE");
    bytes[70] = 1;
    bytes[84] = 224;
    bytes[88..90].copy_from_slice(&0x10bu16.to_le_bytes());
    let flag = 1 << 31;
    for (offset, value) in [
        (180, 3u32),
        (200, 4096),
        (204, 128),
        (324, 4096),
        (328, 128),
        (332, 512),
        (526, 1),
        (528, 3),
        (532, flag + 24),
        (550, 1),
        (552, 7),
        (556, flag + 48),
        (574, 1),
        (576, 9),
        (580, 72),
        (584, 4192),
        (588, 8),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[608..616].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    assert_eq!(icon(&bytes, "Windows icon 7 · 9").unwrap().len(), 8);
    assert!(icon(&bytes[..615], "Windows icon 7 · 9").is_none());
}
