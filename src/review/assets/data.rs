use super::*;
use formats::field;
use quick_xml::{events::Event, Reader};

pub(super) fn table(
    data: &[u8],
    delimiter: u8,
    fields: &mut Fields,
) -> Result<grid::Table, &'static str> {
    // A tiny file of separators can allocate millions of field offsets in
    // a growable reader. Give the parser fixed output buffers instead.
    use csv_core::ReadRecordResult;
    const MAX_RECORD: usize = 1024 * 1024;
    const MAX_COLUMNS: usize = 256;
    let mut input = data;
    let mut reader = csv_core::ReaderBuilder::new().delimiter(delimiter).build();
    let mut buffer = vec![0; input.len().min(MAX_RECORD) + 1];
    let mut ends = [0usize; MAX_COLUMNS + 1];
    let mut next = || -> Result<Option<csv::StringRecord>, &'static str> {
        let (mut bytes, mut cols) = (0, 0);
        loop {
            let (state, consumed, written, fields) =
                reader.read_record(input, &mut buffer[bytes..], &mut ends[cols..]);
            input = &input[consumed..];
            bytes += written;
            cols += fields;
            if cols > MAX_COLUMNS || state == ReadRecordResult::OutputEndsFull {
                return Err("Table row exceeds 256 columns");
            }
            if bytes > MAX_RECORD || state == ReadRecordResult::OutputFull {
                return Err("Table row exceeds 1 MiB");
            }
            match state {
                ReadRecordResult::End => return Ok(None),
                ReadRecordResult::Record => break,
                ReadRecordResult::InputEmpty => continue,
                _ => return Err("Invalid delimited record"),
            }
        }
        let mut record = csv::StringRecord::with_capacity(bytes, cols);
        let mut start = 0;
        for &end in &ends[..cols] {
            let value =
                std::str::from_utf8(&buffer[start..end]).map_err(|_| "Invalid delimited record")?;
            record.push_field(value);
            start = end;
        }
        Ok(Some(record))
    };
    let headers = next()?
        .filter(|r| !r.is_empty())
        .ok_or("Expected 1 to 256 columns")?;
    let mut rows = vec![];
    let mut unique = BTreeSet::new();
    let mut keyed = true;
    let mut cells = 0;
    while let Some(r) = next()? {
        cells += r.len();
        if cells > 32000 || rows.len() >= 4096 {
            field(fields, "Limit", "Only the first rows are shown");
            break;
        }
        let id = r.get(0).unwrap_or_default();
        keyed &= !id.is_empty() && id.len() <= 80 && unique.insert(id.to_owned());
        rows.push(r);
    }
    field(
        fields,
        "Alignment",
        if keyed {
            "First column (unique keys)"
        } else {
            "Row number"
        },
    );
    field(fields, "Rows shown", &rows.len().to_string());
    for (j, name) in headers.iter().enumerate() {
        let mut kind = None;
        for v in rows
            .iter()
            .filter_map(|r| r.get(j))
            .filter(|s| !s.is_empty())
        {
            let next = if v.parse::<f64>().is_ok_and(f64::is_finite) {
                "number"
            } else if matches!(v, "true" | "false") {
                "boolean"
            } else {
                "text"
            };
            if kind.is_some_and(|previous| previous != next) {
                kind = Some("mixed");
                break;
            }
            kind = Some(next);
        }
        field(
            fields,
            &format!("Column {j:03}"),
            &format!("{} · {name}", kind.unwrap_or("empty")),
        );
    }
    'properties: for (i, r) in rows.iter().enumerate() {
        let id = if keyed {
            format!("{:?}", &r[0])
        } else {
            format!("#{:05}", i + 1)
        };
        for (j, v) in r.iter().enumerate() {
            if fields.len() >= 4095 {
                field(fields, "Limit", "Property limit reached");
                break 'properties;
            }
            let title = headers
                .get(j)
                .unwrap_or("")
                .chars()
                .take(64)
                .collect::<String>();
            field(fields, &format!("{id} · {} {title}", j + 1), v)
        }
    }
    Ok(grid::Table {
        headers,
        rows,
        keyed,
    })
}

pub(super) fn xml(text: &str, fields: &mut Fields) -> Result<(), &'static str> {
    let mut reader = Reader::from_str(text);
    let mut paths = vec![String::new()];
    let mut counters = vec![0usize];
    let mut content = 0usize;
    for _ in 0..50000 {
        if fields.len() >= 4095 {
            break;
        }
        let event = reader.read_event().map_err(|_| "Malformed XML")?;
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                if paths.len() > 64 {
                    return Err("XML nesting limit");
                }
                let name = String::from_utf8_lossy(tag.name().as_ref()).into_owned();
                if matches!(
                    name.as_str(),
                    "PackageReference" | "PackageVersion" | "dependency"
                ) {
                    let mut id = None;
                    let mut version = None;
                    for attr in tag.attributes().take(32).flatten() {
                        let value = String::from_utf8_lossy(&attr.value)
                            .chars()
                            .take(256)
                            .collect::<String>();
                        match attr.key.as_ref() {
                            b"id" | b"Include" | b"Update" => id = Some(value),
                            b"Version" | b"version" => version = Some(value),
                            _ => (),
                        }
                    }
                    if let (Some(k), Some(v)) = (id, version) {
                        field(fields, &format!("Dependency · {k}"), &v)
                    }
                }
                let n = counters.last_mut().unwrap();
                *n += 1;
                let path = format!("{}/{name}[{n}]", paths.last().unwrap());
                if path.len() > 192 {
                    return Err("XML path limit");
                }
                field(fields, &path, "Element");
                for attr in tag.attributes().take(64) {
                    let attr = attr.map_err(|_| "Invalid attribute")?;
                    let key = String::from_utf8_lossy(attr.key.as_ref());
                    field(
                        fields,
                        &format!("{path}/@{key}"),
                        &String::from_utf8_lossy(&attr.value),
                    );
                }
                if matches!(event, Event::Start(_)) {
                    paths.push(path);
                    counters.push(0)
                }
            }
            Event::End(_) => {
                if paths.len() == 1 {
                    return Err("Unmatched XML end tag");
                }
                paths.pop();
                counters.pop();
            }
            Event::Text(_) | Event::CData(_) | Event::GeneralRef(_) => {
                let value = String::from_utf8_lossy(event.as_ref());
                if !value.trim().is_empty() {
                    content += 1;
                    field(
                        fields,
                        &format!("{}/text[{content}]", paths.last().unwrap()),
                        value.trim(),
                    )
                }
            }
            Event::DocType(_) => return Err("XML document types are disabled"),
            Event::Eof => {
                return if paths.len() == 1 {
                    Ok(())
                } else {
                    Err("Unclosed XML element")
                }
            }
            _ => {}
        }
    }
    Err("XML event or property limit")
}
pub(super) fn toml(text: &str, fields: &mut Fields) -> Result<(), &'static str> {
    fn visit(t: &toml_edit::Table, path: &str, fields: &mut Fields) {
        for (key, item) in t.iter() {
            if fields.len() >= 4096 || path.len() > 180 {
                break;
            }
            let k = format!("{path}/{key}");
            if let Some(child) = item.as_table() {
                visit(child, &k, fields)
            } else if let Some(tables) = item.as_array_of_tables() {
                for (i, child) in tables.iter().enumerate() {
                    visit(child, &format!("{k}/{i}"), fields)
                }
            } else {
                field(fields, &k, &item.to_string())
            }
        }
    }
    let doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| "Invalid TOML")?;
    if let Some(packages) = doc.get("package").and_then(|v| v.as_array_of_tables()) {
        for p in packages.iter().take(2048) {
            if let (Some(name), Some(v)) = (
                p.get("name").and_then(|i| i.as_str()),
                p.get("version").and_then(|i| i.as_str()),
            ) {
                field(fields, &format!("Dependency · {name}"), v);
                if let Some(source) = p.get("source").and_then(|v| v.as_str()) {
                    field(fields, &format!("Source · {name}"), source)
                }
            }
        }
    }
    if let Some(deps) = doc
        .get("project")
        .and_then(|v| v.get("dependencies"))
        .and_then(|v| v.as_array())
    {
        for spec in deps.iter().take(2048).filter_map(|s| s.as_str()) {
            let name = spec
                .split(['[', ' ', '=', '~', '!', '>', '<', ';', '@'])
                .next()
                .unwrap_or("");
            if !name.is_empty() && !spec.contains("://") {
                field(
                    fields,
                    &format!("Dependency · {name}"),
                    spec[name.len()..].trim(),
                )
            }
        }
    }
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(t) = doc.get(section).and_then(|item| item.as_table()) {
            for (name, v) in t.iter().take(2048) {
                field(
                    fields,
                    &format!("Dependency · {section}/{name}"),
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string())
                        .trim(),
                )
            }
        }
    }
    for (name, item) in doc
        .get("features")
        .and_then(|v| v.as_table())
        .into_iter()
        .flat_map(|t| t.iter())
        .take(512)
    {
        field(fields, &format!("Feature · {name}"), &item.to_string());
    }
    visit(doc.as_table(), "$", fields);
    Ok(())
}
#[test]
fn cells_and_paths() {
    let mut f = Fields::new();
    table(b"id,name\n2,\"a,b\"\n1,x", b',', &mut f).unwrap();
    assert_eq!(f["\"2\" · 2 name"], "a,b");
    xml("<a><b id='1'>name</b></a>", &mut f).unwrap();
    assert_eq!(f["/a[1]/b[1]/@id"], "1");
    assert!(xml("<!DOCTYPE a><a/>", &mut f).is_err());
    toml("[a]\nx=1\n[b]\nx=2", &mut f).unwrap();
    assert_ne!(f["$/a/x"], f["$/b/x"]);
}

#[test]
fn manifest_versions() {
    let mut f = Fields::new();
    xml(
        r#"<Project><PackageReference Include="Test" Version="2.1.0"/></Project>"#,
        &mut f,
    )
    .unwrap();
    toml(
        "[project]\ndependencies = ['name>=1.0']\n[features]\nfoo=['bar']",
        &mut f,
    )
    .unwrap();
    assert_eq!(f["Dependency · Test"], "2.1.0");
    assert_eq!(f["Dependency · name"], ">=1.0");
    assert!(f.contains_key("Feature · foo"));
}

#[test]
fn delimited_limits_apply_before_decoding_excess_columns() {
    let read = |d: &[u8]| table(d, b',', &mut Fields::new());
    assert!(read(&vec![b','; 65536]).is_err());
    assert!(read(format!("id,name\n1,{}", ",".repeat(256)).as_bytes()).is_err());
    let quoted = format!("id,name\n1,\"{}\nline\"", ",".repeat(500));
    let t = read(quoted.as_bytes()).unwrap();
    assert_eq!(t.rows[0].len(), 2);
    assert!(t.rows[0][1].ends_with("\nline"));
    let full = format!("a\n{}", "a".repeat(1024 * 1024));
    assert!(read(full.as_bytes()).is_ok());
    assert!(read(format!("{full}b").as_bytes()).is_err());
    let wide = ",".repeat(255);
    assert_eq!(read(wide.as_bytes()).unwrap().headers.len(), 256);
}
