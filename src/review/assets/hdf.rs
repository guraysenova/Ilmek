//! HDF5 superblocks 2/3, v2 object headers, compact hard links and contiguous
//! datasets. No external links, plugins, filters or indirect heap traversal.
use super::*;
use formats::field;
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (v, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(v)
    }
    fn number(&mut self, n: usize) -> Option<usize> {
        let mut bytes = [0; 8];
        bytes.get_mut(..n)?.copy_from_slice(self.take(n)?);
        usize::try_from(u64::from_le_bytes(bytes)).ok()
    }
    fn byte(&mut self) -> Option<usize> {
        self.number(1)
    }
}
fn link(mut r: Reader<'_>) -> Option<(String, usize)> {
    if r.byte()? != 1 {
        return None;
    }
    let flags = r.byte()?;
    if flags & 8 != 0 && r.byte()? != 0 {
        return None;
    }
    if flags & 4 != 0 {
        r.take(8)?;
    }
    if flags & 16 != 0 {
        r.take(1)?;
    }
    let n = r.number(1 << (flags & 3))?;
    if !(1..=100).contains(&n) {
        return None;
    }
    let name = std::str::from_utf8(r.take(n)?).ok()?;
    if name.contains(['/', '\0']) || matches!(name, "." | "..") {
        return None;
    }
    Some((name.into(), r.number(8)?))
}

fn sample(
    data: &[u8],
    space: &[u8],
    ty: &[u8],
    layout: &[u8],
    budget: &mut usize,
) -> Option<(String, grid::Table)> {
    let mut space = Reader(space);
    if space.byte()? != 2 {
        return None;
    }
    let rank = space.byte()?;
    space.byte()?;
    if rank > 8 || space.byte()? > 1 {
        return None;
    }
    let dims = (0..rank)
        .map(|_| space.number(8))
        .collect::<Option<Vec<_>>>()?;
    let count = dims.iter().try_fold(1usize, |p, n| p.checked_mul(*n))?;
    let mut t = Reader(ty);
    let class = t.byte()? & 15;
    let flags = t.number(3)?;
    let width = t.number(4)?;
    if flags & 1 != 0
        || !matches!(width, 1 | 2 | 4 | 8)
        || t.number(2)? != 0
        || t.number(2)? != width * 8
    {
        return None;
    }
    let signed = flags & 8 != 0;
    let label = match class {
        0 if signed => "i",
        0 => "u",
        1 if matches!(width, 4 | 8) => {
            let params = t.take(4)?;
            if (width == 4 && params != [23, 8, 0, 23]) || (width == 8 && params != [52, 11, 0, 52])
            {
                return None;
            }
            "f"
        }
        _ => return None,
    };
    let kind = format!("{label}{}", width * 8);
    let mut storage = Reader(layout);
    if !matches!(storage.byte()?, 3 | 4) {
        return None;
    }
    let bytes = match storage.byte()? {
        0 => {
            let n = storage.number(2)?;
            storage.take(n)?
        }
        1 => {
            let addr = storage.number(8)?;
            data.get(addr..)?.get(..storage.number(8)?)?
        }
        _ => return None,
    };
    if count.checked_mul(width)? != bytes.len() {
        return None;
    }
    let mut rows = vec![];
    for (i, b) in bytes
        .chunks_exact(width)
        .take((*budget).min(1024))
        .enumerate()
    {
        let s = match (class, width) {
            (1, 4) => f32::from_le_bytes(b.try_into().ok()?).to_string(),
            (1, 8) => f64::from_le_bytes(b.try_into().ok()?).to_string(),
            _ => {
                let mut raw = if signed && b[width - 1] & 128 != 0 {
                    [255; 8]
                } else {
                    [0; 8]
                };
                raw[..width].copy_from_slice(b);
                if signed {
                    i64::from_le_bytes(raw).to_string()
                } else {
                    u64::from_le_bytes(raw).to_string()
                }
            }
        };
        rows.push(csv::StringRecord::from(vec![i.to_string(), s]));
        *budget -= 1;
    }
    Some((
        format!("{kind} · shape {dims:?}"),
        grid::Table {
            headers: csv::StringRecord::from(vec!["Flat index", kind.as_str()]),
            rows,
            keyed: true,
        },
    ))
}

pub(super) fn datasets(data: &[u8], fields: &mut Fields) -> Option<plot::Plot> {
    if !matches!(data.get(8)?, 2 | 3) || data.get(9..11)? != [8, 8] {
        return None;
    }
    let mut header = Reader(data.get(12..)?);
    if header.number(8)? != 0 {
        return None;
    }
    header.take(16)?;
    let mut pending = vec![(String::new(), header.number(8)?, 0)];
    let mut seen = BTreeSet::new();
    let mut tables = BTreeMap::new();
    let mut budget = 8192;
    let mut messages = 4096;
    while let Some((path, address, depth)) = pending.pop() {
        if !seen.insert(address) || depth > 12 || seen.len() > 128 || budget == 0 {
            continue;
        }
        let mut r = Reader(data.get(address..)?.strip_prefix(b"OHDR")?);
        if r.byte()? != 2 {
            return None;
        }
        let flags = r.byte()?;
        if flags & 32 != 0 {
            r.take(16)?;
        }
        if flags & 16 != 0 {
            r.take(4)?;
        }
        let len = r.number(1 << (flags & 3))?;
        let mut chunk = Reader(r.take(len)?);
        let mut space = None;
        let mut ty = None;
        let mut layout = None;
        let mut denied = false;
        while chunk.0.len() >= 4 {
            if messages == 0 {
                return None;
            }
            messages -= 1;
            let tag = chunk.byte()?;
            let n = chunk.number(2)?;
            let shared = chunk.byte()? & 2 != 0;
            if flags & 4 != 0 {
                chunk.take(2)?;
            }
            let val = chunk.take(n)?;
            if shared {
                continue;
            }
            match tag {
                1 => space = Some(val),
                3 => ty = Some(val),
                6 if pending.len() < 256 => {
                    if let Some((name, target)) = link(Reader(val)) {
                        let next = format!("{path}/{name}");
                        if next.len() <= 200 {
                            field(fields, &format!("HDF5 link · {next}"), "Hard link");
                            pending.push((next, target, depth + 1));
                        }
                    }
                }
                7 | 11 => denied = true,
                8 => layout = Some(val),
                _ => {}
            }
        }
        if let (Some(space), Some(ty), Some(layout)) = (space, ty, layout) {
            let key = format!("Dataset · {path}");
            if !denied {
                if let Some((desc, table)) = sample(data, space, ty, layout, &mut budget) {
                    field(fields, &key, &desc);
                    tables.insert(path, table);
                    continue;
                }
            }
            field(fields, &key, "Unsupported storage or datatype");
        }
    }
    if tables.is_empty() {
        return None;
    }
    field(
        fields,
        "HDF5 preview",
        "Sampled compact links and unfiltered little-endian arrays only · checksums unverified",
    );
    Some(plot::Plot::Database(tables))
}
#[test]
fn compact_dataset_and_external_links() {
    let mut bytes = b"\x89HDF\r\n\x1a\n\x03\x08\x08\0".to_vec();
    bytes.resize(36, 0);
    bytes.extend(48u64.to_le_bytes());
    bytes.resize(48, 0);
    bytes.extend(b"OHDR\x02\0\x10\x06\x0c\0\0\x01\0\x01x");
    bytes.extend(80u64.to_le_bytes());
    bytes.resize(80, 0);
    bytes.extend(b"OHDR\x02\0\x2c");
    bytes.extend([1, 12, 0, 0, 2, 1, 0, 1]);
    bytes.extend(2u64.to_le_bytes());
    bytes.extend([3, 12, 0, 0, 0x10, 8, 0, 0, 2, 0, 0, 0, 0, 0, 16, 0]);
    bytes.extend([8, 8, 0, 0, 3, 0, 4, 0, 255, 255, 42, 0]);
    let plot::Plot::Database(t) = datasets(&bytes, &mut Fields::new()).unwrap() else {
        panic!()
    };
    assert_eq!(&t["/x"].rows[0][1], "-1");
    assert_eq!(&t["/x"].rows[1][1], "42");
    assert!(link(Reader(&[1, 8, 64])).is_none());
    bytes.pop();
    assert!(datasets(&bytes, &mut Fields::new()).is_none());
}
