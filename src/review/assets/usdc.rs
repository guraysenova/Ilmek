//! Read a single default points attribute, without composing layers or resolving assets.
//! Binary layout reference: OpenUSD crateFile.cpp and integerCoding.cpp.
use super::*;
const MAX_ROWS: usize = 65536;
struct Input<'a>(&'a [u8]);
impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (front, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(front)
    }
    fn size(&mut self, max: usize) -> Option<usize> {
        let n = usize::try_from(u64::from_le_bytes(self.take(8)?.try_into().ok()?)).ok()?;
        (n <= max).then_some(n)
    }
    fn block(&mut self, max: usize) -> Option<Vec<u8>> {
        let len = self.size(4 * 1024 * 1024)?;
        let bytes = self.take(len)?.strip_prefix(&[0])?;
        let mut out = vec![0; max];
        let n = lz4_flex::block::decompress_into(bytes, &mut out).ok()?;
        out.truncate(n);
        Some(out)
    }
    fn indices(&mut self, n: usize) -> Option<Vec<i32>> {
        if n > MAX_ROWS {
            return None;
        }
        let bytes = self.block(4 + n.div_ceil(4) + 4 * n)?;
        let mut raw = Input(&bytes);
        let common = i32::from_le_bytes(raw.take(4)?.try_into().ok()?);
        let codes = raw.take(n.div_ceil(4))?;
        let mut value = 0i32;
        let mut result = Vec::with_capacity(n);
        for i in 0..n {
            let delta = match (codes[i / 4] >> (2 * (i % 4))) & 3 {
                0 => common,
                1 => i32::from(raw.take(1)?[0] as i8),
                2 => i32::from(i16::from_le_bytes(raw.take(2)?.try_into().ok()?)),
                _ => i32::from_le_bytes(raw.take(4)?.try_into().ok()?),
            };
            value = value.wrapping_add(delta);
            result.push(value);
        }
        raw.0.is_empty().then_some(result)
    }
}

pub(super) fn positions(
    data: &[u8],
    sections: &BTreeMap<&str, &[u8]>,
    fields: &mut Fields,
) -> Option<Vec<[f32; 3]>> {
    let mut tokens = Input(sections.get("TOKENS")?);
    let nt = tokens.size(MAX_ROWS)?;
    let len = tokens.size(2 * 1024 * 1024)?;
    let pool = tokens.block(len)?;
    if pool.len() != len || pool.last() != Some(&0) {
        return None;
    }
    let names = pool[..len - 1]
        .split(|&b| b == 0)
        .take(nt + 1)
        .collect::<Vec<_>>();
    if names.len() != nt {
        return None;
    }

    let mut paths = Input(sections.get("PATHS")?);
    let slots = paths.size(MAX_ROWS)?;
    let count = paths.size(slots)?;
    let mut is_points = vec![false; slots];
    for (index, token) in paths.indices(count)?.into_iter().zip(paths.indices(count)?) {
        if token < 0 && *names.get(token.unsigned_abs() as usize)? == b"points" {
            *is_points.get_mut(index as usize)? = true;
        }
    }
    let mut values = Input(sections.get("FIELDS")?);
    let nf = values.size(MAX_ROWS)?;
    let keys = values.indices(nf)?;
    let reps = values.block(nf * 8)?;
    if reps.len() != nf * 8 {
        return None;
    }
    let mut sets = Input(sections.get("FIELDSETS")?);
    let ns = sets.size(MAX_ROWS)?;
    let ids = sets.indices(ns)?;
    let mut specs = Input(sections.get("SPECS")?);
    let n = specs.size(MAX_ROWS)?;
    let mut budget = MAX_ROWS;
    for (path, set) in specs.indices(n)?.into_iter().zip(specs.indices(n)?) {
        if !*is_points.get(path as usize)? {
            continue;
        }
        for &id in ids.get(set as usize..)? {
            budget = budget.checked_sub(1)?;
            if id == -1 {
                break;
            }
            let i = id as usize;
            if *names.get(*keys.get(i)? as usize)? != b"default" {
                continue;
            }
            let rep = u64::from_le_bytes(reps[i * 8..i * 8 + 8].try_into().ok()?);
            // Array, non-inline, uncompressed Vec3f.
            if rep >> 48 != 0x8018 {
                continue;
            }
            let pos = usize::try_from(rep & 0x0000_ffff_ffff_ffff).ok()?;
            if pos < 88 {
                continue;
            }
            let mut array = Input(data.get(pos..)?);
            let total = array.size(2_000_000)?;
            if total == 0 {
                return None;
            }
            let mut result = Vec::new();
            for triple in array
                .take(total * 12)?
                .chunks_exact(12)
                .step_by(total.div_ceil(8192))
            {
                let mut point = [0.; 3];
                for (v, raw) in point.iter_mut().zip(triple.chunks_exact(4)) {
                    *v = f32::from_le_bytes(raw.try_into().ok()?);
                    if !v.is_finite() || v.abs() > 1e15 {
                        return None;
                    }
                }
                result.push(point);
            }
            formats::field(
                fields,
                "USD points",
                &format!("{total} · first default array, local space"),
            );
            return Some(result);
        }
    }
    None
}

#[test]
fn only_default_points_are_sampled() {
    fn block(bytes: &[u8]) -> Vec<u8> {
        let packed = lz4_flex::block::compress(bytes);
        [
            ((packed.len() + 1) as u64).to_le_bytes().as_slice(),
            &[0],
            &packed,
        ]
        .concat()
    }
    fn table(n: u64, columns: &[i32]) -> Vec<u8> {
        let mut bytes = n.to_le_bytes().to_vec();
        for v in columns {
            bytes.extend(block(&[v.to_le_bytes().as_slice(), &[0]].concat()))
        }
        bytes
    }
    let tokens = [table(3, &[]), table(16, &[]), block(b"\0points\0default\0")].concat();
    let paths = [table(1, &[]), table(1, &[0, -1, 0])].concat();
    let values = [
        table(1, &[2]),
        block(&0x8018_0000_0000_0058u64.to_le_bytes()),
    ]
    .concat();
    let sets = [table(2, &[]), block(&[0, 0, 0, 0, 4, 255])].concat();
    let specs = table(1, &[0, 0, 1]);
    let mut sections = BTreeMap::from([
        ("TOKENS", tokens.as_slice()),
        ("PATHS", &paths),
        ("FIELDS", &values),
        ("FIELDSETS", &sets),
        ("SPECS", &specs),
    ]);
    let mut data = vec![0; 88];
    data.extend(1u64.to_le_bytes());
    data.extend([1f32, 2., 3.].map(f32::to_le_bytes).concat());
    let mut fields = Fields::new();
    assert_eq!(
        positions(&data, &sections, &mut fields).unwrap(),
        vec![[1., 2., 3.]]
    );
    assert!(positions(&data[..107], &sections, &mut fields).is_none());
    sections.insert("FIELDS", &[255; 8]);
    assert!(positions(&data, &sections, &mut fields).is_none());
}
