//! Fixed-size values in classic and 64-bit offset NetCDF files.
use super::*;
use formats::field;
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (out, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(out)
    }
    fn word(&mut self) -> Option<usize> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?) as usize)
    }
    fn string(&mut self) -> Option<String> {
        let n = self.word()?;
        if n > 256 {
            return None;
        }
        Some(
            std::str::from_utf8(&self.take(n.next_multiple_of(4))?[..n])
                .ok()?
                .to_owned(),
        )
    }
    fn count(&mut self, tag: usize) -> Option<usize> {
        let id = self.word()?;
        let n = self.word()?;
        (n <= 256 && (id == tag || id == 0 && n == 0)).then_some(n)
    }
    fn attrs(&mut self, prefix: &str, f: &mut Fields) -> Option<()> {
        for _ in 0..self.count(12)? {
            let name = self.string()?;
            let ty = self.word()?;
            let size = self.word()?.checked_mul(width(ty)?)?;
            if size > 1024 * 1024 {
                return None;
            }
            let bytes = &self.take(size.next_multiple_of(4))?[..size];
            let v = if ty == 2 {
                String::from_utf8_lossy(&bytes[..size.min(512)]).into_owned()
            } else {
                bytes
                    .chunks_exact(width(ty)?)
                    .take(12)
                    .filter_map(|v| value(v, ty))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            field(f, &format!("Attribute · {prefix}/{name}"), &v);
        }
        Some(())
    }
}
fn width(ty: usize) -> Option<usize> {
    match ty {
        1 | 2 => Some(1),
        3 => Some(2),
        4 | 5 => Some(4),
        6 => Some(8),
        _ => None,
    }
}
fn value(b: &[u8], ty: usize) -> Option<String> {
    Some(match ty {
        1 => (b[0] as i8).to_string(),
        2 => (b[0] as char).escape_default().to_string(),
        3 => i16::from_be_bytes(b.try_into().ok()?).to_string(),
        4 => i32::from_be_bytes(b.try_into().ok()?).to_string(),
        5 => f32::from_be_bytes(b.try_into().ok()?).to_string(),
        6 => f64::from_be_bytes(b.try_into().ok()?).to_string(),
        _ => return None,
    })
}
pub(super) fn tables(d: &[u8], f: &mut Fields) -> Option<plot::Plot> {
    let mut r = Reader(d);
    let wide = match r.take(4)? {
        b"CDF\x01" => false,
        b"CDF\x02" => true,
        _ => return None,
    };
    field(f, "NetCDF", if wide { "64-bit offset" } else { "Classic" });
    field(f, "Records", &r.word()?.to_string());
    let mut dims = vec![];
    for _ in 0..r.count(10)? {
        let name = r.string()?;
        let n = r.word()?;
        field(f, &format!("Dimension · {name}"), &n.to_string());
        dims.push((name, n));
    }
    r.attrs("", f)?;
    let mut tables = BTreeMap::new();
    let mut budget = 16384usize;
    for _ in 0..r.count(11)? {
        let name = r.string()?;
        let n = r.word()?;
        if n > 32 {
            return None;
        }
        let mut len = 1usize;
        let mut names = vec![];
        for _ in 0..n {
            let (key, size) = dims.get(r.word()?)?;
            len = len.checked_mul(*size)?;
            names.push(key.as_str());
        }
        r.attrs(&name, f)?;
        let ty = r.word()?;
        let size = width(ty)?;
        let declared = r.word()?;
        let offset = if wide {
            usize::try_from(u64::from_be_bytes(r.take(8)?.try_into().ok()?)).ok()?
        } else {
            r.word()?
        };
        let kind = ["", "byte", "char", "short", "int", "float", "double"][ty];
        field(
            f,
            &format!("Variable · {name}"),
            &format!("{kind} · {} · {len} fixed values", names.join(" × ")),
        );
        if len == 0 || budget == 0 {
            continue;
        }
        let bytes = len.checked_mul(size)?;
        if bytes > declared {
            return None;
        }
        let raw = d.get(offset..)?.get(..bytes)?;
        let mut rows = vec![];
        for (i, item) in raw.chunks_exact(size).take(2048.min(budget)).enumerate() {
            let v = value(item, ty)?;
            if i < 32 {
                field(f, &format!("Sample · {name}[{i}]"), &v)
            }
            rows.push(csv::StringRecord::from(vec![i.to_string(), v]));
            budget -= 1;
        }
        tables.insert(
            name,
            grid::Table {
                headers: csv::StringRecord::from(vec!["Flat index", kind]),
                rows,
                keyed: true,
            },
        );
    }
    Some(if tables.is_empty() {
        plot::Plot::None
    } else {
        plot::Plot::Database(tables)
    })
}
#[test]
fn classic_values() {
    let mut data = b"CDF\x01".to_vec();
    for v in [
        0u32, 10, 1, 1, 0x78000000, 2, 0, 0, 11, 1, 1, 0x76000000, 1, 0, 0, 0, 4, 8, 80, 100, 200,
    ] {
        data.extend(v.to_be_bytes())
    }
    let mut f = Fields::new();
    tables(&data, &mut f).unwrap();
    assert_eq!(f["Sample · v[1]"], "200");
    data.pop();
    assert!(tables(&data, &mut f).is_none());
}
