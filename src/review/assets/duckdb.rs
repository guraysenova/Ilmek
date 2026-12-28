//! DuckDB single-file storage. Inspect physical pages only, without attaching
//! the database or using its catalog, extensions, configuration or WAL.
use super::*;
use formats::field;
const HEADER: usize = 4096;
fn word(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(at..)?.get(..8)?.try_into().ok()?,
    ))
}
pub(super) fn storage(data: &[u8], f: &mut Fields) -> Option<plot::Plot> {
    if data.get(8..12)? != b"DUCK" {
        return None;
    }
    field(f, "DuckDB storage version", &word(data, 12)?.to_string());
    if word(data, 20)? & 1 != 0 {
        field(f, "DuckDB preview", "Encrypted database · header only");
        return None;
    }
    for (key, start) in [("Writer version", 52), ("Writer commit", 84)] {
        let value = data.get(start..)?.get(..32)?.split(|&b| b == 0).next()?;
        if !value.is_empty() && value.iter().all(u8::is_ascii_graphic) {
            field(f, key, std::str::from_utf8(value).ok()?);
        }
    }
    let mut checkpoints = grid::Table {
        headers: csv::StringRecord::from(vec![
            "Header",
            "Iteration",
            "Metadata block",
            "Free list",
            "Blocks",
            "Block bytes",
            "Vector size",
        ]),
        rows: vec![],
        keyed: true,
    };
    let mut newest = None;
    for i in [1, 2] {
        let header = data.get(i * HEADER..(i + 1) * HEADER)?;
        let iteration = word(header, 8)?;
        let n = word(header, 32)?;
        let size = match word(header, 40)? {
            0 => 262144,
            v => usize::try_from(v).ok()?,
        };
        let id = |v| {
            if v == u64::MAX {
                "—".to_owned()
            } else {
                u64::to_string(&v)
            }
        };
        checkpoints.rows.push(csv::StringRecord::from(vec![
            i.to_string(),
            iteration.to_string(),
            id(word(header, 16)?),
            id(word(header, 24)?),
            n.to_string(),
            size.to_string(),
            word(header, 48)?.to_string(),
        ]));
        if newest.is_none_or(|(it, _, _, _)| iteration > it) {
            newest = Some((iteration, i, size, n))
        }
    }
    let (_, index, size, count) = newest?;
    field(f, "Newest declared header", &index.to_string());
    let mut tables = BTreeMap::from([("Checkpoint headers".to_owned(), checkpoints)]);
    let payload = data.get(HEADER * 3..)?;
    if !(16384..=262144).contains(&size)
        || !size.is_power_of_two()
        || count > (payload.len() / size) as u64
    {
        field(
            f,
            "Preview issue",
            "Unsupported block size or truncated database",
        );
    } else {
        let mut blocks = grid::Table {
            headers: csv::StringRecord::from(vec!["Block", "Offset", "Stored checksum", "SHA-256"]),
            rows: vec![],
            keyed: true,
        };
        for (i, page) in payload
            .chunks_exact(size)
            .take(count.min(512) as usize)
            .enumerate()
        {
            blocks.rows.push(csv::StringRecord::from(vec![
                i.to_string(),
                (HEADER * 3 + size * i).to_string(),
                format!("{:016x}", word(page, 0)?),
                format!("{:x}", Sha256::digest(page)),
            ]));
        }
        if !blocks.rows.is_empty() {
            tables.insert("Storage blocks".into(), blocks);
        }
    }
    field(
        f,
        "DuckDB preview",
        "Physical storage only · stored checksums are unverified",
    );
    Some(plot::Plot::Database(tables))
}

#[test]
fn compares_physical_blocks_and_skips_encrypted_files() {
    let mut d = vec![0; HEADER * 3 + 16384];
    d[8..12].copy_from_slice(b"DUCK");
    d[12] = 64;
    let start = HEADER * 2;
    d[start + 8] = 7;
    d[start + 32] = 1;
    d[start + 40..start + 48].copy_from_slice(&16384u64.to_le_bytes());
    let mut f = Fields::new();
    let plot::Plot::Database(a) = storage(&d, &mut f).unwrap() else {
        panic!()
    };
    assert_eq!(f["Newest declared header"], "2");
    *d.last_mut().unwrap() = 1;
    let plot::Plot::Database(b) = storage(&d, &mut f).unwrap() else {
        panic!()
    };
    assert_ne!(a["Storage blocks"].rows, b["Storage blocks"].rows);
    d[start + 32] = 255;
    let plot::Plot::Database(c) = storage(&d, &mut f).unwrap() else {
        panic!()
    };
    assert!(!c.contains_key("Storage blocks"));
    d[20] = 1;
    assert!(storage(&d, &mut f).is_none());
}
