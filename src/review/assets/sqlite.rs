//! Inspect bounded UTF-8 SQLite table B-trees directly. No connection, SQL, WAL or extensions.
use super::*;
use formats::field;
fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u16::from_be_bytes(data.get(offset..offset + 2)?.try_into().ok()?) as usize)
}
fn varint(cursor: &mut &[u8]) -> Option<u64> {
    let mut out = 0;
    for n in 0..9 {
        let (&b, rest) = cursor.split_first()?;
        *cursor = rest;
        if n == 8 {
            return Some((out << 8) | b as u64);
        }
        out = (out << 7) | (b & 127) as u64;
        if b < 128 {
            return Some(out);
        }
    }
    None
}
fn record(data: &[u8]) -> Option<Vec<String>> {
    let mut header = data;
    let n = usize::try_from(varint(&mut header)?).ok()?;
    header = data.get(data.len() - header.len()..n)?;
    let mut body = data.get(n..)?;
    let mut values = vec![];
    while !header.is_empty() {
        if values.len() >= 128 {
            return None;
        }
        let code = varint(&mut header)?;
        let len = match code {
            0 | 8 | 9 => 0,
            1..=4 => code as usize,
            5 => 6,
            6 | 7 => 8,
            10 | 11 => return None,
            _ => usize::try_from((code - 12) / 2).ok()?,
        };
        let bytes = body.get(..len)?;
        body = body.get(len..)?;
        let v = match code {
            0 => "NULL".into(),
            1..=6 => bytes
                .iter()
                .fold(if bytes[0] & 128 == 0 { 0i64 } else { -1 }, |v, b| {
                    (v << 8) | *b as i64
                })
                .to_string(),
            7 => f64::from_be_bytes(bytes.try_into().ok()?).to_string(),
            8 | 9 => (code - 8).to_string(),
            _ if code % 2 == 0 => format!("{len} bytes · {:x}", Sha256::digest(bytes)),
            _ => std::str::from_utf8(bytes).ok()?.chars().take(512).collect(),
        };
        values.push(v);
    }
    Some(values)
}
fn leaf(data: &[u8], page: usize, size: usize, limit: usize) -> Option<Vec<(i64, Vec<String>)>> {
    let start = page.checked_sub(1)?.checked_mul(size)?;
    let block = data.get(start..)?.get(..size)?;
    let h = block.get(if page == 1 { 100 } else { 0 }..)?;
    if h.first() != Some(&13) {
        return None;
    }
    let count = word(h, 3)?;
    let mut rows = vec![];
    let mut seen = BTreeSet::new();
    for i in 0..count.min(limit) {
        let pos = word(h, 8 + 2 * i)?;
        if !seen.insert(pos) {
            return None;
        }
        let mut cursor = block.get(pos..)?;
        let len = usize::try_from(varint(&mut cursor)?).ok()?;
        let id = varint(&mut cursor)? as i64;
        if len > size - 35 {
            continue;
        }
        rows.push((id, record(cursor.get(..len)?)?));
    }
    Some(rows)
}
type Records = Vec<(i64, Vec<String>)>;
fn tree(
    data: &[u8],
    page: usize,
    size: usize,
    limit: usize,
    remaining: &mut usize,
) -> Option<Records> {
    walk(data, page, size, limit, remaining, false).map(|v| v.0)
}
fn walk(
    data: &[u8],
    page: usize,
    size: usize,
    limit: usize,
    remaining: &mut usize,
    count_all: bool,
) -> Option<(Records, Option<usize>)> {
    let mut total = 0usize;
    let mut stack = vec![page];
    let mut seen = BTreeSet::new();
    let mut rows = vec![];
    while let Some(n) = stack.pop() {
        if count_all && rows.len() >= limit && (*remaining == 0 || seen.len() >= 256) {
            return Some((rows, None));
        }
        if !seen.insert(n) || seen.len() > 256 {
            return None;
        }
        *remaining = remaining.checked_sub(1)?;
        let start = n.checked_sub(1)?.checked_mul(size)?;
        let block = data.get(start..)?.get(..size)?;
        let header = block.get(if n == 1 { 100 } else { 0 }..)?;
        match header.first()? {
            13 => {
                let count = word(header, 3)?;
                if count * 2 + 8 > header.len() {
                    return None;
                }
                total += count;
                if rows.len() < limit {
                    rows.extend(leaf(data, n, size, limit - rows.len())?);
                }
                if rows.len() >= limit && !count_all {
                    break;
                }
            }
            5 => {
                let count = word(header, 3)?;
                if count + stack.len() > 8192 {
                    return None;
                }
                let pointer = |bytes: &[u8]| {
                    Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?) as usize)
                };
                stack.push(pointer(header.get(8..)?)?);
                for i in (0..count).rev() {
                    let pos = word(header, 12 + i * 2)?;
                    stack.push(pointer(block.get(pos..)?)?);
                }
            }
            _ => return None,
        }
    }
    Some((rows, Some(total)))
}
pub(super) fn inspect(data: &[u8], fields: &mut Fields) -> Option<BTreeMap<String, grid::Table>> {
    let size = match word(data, 16)? {
        1 => 65536,
        n if n.is_power_of_two() && n >= 512 => n,
        _ => return None,
    };
    if data.get(56..60)? != [0, 0, 0, 1] || data[20] != 0 {
        return None;
    }
    let mut tables = BTreeMap::new();
    let mut pages = 512;
    let mut cells = 32000usize;
    let mut bytes = 4 * 1024 * 1024usize;
    for (_, cols) in tree(data, 1, size, 128, &mut pages)? {
        if cols.len() != 5 {
            return None;
        }
        let name = &cols[1];
        field(fields, &format!("{} · {name}", cols[0]), &cols[4]);
        if cols[0] != "table" || name.starts_with("sqlite_") {
            continue;
        }
        schema::table_definition(&cols[4], fields, &mut diagram::Graph::default());
        if cells == 0 || bytes == 0 {
            field(fields, "Database limit", "Table sampling budget exhausted");
            break;
        }
        let Some((rows, count)) = walk(data, cols[3].parse().ok()?, size, 100, &mut pages, true)
        else {
            field(
                fields,
                &format!("Rows · {name}"),
                "Unsupported tree or overflow records",
            );
            continue;
        };
        if let Some(count) = count {
            field(fields, &format!("Row count · {name}"), &count.to_string());
        }
        let pk = primary(&cols[4]);
        let mut records = vec![];
        let mut width = 0;
        for (id, values) in rows {
            let cost = values.iter().map(String::len).sum::<usize>() + 24;
            if values.len() >= cells || cost > bytes {
                cells = 0;
                field(fields, "Database limit", "Table sampling budget exhausted");
                break;
            }
            cells -= values.len() + 1;
            bytes -= cost;
            width = width.max(values.len());
            let mut record = csv::StringRecord::new();
            record.push_field(&id.to_string());
            for v in &values {
                record.push_field(v)
            }
            records.push(record);
            field(
                fields,
                &format!("Row · {name} · {id}"),
                &format!("{values:?}"),
            )
        }
        field(
            fields,
            &format!("Sampled rows · {name}"),
            &records.len().to_string(),
        );
        let mut headers = csv::StringRecord::new();
        headers.push_field("rowid");
        for i in 1..=width {
            if let Some((_, key)) = pk.as_ref().filter(|(index, _)| *index + 1 == i) {
                headers.push_field(&format!("PK · {key}"))
            } else {
                headers.push_field(&format!("Field {i}"))
            }
        }
        tables.insert(
            name.clone(),
            grid::Table {
                headers,
                rows: records,
                keyed: true,
            },
        );
    }
    Some(tables)
}
#[test]
fn record_values() {
    assert_eq!(
        record(&[4, 1, 17, 9, 255, b'o', b'k']).unwrap(),
        ["-1", "ok", "1"]
    );
    assert!(record(&[8, 1, 2]).is_none());
    assert_eq!(varint(&mut &[0x81u8, 2][..]), Some(130));
}

#[test]
fn interior_pages_and_cycles() {
    let mut data = vec![0; 1536];
    data[100] = 5;
    data[104] = 1;
    data[111] = 3;
    data[112..114].copy_from_slice(&500u16.to_be_bytes());
    data[503] = 2;
    for base in [512, 1024] {
        data[base] = 13;
        data[base + 4] = 1;
        data[base + 8..base + 10].copy_from_slice(&508u16.to_be_bytes());
        data[base + 508..base + 512].copy_from_slice(&[2, (base / 512) as u8, 2, 9]);
    }
    let (one, count) = walk(&data, 1, 512, 1, &mut 3, true).unwrap();
    assert_eq!(count, Some(2));
    assert_eq!(one.len(), 1);
    let rows = tree(&data, 1, 512, 100, &mut 3).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].1, ["1"]);
    assert!(tree(&data, 1, 512, 100, &mut 2).is_none());
    data[503] = 1;
    assert!(tree(&data, 1, 512, 100, &mut 3).is_none());
}

fn primary(sql: &str) -> Option<(usize, String)> {
    let body = sql.split_once('(')?.1.rsplit_once(')')?.0;
    if body.contains(['(', ')', '\'', '"', '[', '\x60', '/', '-']) {
        return None;
    }
    for (i, decl) in body.split(',').enumerate() {
        let mut words = decl.split_whitespace();
        let name = words.next()?;
        let kind = words.next()?;
        if kind.eq_ignore_ascii_case("INTEGER") {
            continue;
        }
        let rest = words.map(str::to_ascii_uppercase).collect::<Vec<_>>();
        if rest.windows(2).any(|w| w == ["PRIMARY", "KEY"]) {
            return Some((i, name.into()));
        }
    }
    None
}
#[test]
fn inline_primary_keys() {
    assert_eq!(
        primary("create table a (value real, token text primary key)"),
        Some((1, "token".into()))
    );
    assert!(primary("create table a (token integer primary key)").is_none());
    assert!(primary("create table a (x text, y text, primary key(x,y))").is_none());
}
