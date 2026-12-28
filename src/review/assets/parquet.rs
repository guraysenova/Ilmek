//! Compact-protocol metadata and first plain page of flat, required columns.
//! External column files, dictionary encodings and compressors are never opened.
use super::*;
use formats::field;
use plot::Plot;
#[derive(Default)]
struct Node<'a> {
    number: Option<i64>,
    data: Option<&'a [u8]>,
    fields: BTreeMap<i16, Node<'a>>,
    list: Vec<Node<'a>>,
}
impl Node<'_> {
    fn n(&self, id: i16) -> Option<usize> {
        usize::try_from(self.fields.get(&id)?.number?).ok()
    }
    fn text(&self) -> Option<&str> {
        std::str::from_utf8(self.data?)
            .ok()
            .filter(|s| s.len() <= 256)
    }
}
struct Compact<'a> {
    input: &'a [u8],
    remaining: usize,
}
impl<'a> Compact<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.input.split_at_checked(n)?;
        self.input = tail;
        Some(head)
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn unsigned(&mut self) -> Option<u64> {
        let mut n = 0;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            if shift == 63 && b > 1 {
                return None;
            }
            n |= u64::from(b & 127) << shift;
            if b < 128 {
                return Some(n);
            }
        }
        None
    }
    fn signed(&mut self) -> Option<i64> {
        let n = self.unsigned()?;
        Some((n >> 1) as i64 ^ -((n & 1) as i64))
    }
    fn node(&mut self, tag: u8, depth: usize) -> Option<Node<'a>> {
        if depth > 16 {
            return None;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        let mut node = Node::default();
        match tag {
            1 | 2 => {}
            3 => {
                self.byte()?;
            }
            4..=6 => node.number = Some(self.signed()?),
            7 => {
                self.take(8)?;
            }
            8 => {
                let n = usize::try_from(self.unsigned()?).ok()?;
                node.data = Some(self.take(n)?);
            }
            9 | 10 => {
                let header = self.byte()?;
                let count = if header >> 4 == 15 {
                    usize::try_from(self.unsigned()?).ok()?
                } else {
                    usize::from(header >> 4)
                };
                if count > 4096 || count > self.remaining || matches!(header & 15, 1 | 2) {
                    return None;
                }
                for _ in 0..count {
                    node.list.push(self.node(header & 15, depth + 1)?)
                }
            }
            12 => {
                let mut id = 0i16;
                loop {
                    let header = self.byte()?;
                    if header == 0 {
                        break;
                    }
                    id = if header < 16 {
                        i16::try_from(self.signed()?).ok()?
                    } else {
                        id.checked_add(i16::from(header >> 4))?
                    };
                    if node
                        .fields
                        .insert(id, self.node(header & 15, depth + 1)?)
                        .is_some()
                    {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        Some(node)
    }
}
fn values(body: &[u8], meta: &Node, ty: usize, rows: usize) -> Option<Vec<String>> {
    if meta.n(1)? != ty || meta.n(4)? != 0 || meta.n(5)? < rows {
        return None;
    }
    let offset = meta.n(9)?;
    if offset < 4 {
        return None;
    }
    let mut cur = Compact {
        input: body.get(offset..)?,
        remaining: 256,
    };
    let page = cur.node(12, 0)?;
    let desc = page.fields.get(&5)?;
    if page.n(1)? != 0 || desc.n(2)? != 0 || desc.n(1)? < rows || page.n(2)? != page.n(3)? {
        return None;
    }
    cur.input = cur.input.get(..page.n(3)?)?;
    let mut out = vec![];
    for _ in 0..rows {
        out.push(match ty {
            1 => i32::from_le_bytes(cur.take(4)?.try_into().ok()?).to_string(),
            2 => i64::from_le_bytes(cur.take(8)?.try_into().ok()?).to_string(),
            4 => f32::from_le_bytes(cur.take(4)?.try_into().ok()?).to_string(),
            5 => f64::from_le_bytes(cur.take(8)?.try_into().ok()?).to_string(),
            6 => {
                let n = u32::from_le_bytes(cur.take(4)?.try_into().ok()?) as usize;
                if n > 256 {
                    return None;
                }
                std::str::from_utf8(cur.take(n)?).ok()?.to_owned()
            }
            _ => return None,
        });
    }
    Some(out)
}
pub(super) fn preview(body: &[u8], footer: &[u8], f: &mut Fields) -> Option<Plot> {
    let mut cur = Compact {
        input: footer,
        remaining: 16384,
    };
    let root = cur.node(12, 0)?;
    if !cur.input.is_empty() {
        return None;
    }
    let schema = &root.fields.get(&2)?.list;
    let groups = &root.fields.get(&4)?.list;
    field(f, "Parquet rows", &root.n(3)?.to_string());
    field(f, "Row groups", &groups.len().to_string());
    for (i, col) in schema.iter().enumerate().skip(1).take(256) {
        let name = col.fields.get(&4)?.text()?;
        let ty = col
            .n(1)
            .and_then(|n| {
                [
                    "BOOLEAN",
                    "INT32",
                    "INT64",
                    "INT96",
                    "FLOAT",
                    "DOUBLE",
                    "BYTE_ARRAY",
                    "FIXED_LEN_BYTE_ARRAY",
                ]
                .get(n)
                .copied()
            })
            .unwrap_or("Group");
        field(f, &format!("Parquet column {i:03} · {name}"), ty);
    }
    let group = groups.first()?;
    let cols = &group.fields.get(&1)?.list;
    let count = group.n(3)?.min(100);
    if cols.is_empty()
        || cols.len() > 64
        || schema.len() != cols.len() + 1
        || schema[0].n(5)? != cols.len()
        || count == 0
    {
        return None;
    }
    let mut headers = csv::StringRecord::new();
    let mut rows = vec![csv::StringRecord::new(); count];
    for (chunk, definition) in cols.iter().zip(&schema[1..]) {
        if chunk.fields.contains_key(&1) || definition.n(3)? != 0 {
            return None;
        }
        let meta = chunk.fields.get(&3)?;
        let path = &meta.fields.get(&3)?.list;
        let name = definition.fields.get(&4)?.text()?;
        if path.len() != 1 || path[0].text()? != name {
            return None;
        }
        headers.push_field(name);
        for (r, value) in rows
            .iter_mut()
            .zip(values(body, meta, definition.n(1)?, count)?)
        {
            r.push_field(&value)
        }
    }
    field(f, "Sample", "First row group · plain physical values only");
    Some(Plot::Table(grid::Table {
        headers,
        rows,
        keyed: false,
    }))
}
#[test]
fn plain_page_and_compact_limits() {
    let mut body = b"PAR1".to_vec();
    body.extend([0x15, 0, 0x15, 8, 0x15, 8, 0x2c, 0x15, 2, 0x15, 0, 0, 0]);
    body.extend((-42i32).to_le_bytes());
    let meta = [0x15, 2, 0x26, 0, 0x15, 0, 0x16, 2, 0x46, 8, 0];
    let mut cur = Compact {
        input: &meta,
        remaining: 20,
    };
    let m = cur.node(12, 0).unwrap();
    assert_eq!(values(&body, &m, 1, 1).unwrap(), ["-42"]);
    assert!(values(&body, &m, 1, 2).is_none());
    for data in [
        &[0x1c; 18][..],
        &[0x15, 255, 255][..],
        &[0x19, 0xfc, 255, 127][..],
    ] {
        assert!(Compact {
            input: data,
            remaining: 256
        }
        .node(12, 0)
        .is_none());
    }
}
