//! Charge containers, scalars and expanded YAML aliases before retaining them.
//! Do not trust collection size hints from the deserializer.
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::fmt;

struct Node<'a> {
    remaining: &'a mut usize,
    depth: usize,
}

impl Node<'_> {
    fn child(&mut self) -> Node<'_> {
        Node {
            remaining: self.remaining,
            depth: self.depth + 1,
        }
    }
    fn charge<E: Error>(&mut self, bytes: usize) -> Result<(), E> {
        *self.remaining = self
            .remaining
            .checked_sub(bytes)
            .ok_or_else(|| E::custom("Preview tree too large"))?;
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for Node<'_> {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(mut self, d: D) -> Result<Value, D::Error> {
        if self.depth > 64 {
            return Err(D::Error::custom("Preview tree too deep"));
        }
        self.charge(128)?;
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Node<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a preview value")
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E: Error>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E: Error>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_str<E: Error>(mut self, v: &str) -> Result<Value, E> {
        self.charge(v.len())?;
        Ok(v.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<Value, A::Error> {
        let mut list = Vec::new();
        while let Some(value) = seq.next_element_seed(self.child())? {
            list.push(value)
        }
        Ok(Value::Array(list))
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<Value, A::Error> {
        let mut obj = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            self.charge(key.len())?;
            obj.insert(key, map.next_value_seed(self.child())?);
        }
        Ok(Value::Object(obj))
    }
}

const BUDGET: usize = 16 * 1024 * 1024;
pub(super) fn json(bytes: &[u8]) -> Option<Value> {
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let mut remaining = BUDGET;
    let value = Node {
        remaining: &mut remaining,
        depth: 0,
    }
    .deserialize(&mut d)
    .ok()?;
    d.end().ok()?;
    Some(value)
}
pub(super) fn yaml(text: &str) -> Result<Value, serde_saphyr::Error> {
    let mut remaining = BUDGET;
    let mut options = serde_saphyr::Options::default();
    let mut budget = serde_saphyr::Budget::default();
    budget.max_depth = 64;
    budget.max_aliases = 1024;
    budget.max_anchors = 1024;
    budget.max_recorded_anchor_bytes = BUDGET / 4;
    budget.max_total_scalar_bytes = BUDGET;
    budget.max_nodes = BUDGET / 128;
    budget.max_events = BUDGET / 32;
    options.budget = Some(budget);
    serde_saphyr::with_deserializer_from_str_with_options(text, options, |de| {
        Node {
            remaining: &mut remaining,
            depth: 0,
        }
        .deserialize(de)
    })
}

#[test]
fn tree_budget_applies_before_collapsing_duplicate_keys() {
    let dense = format!("{{{}\"a\":0}}", "\"a\":0,".repeat(BUDGET / 128));
    assert!(json(dense.as_bytes()).is_none());
    assert!(json(b"true false").is_none());
    assert!(json(format!("{}0{}", "[".repeat(65), "]".repeat(65)).as_bytes()).is_none());
    assert_eq!(
        json(br#"{"a":[true,-1,null,1.5,"x"]}"#),
        Some(serde_json::json!({"a":[true,-1,null,1.5,"x"]}))
    );
    let aliases = format!(
        "x: &x {}\ny: [{}null]",
        "a".repeat(65536),
        "*x,".repeat(260)
    );
    assert!(yaml(&aliases).is_err());
    assert_eq!(yaml("x: &x abc\ny: *x").unwrap()["y"], "abc");
}

#[test]
fn yaml_does_not_resolve_local_resources() {
    let result = yaml("value: !include absent.yml");
    if let Ok(value) = result {
        assert_eq!(value["value"], "absent.yml");
    }
    assert!(yaml("value: [unterminated").is_err());
    let aliases = format!("first: &a 1\nitems:\n{}", "  - *a\n".repeat(1025));
    assert!(yaml(&aliases).is_err());
}
