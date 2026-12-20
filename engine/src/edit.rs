use super::{Engine, Key, Receipt};
use serde_json::Value;
use std::fmt::Write;

pub(super) fn hex(key: &Key) -> String {
    let mut result = String::with_capacity(64);
    for byte in key {
        write!(result, "{byte:02x}").unwrap();
    }
    result
}

impl Engine {
    /// Compare only the definitions the editor read. Edits to disjoint
    /// branches can land without resending the complete program.
    pub fn patch(&mut self, edit: &Value) -> Result<Receipt, String> {
        let c = self.current()?;
        let expected = edit
            .get("expect")
            .and_then(Value::as_object)
            .ok_or("expected a map of addresses")?;
        let changes = edit
            .get("nodes")
            .and_then(Value::as_object)
            .ok_or("expected a map of nodes")?;
        if edit.as_object().unwrap().len() != 2 || changes.is_empty() {
            return Err("patch needs only expect and nonempty nodes".into());
        }
        check_addresses(&c.plan, expected)?;
        let mut program = serde_json::to_value(&c.program).map_err(|e| e.to_string())?;
        apply(program["nodes"].as_object_mut().unwrap(), changes, expected)?;
        self.load_str(&program.to_string())
    }

    /// A portable branch point. Only the state initializers change; external
    /// time and input values remain explicit responsibilities of the caller.
    pub fn checkpoint(&self) -> Result<String, String> {
        let mut program =
            serde_json::to_value(&self.current()?.program).map_err(|e| e.to_string())?;
        for node in program["nodes"].as_object_mut().unwrap().values_mut() {
            if node["op"] == "state" {
                let value = self.state[node["name"].as_str().unwrap()];
                node["value"] = Value::from(value);
            }
        }
        let source = program.to_string();
        if source.len() > 1024 * 1024 {
            return Err("checkpoint exceeds 1 MiB".into());
        }
        Ok(source)
    }
}

type Map = serde_json::Map<String, Value>;
fn apply(nodes: &mut Map, changes: &Map, expected: &Map) -> Result<(), String> {
    for (name, value) in changes {
        if !expected.contains_key(name) {
            return Err(format!("missing expected address for {name}"));
        }
        if value.is_null() {
            nodes.remove(name);
        } else {
            nodes.insert(name.clone(), value.clone());
        }
    }
    Ok(())
}

fn check_addresses(
    plan: &super::plan::Plan,
    expected: &serde_json::Map<String, Value>,
) -> Result<(), String> {
    for (name, prior) in expected {
        let current = plan.keys.get(name).map(hex);
        if *prior != serde_json::json!(current) {
            return Err(format!("conflict at {name}"));
        }
    }
    Ok(())
}
