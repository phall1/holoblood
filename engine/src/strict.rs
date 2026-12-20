//! Reject ambiguous object keys before any JSON map can discard a definition.
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use std::{collections::BTreeSet, fmt};

struct Check;

impl<'de> Deserialize<'de> for Check {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Check)
    }
}

impl<'de> Visitor<'de> for Check {
    type Value = Check;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unambiguous JSON")
    }
    fn visit_str<E>(self, _: &str) -> Result<Check, E> {
        Ok(Check)
    }
    fn visit_unit<E>(self) -> Result<Check, E> {
        Ok(Check)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Check, E> {
        Ok(Check)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Check, E> {
        Ok(Check)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Check, E> {
        Ok(Check)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Check, E> {
        Ok(Check)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Check, A::Error> {
        while seq.next_element::<Check>()?.is_some() {}
        Ok(Check)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Check, A::Error> {
        let mut keys = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !keys.insert(key) {
                return Err(de::Error::custom("duplicate JSON key"));
            }
            map.next_value::<Check>()?;
        }
        Ok(Check)
    }
}

pub fn parse_unique<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> serde_json::Result<T> {
    serde_json::from_slice::<Check>(bytes)?;
    serde_json::from_slice(bytes)
}

pub(super) fn program(source: &str) -> Result<super::Program, String> {
    use serde_json::Value;
    const LIMIT: usize = 1024 * 1024;
    if source.len() > LIMIT {
        return Err("program exceeds 1 MiB".into());
    }
    // Serde's derived struct deserializers also accept positional arrays.
    // Require named JSON fields so declaration order never becomes part of v1.
    let raw: Value = parse_unique(source.as_bytes()).map_err(|e| e.to_string())?;
    let nodes = raw
        .get("nodes")
        .and_then(Value::as_object)
        .ok_or("expected program with a nodes object")?;
    for (id, node) in nodes {
        if !node.is_object() {
            return Err(format!("{id}: expected a node object"));
        }
    }
    let program = serde_json::from_value(raw).map_err(|e| e.to_string())?;
    if serde_json::to_vec(&program)
        .map_err(|e| e.to_string())?
        .len()
        > LIMIT
    {
        return Err("canonical program exceeds 1 MiB".into());
    }
    Ok(program)
}
