//! Read text and cell values from bounded, CRC-verified package members.
use super::*;
use formats::field;
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};

// Limit nesting independently of XML byte and event caps. A premature
// EOF must not turn a partial worksheet into a complete comparison.
fn next_event<'a>(reader: &mut Reader<&'a [u8]>, depth: &mut usize) -> Option<Event<'a>> {
    let event = reader.read_event().ok()?;
    match &event {
        Event::Start(_) => {
            *depth += 1;
            if *depth > 96 {
                return None;
            }
        }
        Event::End(_) => *depth = depth.checked_sub(1)?,
        Event::Eof if *depth != 0 => return None,
        Event::DocType(_) => return None,
        _ => (),
    }
    Some(event)
}
fn attr(node: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    node.attributes()
        .take(32)
        .flatten()
        .find(|a| a.key.as_ref() == key)
        .map(|a| {
            String::from_utf8_lossy(&a.value)
                .chars()
                .take(100)
                .collect()
        })
}
fn read_part(xml: &[u8], title: &str, fields: &mut Fields, shared: &mut Vec<String>) -> Option<()> {
    let mut depth = 0usize;
    let mut reader = Reader::from_reader(xml);
    let mut line = String::new();
    let mut n = 0;
    let mut cell = String::new();
    let mut format = String::new();
    let mut formula = String::new();
    let mut in_formula = false;
    let mut in_text = false;
    for _ in 0..100000 {
        if fields.len() >= 4095 {
            return None;
        }
        match next_event(&mut reader, &mut depth)? {
            Event::Start(e) | Event::Empty(e)
                if title == "Paragraph" && e.local_name().as_ref() == b"pStyle" =>
            {
                if let Some(style) = attr(&e, b"w:val") {
                    field(fields, &format!("Paragraph style · {:05}", n + 1), &style);
                }
            }
            Event::Start(e) => match e.local_name().as_ref() {
                b"c" => {
                    cell = attr(&e, b"r")?;
                    format = attr(&e, b"t").unwrap_or_default();
                    line.clear();
                    formula.clear()
                }
                b"f" => in_formula = true,
                b"t" | b"v" | b"p" | b"span" => in_text = true,
                _ => {}
            },
            Event::Text(e) if in_text || in_formula => {
                let dest = if in_formula { &mut formula } else { &mut line };
                if dest.len() < 1024 {
                    dest.extend(e.decode().ok()?.chars().take(512))
                }
            }
            Event::GeneralRef(r) if in_text || in_formula => {
                let dest = if in_formula { &mut formula } else { &mut line };
                if dest.len() < 1024 {
                    dest.push(match &r[..] {
                        b"amp" => '&',
                        b"lt" => '<',
                        b"gt" => '>',
                        b"quot" => '"',
                        b"apos" => '\'',
                        _ => '�',
                    })
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"f" => in_formula = false,
                b"t" | b"v" => in_text = false,
                b"si" if title == "Strings" => {
                    if shared.len() >= 16384 {
                        return None;
                    }
                    shared.push(std::mem::take(&mut line));
                }
                b"p" if title != "Strings" && !title.starts_with("Sheet") => {
                    n += 1;
                    field(fields, &format!("{title} · {n:05}"), line.trim());
                    line.clear();
                    in_text = false;
                }
                b"c" if !cell.is_empty() => {
                    let v = if format == "s" {
                        shared.get(line.parse::<usize>().ok()?)?.as_str()
                    } else {
                        &line
                    };
                    field(fields, &format!("{title} · {cell}"), v);
                    if !formula.is_empty() {
                        field(fields, &format!("{title} · {cell} formula"), &formula)
                    }
                    cell.clear();
                    line.clear();
                }
                _ => {}
            },

            Event::Eof => return Some(()),
            _ => {}
        }
    }
    None
}
pub(super) fn inspect(data: &[u8], ext: &str, fields: &mut Fields) {
    let mut names = vec![];
    match ext {
        "docx" => names.push(("word/document.xml".to_owned(), "Paragraph".into())),
        "odt" | "ods" | "odp" => names.push(("content.xml".into(), "Paragraph".into())),
        "pptx" => {
            let order = composite::member(data, b"ppt/presentation.xml", 256 * 1024)
                .zip(composite::member(
                    data,
                    b"ppt/_rels/presentation.xml.rels",
                    256 * 1024,
                ))
                .and_then(|(xml, rels)| slide_order(&xml, &rels));
            for (index, (id, i)) in order
                .unwrap_or_else(|| (1..=16).map(|i| (String::new(), i)).collect())
                .into_iter()
                .enumerate()
            {
                let position = index + 1;
                if !id.is_empty() {
                    field(
                        fields,
                        &format!("Slide position · ID {id}"),
                        &position.to_string(),
                    );
                }
                names.push((
                    format!("ppt/slides/slide{i}.xml"),
                    format!("Slide {position:02}"),
                ));
                names.push((
                    format!("ppt/notesSlides/notesSlide{i}.xml"),
                    format!("Notes {position:02}"),
                ))
            }
        }
        "xlsx" => {
            names.push(("xl/sharedStrings.xml".into(), "Strings".into()));
            for i in 1..=16 {
                names.push((
                    format!("xl/worksheets/sheet{i}.xml"),
                    format!("Sheet {i:02}"),
                ))
            }
        }
        _ => return,
    }
    let mut shared = vec![];
    let mut remaining = 8 * 1024 * 1024;
    for (name, title) in names {
        if !fields.contains_key(&format!("Entry · {name}")) {
            continue;
        }
        let Some(part) = composite::member(data, name.as_bytes(), remaining.min(2 * 1024 * 1024))
        else {
            field(
                fields,
                &format!("Skipped · {name}"),
                "Unavailable, invalid or over budget",
            );
            continue;
        };
        remaining -= part.len();
        if read_part(&part, &title, fields, &mut shared).is_none() {
            field(
                fields,
                &format!("Incomplete · {name}"),
                "Invalid XML or limit reached",
            )
        }
    }
}
#[test]
fn formulas_are_text() {
    let mut f = Fields::new();
    read_part(
        br#"<row><c r="C3"><f>A1+B2</f><v>7</v></c></row>"#,
        "Sheet 01",
        &mut f,
        &mut vec![],
    )
    .unwrap();
    assert_eq!(f["Sheet 01 · C3 formula"], "A1+B2");
    assert_eq!(f["Sheet 01 · C3"], "7");
}
// Keep worksheets sparse. A single value at XFD1048576 must not allocate a dense grid.
pub(super) fn sheets(fields: &Fields) -> BTreeMap<usize, grid::Table> {
    let mut sheets = BTreeMap::new();
    for (key, v) in fields {
        let Some((n, addr)) = key.strip_prefix("Sheet ").and_then(|k| k.split_once(" · ")) else {
            continue;
        };
        let Ok(n) = n.parse::<usize>() else { continue };
        if addr.is_empty() || addr.contains(' ') {
            continue;
        }
        let table = sheets.entry(n).or_insert_with(|| grid::Table {
            headers: csv::StringRecord::from(vec!["Address", "Cached value", "Formula"]),
            rows: vec![],
            keyed: true,
        });
        let formula = fields
            .get(&format!("{key} formula"))
            .map(String::as_str)
            .unwrap_or("");
        table
            .rows
            .push(csv::StringRecord::from(vec![addr, v.as_str(), formula]));
    }
    sheets
}
#[test]
fn sparse_sheet_selection() {
    let f = Fields::from([
        ("Sheet 01 · A1".into(), "3".into()),
        ("Sheet 01 · A1 formula".into(), "1+2".into()),
        ("Sheet 02 · XFD1048576".into(), "text".into()),
    ]);
    let sheets = sheets(&f);
    assert_eq!(sheets.len(), 2);
    assert_eq!(&sheets[&1].rows[0][2], "1+2");
    assert_eq!(sheets[&2].rows.len(), 1);
}

pub(super) fn ods(data: &[u8], fields: &mut Fields) -> Option<BTreeMap<String, grid::Table>> {
    let xml = composite::member(data, b"content.xml", 2 * 1024 * 1024)?;
    spreadsheet(&xml, fields)
}

fn spreadsheet(xml: &[u8], fields: &mut Fields) -> Option<BTreeMap<String, grid::Table>> {
    let mut depth = 0usize;
    let mut reader = Reader::from_reader(xml);
    let mut tables = BTreeMap::new();
    let mut name = String::new();
    let mut rows = vec![];
    let mut row = Vec::<String>::new();
    let mut width = 0;
    let mut copies = 1;
    let mut repeat = 1;
    let mut cell = None::<String>;
    let mut cached = String::new();
    let mut formula = String::new();
    let mut budget = 32000usize;
    let mut bytes = 4 * 1024 * 1024usize;
    let mut limited = false;
    for _ in 0..100000 {
        let event = next_event(&mut reader, &mut depth)?;
        if let Event::Start(ref e) | Event::Empty(ref e) = event {
            let count = |key: &[u8]| {
                attr(e, key)
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1)
            };
            match e.local_name().as_ref() {
                b"table" => {
                    if !name.is_empty() || tables.len() >= 16 {
                        return None;
                    }
                    name = attr(e, b"table:name")
                        .unwrap_or_else(|| format!("Sheet {}", tables.len() + 1));
                    rows.clear();
                    width = 0;
                }
                b"table-row" => {
                    row.clear();
                    copies = count(b"table:number-rows-repeated");
                }
                b"table-cell" | b"covered-table-cell" => {
                    cell = Some(String::new());
                    cached = attr(e, b"office:value").unwrap_or_default();
                    formula = attr(e, b"table:formula").unwrap_or_default();
                    repeat = count(b"table:number-columns-repeated");
                }
                _ => (),
            }
        }
        let event = match event {
            Event::Empty(tag) => Event::End(tag.to_end().into_owned()),
            e => e,
        };
        match event {
            Event::GeneralRef(r) if cell.is_some() => {
                let dest = cell.as_mut()?;
                if dest.len() < 512 {
                    dest.push(match &r[..] {
                        b"amp" => '&',
                        b"lt" => '<',
                        b"gt" => '>',
                        b"apos" => '\'',
                        b"quot" => '"',
                        _ => r.resolve_char_ref().ok()??,
                    })
                }
            }
            Event::Text(t) if cell.is_some() => {
                let value = cell.as_mut()?;
                if value.len() < 512 {
                    value.extend(t.decode().ok()?.chars().take(512));
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"table-cell" | b"covered-table-cell" => {
                    let mut value = cell.take()?;
                    if value.trim().is_empty() {
                        value = std::mem::take(&mut cached)
                    }
                    if !formula.is_empty() {
                        field(
                            fields,
                            &format!("Formula · {name} · R{}C{}", rows.len() + 1, row.len() + 1),
                            &formula,
                        );
                        value = format!("{formula} → {value}");
                    }
                    let n = repeat.min(256 - row.len());
                    limited |= n < repeat;
                    row.extend(std::iter::repeat_n(value, n));
                }
                b"table-row" => {
                    if row.is_empty() {
                        continue;
                    }
                    let cost = row.iter().map(String::len).sum::<usize>() + row.len();
                    let n = copies
                        .min(4096 - rows.len())
                        .min(budget / row.len())
                        .min(bytes / cost);
                    limited |= n < copies;
                    bytes -= n * cost;
                    budget -= n * row.len();
                    width = width.max(row.len());
                    for _ in 0..n {
                        rows.push(csv::StringRecord::from(row.clone()));
                    }
                }
                b"table" => {
                    let headers = csv::StringRecord::from(
                        (1..=width)
                            .map(|n| format!("Column {n}"))
                            .collect::<Vec<_>>(),
                    );
                    field(
                        fields,
                        &format!("Sheet rows · {name}"),
                        &rows.len().to_string(),
                    );
                    tables.insert(
                        std::mem::take(&mut name),
                        grid::Table {
                            headers,
                            rows: std::mem::take(&mut rows),
                            keyed: false,
                        },
                    );
                }
                _ => (),
            },

            Event::Eof => {
                if limited {
                    field(
                        fields,
                        "ODS limit",
                        "Some repeated rows or cells were omitted",
                    );
                }
                return (!tables.is_empty()).then_some(tables);
            }
            _ => (),
        }
    }
    None
}
#[test]
fn ods_repetition_and_formulas() {
    let xml=br#"<table:table table:name="Data"><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"><text:p>ok&amp;&#33;</text:p></table:table-cell><table:table-cell table:formula="of:=1+2" office:value="3"/></table:table-row></table:table>"#;
    let mut fields = Fields::new();
    let sheets = spreadsheet(xml, &mut fields).unwrap();
    assert_eq!(sheets["Data"].rows.len(), 2);
    assert_eq!(&sheets["Data"].rows[0][1], "ok&!");
    assert_eq!(fields["Formula · Data · R1C3"], "of:=1+2");
}

// Stable slide IDs survive a reorder even when package member names change.
fn slide_order(xml: &[u8], rels: &[u8]) -> Option<Vec<(String, usize)>> {
    let mut paths = BTreeMap::new();
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, bytes) in [rels, xml].into_iter().enumerate() {
        let mut depth = 0usize;
        let mut reader = Reader::from_reader(bytes);
        for _ in 0..32768 {
            match next_event(&mut reader, &mut depth)? {
                Event::Start(e) | Event::Empty(e)
                    if index == 0 && e.local_name().as_ref() == b"Relationship" =>
                {
                    if attr(&e, b"TargetMode").is_some() {
                        continue;
                    }
                    let target = attr(&e, b"Target")?;
                    if let Some(number) = target
                        .trim_start_matches("/ppt/")
                        .strip_prefix("slides/slide")
                        .and_then(|v| v.strip_suffix(".xml"))
                        .and_then(|s| s.parse::<u32>().ok())
                    {
                        paths.insert(attr(&e, b"Id")?, number as usize);
                    }
                }
                Event::Start(e) | Event::Empty(e)
                    if index == 1 && e.local_name().as_ref() == b"sldId" =>
                {
                    let id = attr(&e, b"id")?.parse::<u32>().ok()?.to_string();
                    if !seen.insert(id.clone()) {
                        return None;
                    }
                    order.push((id, *paths.get(&attr(&e, b"r:id")?)?));
                    if order.len() == 16 {
                        break;
                    }
                }

                Event::Eof => break,
                _ => (),
            }
        }
    }
    (!order.is_empty()).then_some(order)
}

#[test]
fn presentation_order_and_paragraph_styles() {
    let xml =
        br#"<p:sldIdLst><p:sldId id="256" r:id="r2"/><p:sldId id="257" r:id="r1"/></p:sldIdLst>"#;
    let rels=br#"<Relationships><Relationship Id="r1" Target="slides/slide1.xml"/><Relationship Id="r2" Target="slides/slide2.xml"/></Relationships>"#;
    assert_eq!(
        slide_order(xml, rels).unwrap(),
        vec![("256".to_owned(), 2), ("257".to_owned(), 1)]
    );
    let mut fields = Fields::new();
    read_part(
        br#"<w:p><w:pStyle w:val="Title"/><w:t>A</w:t></w:p>"#,
        "Paragraph",
        &mut fields,
        &mut vec![],
    )
    .unwrap();
    assert_eq!(fields["Paragraph style · 00001"], "Title");
}

#[test]
fn rejects_open_deep_and_entity_documents() {
    let deep = format!("{}{}", "<a>".repeat(97), "</a>".repeat(97));
    for bad in [
        deep.as_bytes(),
        b"<w:p><w:t>text</w:t>",
        br#"<!DOCTYPE test [<!ENTITY x SYSTEM "file:///private">]><test>&x;</test>"#,
    ] {
        assert!(read_part(bad, "Paragraph", &mut Fields::new(), &mut vec![]).is_none());
        assert!(spreadsheet(bad, &mut Fields::new()).is_none());
    }
}
