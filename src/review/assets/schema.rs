//! Static declarations only. Never resolve remote schemas or run package tooling.
use super::*;
use formats::field;
use serde_json::Value;
pub(super) fn declarations(text: &str, ext: &str, fields: &mut Fields) {
    let mut group = String::new();
    for line in text.lines().take(50000) {
        if fields.len() >= 4000 {
            break;
        }
        if line.len() > 2048 {
            continue;
        }
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        match ext {
            "graphql" | "graphqls" | "gql" => {
                let mut parts = line.split_whitespace();
                match parts.next() {
                    Some("type" | "interface" | "input" | "enum" | "union" | "scalar") => {
                        if let Some(name) = parts.next() {
                            group = name.trim_end_matches('{').to_owned();
                            field(fields, &format!("Type · {group}"), line)
                        }
                    }
                    Some("}") => group.clear(),
                    Some(_) if !group.is_empty() => {
                        let key = line.split(['(', ':', ' ']).next().unwrap_or("");
                        field(fields, &format!("Field · {group}.{key}"), line)
                    }
                    _ => {}
                }
            }
            "txt" => {
                if line.starts_with(['-', '#']) || line.contains("://") {
                    continue;
                }
                let key = line
                    .split(['=', '<', '>', '~', '!', '[', ';', ' '])
                    .next()
                    .unwrap_or("");
                if !key.is_empty() {
                    field(
                        fields,
                        &format!("Dependency · {key}"),
                        line[key.len()..].trim(),
                    )
                }
            }
            "mod" => {
                if line == "require (" {
                    group = "require".into();
                    continue;
                }
                if line == ")" {
                    group.clear();
                    continue;
                }
                if let Some(spec) = line
                    .strip_prefix("require ")
                    .or_else(|| (!group.is_empty()).then_some(line))
                {
                    let mut words = spec.split_whitespace();
                    if let (Some(name), Some(version)) = (words.next(), words.next()) {
                        field(fields, &format!("Dependency · {name}"), version)
                    }
                }
            }
            "lock" => {
                if let Some(header) = line.strip_suffix(':') {
                    group = header.trim_matches('"').to_owned()
                }
                if let Some(v) = line
                    .strip_prefix("version ")
                    .or_else(|| line.strip_prefix("version: "))
                {
                    field(
                        fields,
                        &format!("Dependency · {group}"),
                        v.trim_matches('"'),
                    )
                }
            }
            _ => {}
        }
    }
}
fn entries(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
    v.as_object()
        .into_iter()
        .flat_map(|o| o.iter())
        .filter(|(k, _)| k.len() <= 150)
        .take(2048)
}
pub(super) fn json(doc: &Value, fields: &mut Fields) {
    for key in [
        "require",
        "require-dev",
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
        "packages",
    ] {
        for (name, v) in entries(&doc[key]) {
            if name.is_empty() {
                continue;
            }
            let version = v
                .as_str()
                .or_else(|| v["version"].as_str())
                .unwrap_or("Unspecified");
            field(fields, &format!("Dependency · {key}/{name}"), version);
            if let Some(license) = v["license"].as_str() {
                field(fields, &format!("License · {name}"), license)
            }
        }
    }
    for (key, v) in entries(&doc["packages"]) {
        for (dep, version) in entries(&v["dependencies"]) {
            if fields.len() >= 4000 {
                break;
            }
            if let Some(version) = version.as_str() {
                field(fields, &format!("Requires · {key} → {dep}"), version)
            }
        }
        if let Some((name, version)) = key.trim_start_matches('/').rsplit_once('@') {
            if !name.is_empty() && version.starts_with(|c: char| c.is_ascii_digit()) {
                field(fields, &format!("Dependency · {name}"), version);
            }
        }
    }
    if doc.get("asyncapi").is_some() {
        for (name, channel) in entries(&doc["channels"]) {
            field(
                fields,
                &format!("Channel · {name}"),
                channel["address"].as_str().unwrap_or(name),
            );
            for action in ["subscribe", "publish"] {
                if let Some(op) = channel.get(action) {
                    field(
                        fields,
                        &format!("Endpoint · {action} {name}"),
                        op["operationId"].as_str().unwrap_or("Declared"),
                    );
                }
            }
        }
        for (name, op) in entries(&doc["operations"]) {
            field(
                fields,
                &format!("Endpoint · {name}"),
                &format!(
                    "{} {}",
                    op["action"].as_str().unwrap_or(""),
                    op["channel"]["$ref"].as_str().unwrap_or("")
                ),
            );
        }
    }
    if doc.get("openapi").is_some() || doc.get("swagger").is_some() {
        for (route, item) in entries(&doc["paths"]) {
            for (verb, op) in entries(item) {
                if !matches!(
                    verb.as_str(),
                    "get" | "put" | "post" | "delete" | "options" | "patch" | "head" | "trace"
                ) {
                    continue;
                }
                let id = format!("{} {route}", verb.to_ascii_uppercase());
                field(
                    fields,
                    &format!("Endpoint · {id}"),
                    op["summary"]
                        .as_str()
                        .or_else(|| op["operationId"].as_str())
                        .unwrap_or("Declared"),
                );
                for p in op["parameters"].as_array().into_iter().flatten().take(128) {
                    let name = p["name"]
                        .as_str()
                        .or_else(|| p["$ref"].as_str())
                        .unwrap_or("?");
                    field(
                        fields,
                        &format!("Parameter · {id} · {name}"),
                        &p.to_string(),
                    );
                }
                for (status, response) in entries(&op["responses"]) {
                    field(
                        fields,
                        &format!("Response · {id} · {status}"),
                        &response.to_string(),
                    )
                }
            }
        }
        for security in [
            &doc["components"]["securitySchemes"],
            &doc["securityDefinitions"],
        ] {
            for (name, definition) in entries(security) {
                field(
                    fields,
                    &format!("Authentication · {name}"),
                    &definition.to_string(),
                )
            }
        }
    }
    for (name, schema) in entries(&doc["components"]["schemas"])
        .chain(entries(&doc["definitions"]))
        .chain(entries(&doc["$defs"]))
    {
        describe(name, schema, fields)
    }
    if doc.get("properties").is_some() {
        describe("Root", doc, fields)
    }
    if doc["type"] == "record" {
        for item in doc["fields"].as_array().into_iter().flatten().take(2048) {
            if let Some(name) = item["name"].as_str() {
                field(
                    fields,
                    &format!("Field · {name}"),
                    &item["type"].to_string(),
                )
            }
        }
    }
}
fn describe(name: &str, v: &Value, fields: &mut Fields) {
    let required = v["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    for (key, prop) in entries(&v["properties"]) {
        let kind = if required.contains(key.as_str()) {
            "Required"
        } else {
            "Optional"
        };
        field(
            fields,
            &format!("Field · {name}.{key}"),
            &format!("{kind} · {prop}"),
        );
    }
}
fn version(text: &str) -> Option<[u64; 3]> {
    let mut out = [0; 3];
    let mut iter = text
        .trim()
        .trim_matches('"')
        .trim_start_matches('v')
        .split('.');
    for v in &mut out {
        *v = iter.next()?.parse().ok()?
    }
    iter.next().is_none().then_some(out)
}
pub(super) fn compare(sides: &mut [Asset; 2]) {
    let [a, b] = sides;
    let mut changes = Vec::new();
    for (key, old) in &a.fields {
        let new = b.fields.get(key);
        if new == Some(old) {
            continue;
        }
        if let Some(name) = key.strip_prefix("Dependency · ") {
            let change = match new {
                None => "Removed",
                Some(v) => match (version(old), version(v)) {
                    (Some(x), Some(y)) if y > x => "Upgrade",
                    (Some(x), Some(y)) if y < x => "Downgrade",
                    _ => "Changed requirement",
                },
            };
            changes.push((format!("Version change · {name}"), change))
        } else if key.contains(" · #")
            && key
                .rsplit_once(" · #")
                .is_some_and(|(_, id)| id.parse::<i64>().is_ok())
        {
            changes.push((
                format!("Review · {key}"),
                if new.is_none() {
                    "Removed field number"
                } else {
                    "Check field number reuse or type change"
                },
            ))
        } else if ["Endpoint · ", "Field · ", "Parameter · ", "Response · "]
            .iter()
            .any(|prefix| key.starts_with(prefix))
        {
            changes.push((
                format!("Review · {key}"),
                if new.is_none() {
                    "Removed declaration"
                } else {
                    "Changed declaration"
                },
            ))
        }
    }
    for (key, value) in &b.fields {
        if !a.fields.contains_key(key) {
            if let Some(name) = key.strip_prefix("Dependency · ") {
                changes.push((format!("Version change · {name}"), "Added"));
            }
        }
        if !a.fields.contains_key(key)
            && key.starts_with("Field · ")
            && value.starts_with("Required")
        {
            changes.push((format!("Review · {key}"), "New required field"))
        }
    }
    for (key, value) in changes {
        field(&mut b.fields, &key, value)
    }
}
#[test]
fn compare_contracts() {
    let mut sides = [Asset::default(), Asset::default()];
    json(
        &serde_json::json!({"openapi":"3.0","paths":{"/a":{"get":{"responses":{"200":{}}}}},"dependencies":{"x":"1.0.0"}}),
        &mut sides[0].fields,
    );
    json(
        &serde_json::json!({"dependencies":{"x":"2.0.0"},"required":["y"],"properties":{"y":{"type":"number"}}}),
        &mut sides[1].fields,
    );
    compare(&mut sides);
    assert_eq!(
        sides[1].fields["Version change · dependencies/x"],
        "Upgrade"
    );
    assert!(sides[1].fields.contains_key("Review · Endpoint · GET /a"));
    assert!(sides[1].fields.contains_key("Review · Field · Root.y"));
}

// A display-only subset of CREATE TABLE. Never submit text to a database.
pub(super) fn table_definition(stmt: &str, fields: &mut Fields, graph: &mut diagram::Graph) {
    if stmt.len() > 65536 {
        return;
    }
    let Some((head, body)) = stmt.split_once('(') else {
        return;
    };
    let Some((body, _)) = body.rsplit_once(')') else {
        return;
    };
    let head = head.split_whitespace().collect::<Vec<_>>();
    let upper = head
        .iter()
        .map(|w| w.to_ascii_uppercase())
        .collect::<Vec<_>>();
    if !matches!(upper.as_slice(),[a,b,_] if a=="CREATE"&&b=="TABLE")
        && !matches!(upper.as_slice(),[a,b,c,d,e,_] if a=="CREATE"&&b=="TABLE"&&c=="IF"&&d=="NOT"&&e=="EXISTS")
    {
        return;
    }
    let clean = |s: &str| s.trim_matches(['"', '[', ']', '\x60']).to_owned();
    let table = clean(head.last().unwrap());
    if table.len() > 128 {
        return;
    }
    graph.add(&table, &table);
    field(fields, &format!("Table · {table}"), "Declared");
    let mut depth = 0usize;
    let mut quote = None;
    let parts = body.split(|c: char| {
        if let Some(q) = quote {
            if c == q {
                quote = None
            }
        } else {
            match c {
                '\'' | '"' | '\x60' => quote = Some(c),
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => return true,
                _ => (),
            }
        }
        false
    });
    for part in parts.take(256) {
        let mut words = part.split_whitespace();
        let Some(first) = words.next() else { continue };
        let constraint = matches!(
            first.to_ascii_uppercase().as_str(),
            "CONSTRAINT" | "FOREIGN" | "UNIQUE" | "PRIMARY" | "CHECK"
        );
        let key = if constraint {
            part.split_whitespace()
                .take(3)
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            clean(first)
        };
        let category = if constraint { "Constraint" } else { "Column" };
        field(fields, &format!("{category} · {table}.{key}"), part.trim());
        if let Some(name) = words
            .skip_while(|w| !w.eq_ignore_ascii_case("references"))
            .nth(1)
        {
            let target = clean(name.split('(').next().unwrap_or(""));
            if !target.is_empty() {
                field(fields, &format!("References · {table}.{key}"), &target);
                graph.add(&target, &target);
                graph.connect(&table, &target);
            }
        }
    }
}
pub(super) fn sql(text: &str, fields: &mut Fields) -> Option<plot::Plot> {
    let mut graph = diagram::Graph::default();
    for stmt in text.split(';').take(2048) {
        if fields.len() >= 4000 {
            break;
        }
        if stmt.len() > 65536 {
            continue;
        }
        let stmt = stmt
            .lines()
            .skip_while(|line| line.trim().is_empty() || line.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        table_definition(&stmt, fields, &mut graph);
        let mut words = stmt.split_whitespace();
        if words
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("create"))
        {
            let mut kind = words.next()?;
            if kind.eq_ignore_ascii_case("unique") {
                kind = words.next()?;
            }
            if kind.eq_ignore_ascii_case("index") {
                if let Some(name) = words.next() {
                    field(fields, &format!("Index · {name}"), &stmt)
                }
            }
        }
    }
    diagram::finish(graph, fields)
}
#[test]
fn static_schema_relationships() {
    let mut f = Fields::new();
    sql("-- example\ncreate table t (id INTEGER primary key, p int REFERENCES parent(id), price numeric(6,2), note text default 'a,b');create unique index ix on t(id); drop table t;",&mut f);
    assert_eq!(f["References · t.p"], "parent");
    assert_eq!(f["Column · t.price"], "price numeric(6,2)");
    assert!(f.contains_key("Index · ix"));
    assert_eq!(f.keys().filter(|s| s.starts_with("Column · ")).count(), 4);
}
#[test]
fn nested_messages_keep_outer_scope() {
    let mut pair = [Asset::default(), Asset::default()];
    for (i, kind) in ["string", "int32"].into_iter().enumerate() {
        super::text::developer(
            &format!(
                "message A {{\n message B {{\n {kind} name = 2;\n }}\n optional B child = 1;\n}}"
            ),
            "proto",
            &mut pair[i].fields,
        );
    }
    compare(&mut pair);
    assert_eq!(pair[1].fields["A · #1"], "optional B child");
    assert!(pair[1].fields.contains_key("Review · A.B · #2"));
}

#[test]
fn asynchronous_channels_and_composer() {
    let mut f = Fields::new();
    json(
        &serde_json::json!({"asyncapi":"2.6.0","channels":{"news":{"subscribe":{"operationId":"read"}}},"require":{"vendor/lib":"^2.0"}}),
        &mut f,
    );
    assert_eq!(f["Endpoint · subscribe news"], "read");
    assert_eq!(f["Dependency · require/vendor/lib"], "^2.0");
}
