use super::*;
use formats::field;
#[derive(Default)]
struct Catalog {
    total: usize,
    empty: usize,
    seen: BTreeSet<String>,
}
fn tokens(s: &str) -> Vec<&str> {
    let mut result = vec![];
    let mut rest = s;
    while let Some(i) = rest.find(['{', '%']) {
        rest = &rest[i..];
        if rest.starts_with("%%") {
            rest = &rest[2..];
            continue;
        }
        let end = if rest.starts_with('{') {
            rest.find('}')
        } else {
            rest[1..]
                .find(|c: char| c.is_ascii_alphabetic())
                .map(|p| p + 1)
        };
        let Some(end) = end else { break };
        if end <= 64 {
            result.push(&rest[..=end])
        }
        rest = &rest[end + 1..];
    }
    result.sort_unstable();
    result
}
impl Catalog {
    fn push(&mut self, fields: &mut Fields, key: &str, value: &str) {
        self.entry(fields, key, value, Some(key));
    }
    fn entry(&mut self, fields: &mut Fields, key: &str, value: &str, source: Option<&str>) {
        if key.is_empty() || key.len() > 512 || self.total >= 2000 {
            return;
        }
        self.total += 1;
        if !self.seen.insert(key.to_owned()) {
            field(
                fields,
                &format!("Duplicate · {key}"),
                "Repeated translation key",
            )
        }
        if value.is_empty() {
            self.empty += 1;
            field(fields, &format!("Missing · {key}"), "Empty translation")
        }
        if source == Some(value) && !value.is_empty() {
            field(
                fields,
                &format!("Untranslated · {key}"),
                "Target matches source",
            )
        }
        if source.is_some_and(|s| tokens(s) != tokens(value)) {
            field(
                fields,
                &format!("Tokens · {key}"),
                "Check source and translation placeholders",
            )
        }
        field(fields, &format!("Translation · {key}"), value);
    }
    fn finish(self, fields: &mut Fields) {
        if self.total > 0 {
            field(
                fields,
                "Nonempty translations",
                &format!(
                    "{} / {} ({}%)",
                    self.total - self.empty,
                    self.total,
                    100 * (self.total - self.empty) / self.total
                ),
            )
        }
    }
}
pub(super) fn po(text: &str, fields: &mut Fields) {
    let mut catalog = Catalog::default();
    let (mut source, mut value, mut reading) = (String::new(), String::new(), false);
    let mut context = String::new();
    let mut id = String::new();
    for line in text.lines().chain([""]) {
        if catalog.total >= 2000 || source.len() + context.len() + value.len() > 8192 {
            field(fields, "Catalog", "Translation or string limit reached");
            return;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with("msgid ") || line.starts_with("msgstr") {
            if reading {
                catalog.push(fields, &id, &value);
                value.clear();
                reading = false
            }
            if line.is_empty() {
                source.clear();
                context.clear();
                continue;
            }
        }
        let Some((prefix, quoted)) = line.split_once('"') else {
            continue;
        };
        if prefix.starts_with('#') {
            continue;
        }
        let Ok(s) = serde_json::from_str::<String>(&format!("\"{quoted}")) else {
            continue;
        };
        match prefix.trim() {
            "msgctxt" => context = s,
            "msgid" => source = s,
            "msgid_plural" => {
                source.push_str(" / ");
                source.push_str(&s)
            }
            p if p.starts_with("msgstr") => {
                reading = true;
                id = if context.is_empty() {
                    source.clone()
                } else {
                    format!("{context} · {source}")
                };
                if let Some(index) = p.strip_prefix("msgstr[") {
                    id.push('[');
                    id.push_str(index)
                }
                value = s
            }
            "" if reading => value.push_str(&s),
            "" => source.push_str(&s),
            _ => {}
        }
    }
    catalog.finish(fields)
}
pub(super) fn mo(data: &[u8], fields: &mut Fields) -> Option<()> {
    let big = match data.get(..4)? {
        [0x95, 0x04, 0x12, 0xde] => true,
        [0xde, 0x12, 0x04, 0x95] => false,
        _ => return None,
    };
    let word = |i: usize| {
        let b = data.get(i..i.checked_add(4)?)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        } as usize)
    };
    let mut catalog = Catalog::default();
    for i in 0..word(8)?.min(2000) {
        let item = |base: usize| {
            let p = word(base)?.checked_add(i * 8)?;
            let len = word(p)?.min(8192);
            let start = word(p.checked_add(4)?)?;
            std::str::from_utf8(data.get(start..start.checked_add(len)?)?).ok()
        };
        catalog.push(fields, item(12)?, item(16)?);
    }
    catalog.finish(fields);
    Some(())
}
#[test]
fn gettext_comparison() {
    let mut fields = Fields::new();
    po(
        "msgid \"Hello %s\"\nmsgstr \"Bon\"\n\"jour\"\n\nmsgid \"Bye\"\nmsgstr \"\"",
        &mut fields,
    );
    assert_eq!(fields["Translation · Hello %s"], "Bonjour");
    assert!(fields.contains_key("Tokens · Hello %s"));
    assert_eq!(fields["Nonempty translations"], "1 / 2 (50%)");
    assert!(mo(&[0; 24], &mut fields).is_none());
}

pub(super) fn apple(text: &str, fields: &mut Fields) {
    let mut catalog = Catalog::default();
    for line in text.lines().take(16000) {
        let line = line.trim();
        if !line.starts_with('"') || line.len() > 8192 {
            continue;
        }
        let Some((k, v)) = line.trim_end_matches(';').split_once('=') else {
            continue;
        };
        if let (Ok(key), Ok(value)) = (
            serde_json::from_str::<String>(k.trim()),
            serde_json::from_str::<String>(v.trim()),
        ) {
            catalog.entry(fields, &key, &value, None);
        }
    }
    catalog.finish(fields);
}
pub(super) fn json(doc: &serde_json::Value, fields: &mut Fields) {
    let mut catalog = Catalog::default();
    if let Some(lang) = doc["@@locale"].as_str() {
        field(fields, "Locale", lang);
    }
    let mut stack = vec![(String::new(), doc)];
    let mut budget = 4096;
    while let Some((prefix, value)) = stack.pop() {
        if let Some(text) = value.as_str() {
            catalog.entry(fields, &prefix, text, None);
        } else if let Some(obj) = value.as_object() {
            for (name, item) in obj {
                if budget == 0 {
                    break;
                }
                if name.starts_with('@') || prefix.len() + name.len() > 180 {
                    continue;
                }
                budget -= 1;
                stack.push((
                    format!("{prefix}/{}", name.replace('~', "~0").replace('/', "~1")),
                    item,
                ));
            }
        }
    }
    catalog.finish(fields);
}

pub(super) fn xml(text: &str, fields: &mut Fields) -> Option<()> {
    use quick_xml::{events::Event, Reader};
    let mut reader = Reader::from_str(text);
    let mut catalog = Catalog::default();
    let mut key = String::new();
    let mut plural = String::new();
    let mut source = String::new();
    let mut target = String::new();
    let mut capture = 0;
    let mut depth = 0usize;
    let mut unit = false;
    for _ in 0..50000 {
        let event = reader.read_event().ok()?;
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                let attr = |name: &[u8]| {
                    tag.attributes()
                        .take(32)
                        .flatten()
                        .find(|a| a.key.as_ref() == name)
                        .and_then(|a| {
                            a.decoded_and_normalized_value(
                                quick_xml::XmlVersion::Implicit1_0,
                                reader.decoder(),
                            )
                            .ok()
                            .map(|v| v.chars().take(180).collect::<String>())
                        })
                        .unwrap_or_default()
                };
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                    if depth > 64 {
                        return None;
                    }
                }
                match tag.local_name().as_ref() {
                    b"plurals" => plural = attr(b"name"),
                    b"unit" | b"trans-unit" | b"data" | b"string" | b"item" => {
                        let name = tag.local_name();
                        let kind = name.as_ref();
                        if kind == b"item" && plural.is_empty() {
                            continue;
                        }
                        key = match kind {
                            b"item" => format!("{}[{}]", plural, attr(b"quantity")),
                            b"unit" | b"trans-unit" => attr(b"id"),
                            _ => attr(b"name"),
                        };
                        unit = matches!(kind, b"unit" | b"trans-unit");
                        source.clear();
                        target.clear();
                        capture = if matches!(kind, b"string" | b"item") {
                            2
                        } else {
                            0
                        };
                        if matches!(event, Event::Empty(_)) {
                            catalog.entry(fields, &key, "", None);
                            key.clear();
                            capture = 0;
                        }
                    }
                    b"source" => capture = 1,
                    b"target" | b"value" => capture = 2,
                    _ => (),
                }
            }
            Event::Text(ref t) if capture != 0 => {
                let dest = if capture == 1 {
                    &mut source
                } else {
                    &mut target
                };
                if dest.len() < 4096 {
                    dest.extend(t.decode().ok()?.chars().take(1024));
                }
            }
            Event::GeneralRef(ref r) if capture != 0 => {
                let dest = if capture == 1 {
                    &mut source
                } else {
                    &mut target
                };
                if dest.len() < 4096 {
                    dest.push(match &r[..] {
                        b"amp" => '&',
                        b"lt" => '<',
                        b"gt" => '>',
                        b"quot" => '"',
                        b"apos" => '\'',
                        _ => '�',
                    });
                }
            }
            Event::End(e) => {
                depth = depth.checked_sub(1)?;
                match e.local_name().as_ref() {
                    b"source" | b"target" | b"value" => capture = 0,
                    b"plurals" => plural.clear(),
                    b"unit" | b"trans-unit" | b"data" | b"string" | b"item" => {
                        if unit && !key.is_empty() {
                            field(fields, &format!("Source · {key}"), &source);
                        }
                        catalog.entry(
                            fields,
                            &key,
                            &target,
                            if unit { Some(&source) } else { None },
                        );
                        key.clear();
                        capture = 0;
                    }
                    _ => (),
                }
            }
            Event::DocType(_) => return None,
            Event::Eof if depth == 0 => {
                catalog.finish(fields);
                return Some(());
            }
            Event::Eof => return None,
            _ => (),
        }
    }
    None
}
#[test]
fn localized_keys() {
    let mut f = Fields::new();
    xml(r#"<resources><string name="ok">Go &amp; run</string><plurals name="coin"><item quantity="one">1 coin</item></plurals></resources>"#,&mut f).unwrap();
    assert_eq!(f["Translation · ok"], "Go & run");
    assert_eq!(f["Translation · coin[one]"], "1 coin");
    xml(
        r#"<trans-unit id="hello"><source>Hi {name}</source><target>Hi</target></trans-unit>"#,
        &mut f,
    )
    .unwrap();
    assert!(f.contains_key("Tokens · hello"));
    xml(r#"<data name="sample"><value>text</value></data>"#, &mut f).unwrap();
    assert_eq!(f["Translation · sample"], "text");
    apple(r#""open" = "Aç";"#, &mut f);
    assert_eq!(f["Translation · open"], "Aç");
    json(
        &serde_json::json!({"@@locale":"tr","menu":{"file":"Dosya"}}),
        &mut f,
    );
    assert_eq!(f["Translation · /menu/file"], "Dosya");
    assert!(xml("<!DOCTYPE root><root/>", &mut f).is_none());
}

pub(super) fn xcstrings(doc: &serde_json::Value, fields: &mut Fields) -> Option<()> {
    let mut catalog = Catalog::default();
    field(fields, "Source language", doc["sourceLanguage"].as_str()?);
    for (key, entry) in doc["strings"].as_object()?.iter().take(2000) {
        if key.len() > 180 {
            continue;
        }
        for (lang, record) in entry["localizations"]
            .as_object()
            .into_iter()
            .flatten()
            .take(64)
        {
            if lang.is_empty()
                || lang.len() > 24
                || !lang
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                continue;
            }
            if let Some(value) = record["stringUnit"]["value"].as_str() {
                field(fields, &format!("Language · {lang}"), lang);
                catalog.entry(fields, &format!("{lang}/{key}"), value, Some(key));
            }
            if fields.len() >= 4000 {
                break;
            }
        }
    }
    catalog.finish(fields);
    Some(())
}

#[test]
fn language_qualified_catalog() {
    let doc = serde_json::json!({"sourceLanguage":"en","strings":{"Hello":{"localizations":{"es":{"stringUnit":{"value":"Hola"}},"tr":{"stringUnit":{"value":"Merhaba"}}}}}});
    let mut f = Fields::new();
    xcstrings(&doc, &mut f).unwrap();
    assert_eq!(f["Translation · es/Hello"], "Hola");
    assert_eq!(f["Translation · tr/Hello"], "Merhaba");
}
