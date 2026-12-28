//! Module headers, order lists and packed pattern comparisons. No sample playback.
use super::*;
use formats::field;
fn word(d: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(at..)?.get(..2)?.try_into().ok()?) as usize)
}
fn long(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(at..)?.get(..4)?.try_into().ok()?) as usize)
}
pub(super) fn parse(d: &[u8], kind: &str, f: &mut Fields) -> Option<plot::Plot> {
    let (title, order, count, offset, stride) = match kind {
        "xm" if d.starts_with(b"Extended Module: ") => {
            let n = word(d, 64)?;
            let len = long(d, 60)?;
            if n > 256 || len < 20 + n {
                return None;
            }
            field(f, "Channels", &word(d, 68)?.to_string());
            field(f, "Tempo", &word(d, 78)?.to_string());
            (
                d.get(17..37)?,
                d.get(80..80 + n)?,
                word(d, 70)?,
                60 + len,
                0,
            )
        }
        "it" if d.starts_with(b"IMPM") => {
            let n = word(d, 32)?;
            (
                d.get(4..30)?,
                d.get(192..192 + n)?,
                word(d, 38)?,
                192 + n + 4 * (word(d, 34)? + word(d, 36)?),
                4,
            )
        }
        "s3m" if d.get(44..48)? == b"SCRM" => {
            let n = word(d, 32)?;
            (
                d.get(..28)?,
                d.get(96..96 + n)?,
                word(d, 36)?,
                96 + n + word(d, 34)? * 2,
                2,
            )
        }
        "mod" => {
            let n = *d.get(950)? as usize;
            let channels = match d.get(1080..1084)? {
                b"M.K." | b"M!K!" | b"4CHN" => 4,
                b"6CHN" => 6,
                b"8CHN" => 8,
                _ => return None,
            };
            if n > 128 {
                return None;
            }
            let order = d.get(952..952 + n)?;
            field(f, "Channels", &channels.to_string());
            (
                d.get(..20)?,
                order,
                1 + *order.iter().max()? as usize,
                1084,
                channels * 256,
            )
        }
        _ => return None,
    };
    if count == 0 || count > 256 || order.len() > 1024 {
        return None;
    }
    field(f, "Module", &kind.to_ascii_uppercase());
    field(
        f,
        "Title",
        String::from_utf8_lossy(title).trim_matches('\0'),
    );
    field(f, "Patterns", &count.to_string());
    for (i, p) in order.iter().enumerate() {
        field(f, &format!("Order {i:04}"), &p.to_string())
    }
    let mut cursor = offset;
    let mut rows = vec![];
    let mut budget = 32 * 1024 * 1024usize;
    for i in 0..count {
        let (start, len, n) = match stride {
            0 => {
                let h = long(d, cursor)?;
                if !(9..=4096).contains(&h) {
                    return None;
                }
                let len = word(d, cursor + 7)?;
                let n = word(d, cursor + 5)?;
                cursor += h + len;
                (cursor - len, len, n)
            }
            4 => {
                let p = long(d, offset + 4 * i)?;
                if p == 0 {
                    (0, 0, 64)
                } else {
                    (p + 8, word(d, p)?, word(d, p + 2)?)
                }
            }
            2 => {
                let p = word(d, offset + 2 * i)? * 16;
                if p == 0 {
                    (0, 0, 64)
                } else {
                    (p + 2, word(d, p)?.checked_sub(2)?, 64)
                }
            }
            _ => (offset + stride * i, stride, 64),
        };
        budget = budget.checked_sub(len)?;
        let hash = format!("{:x}", Sha256::digest(d.get(start..)?.get(..len)?));
        field(f, &format!("Pattern {i:03}"), &format!("{n} rows · {hash}"));
        rows.push(csv::StringRecord::from(vec![
            i.to_string(),
            n.to_string(),
            len.to_string(),
            hash,
        ]));
    }
    Some(plot::Plot::Table(grid::Table {
        headers: csv::StringRecord::from(vec!["Pattern", "Rows", "Packed bytes", "SHA-256"]),
        rows,
        keyed: true,
    }))
}
#[test]
fn module_bounds() {
    for (ext, magic, at, size, orders, count) in [
        ("mod", &b"M.K."[..], 1080, 2108, 950, 0),
        ("it", &b"IMPM"[..], 0, 197, 32, 38),
        ("s3m", &b"SCRM"[..], 44, 99, 32, 36),
        ("xm", &b"Extended Module: "[..], 0, 345, 64, 70),
    ] {
        let mut d = vec![0; size];
        d[at..at + magic.len()].copy_from_slice(magic);
        d[orders] = 1;
        if count > 0 {
            d[count] = 1
        }
        if ext == "xm" {
            d[60..64].copy_from_slice(&276u32.to_le_bytes());
            d[336] = 9;
            d[341] = 64;
        }
        let mut f = Fields::new();
        assert!(parse(&d, ext, &mut f).is_some(), "{ext}");
        assert!(f.contains_key("Pattern 000"));
        assert!(parse(&d[..size - 1], ext, &mut Fields::new()).is_none());
    }
}
