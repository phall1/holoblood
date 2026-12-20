use crate::{Node, Program, math};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub type Key = [u8; 32];

#[derive(Default)]
pub struct Plan {
    pub keys: BTreeMap<String, Key>,
    pub order: Vec<String>,
    pub inputs: BTreeSet<String>,
    pub state: BTreeSet<String>,
    pub clock: bool,
}

fn identifier(s: &str) -> Result<(), String> {
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return Err("names must be 1–128 bytes without control characters".into());
    }
    Ok(())
}

fn check_node(n: &Node) -> Result<(), String> {
    let arity = match n.op.as_str() {
        "const" | "time" | "input" | "state" | "data" => 0,
        op => math::arity(op).ok_or_else(|| format!("unknown operation {op}"))?,
    };
    if n.args.len() != arity {
        return Err(format!("{} expects {arity} arguments", n.op));
    }
    if n.value.is_some() != matches!(n.op.as_str(), "const" | "state") {
        return Err("only const and state require value".into());
    }
    if n.name.is_some() != matches!(n.op.as_str(), "input" | "state") {
        return Err("only input and state require name".into());
    }
    if let Some(name) = &n.name {
        identifier(name)?;
    }
    Ok(())
}

// An address describes a computation, not its current result. Runtime inputs
// are checked independently. Node aliases and serialization order are immaterial.
fn address(n: &Node, size: usize, keys: &BTreeMap<String, Key>) -> Key {
    let mut hash = Sha256::new();
    hash.update(b"holorune/1\0");
    hash.update(n.op.as_bytes());
    hash.update([0]);
    if let Some(value) = n.value {
        hash.update(value.to_bits().to_le_bytes());
    }
    if let Some(name) = &n.name {
        hash.update(name.as_bytes());
    }
    if let Some(data) = &n.values {
        for value in data {
            hash.update(value.to_bits().to_le_bytes());
        }
    }
    if matches!(n.op.as_str(), "u" | "index") {
        hash.update((size as u64).to_le_bytes());
    }
    for dep in &n.args {
        hash.update(keys[dep]);
    }
    hash.finalize().into()
}

impl Plan {
    fn check_header(p: &Program) -> Result<(), String> {
        if p.version != 1 || !(1..=1_048_576).contains(&p.size) {
            return Err("expected version 1 and size 1..1048576".into());
        }
        if !(1..=512).contains(&p.nodes.len()) || !(1..=32).contains(&p.outputs.len()) {
            return Err("expected 1..512 nodes and 1..32 outputs".into());
        }
        Ok(())
    }

    pub fn compile(p: &Program) -> Result<Self, String> {
        Self::check_header(p)?;
        let mut plan = Self::default();
        for (id, n) in &p.nodes {
            identifier(id)?;
            check_node(n).map_err(|e| format!("{id}: {e}"))?;
            if n.values.as_ref().map(Vec::len) != (n.op == "data").then_some(p.size) {
                return Err(format!(
                    "{id}: only data nodes take values, exactly {} required",
                    p.size
                ));
            }
            plan.register(n)?;
        }
        plan.validate_roots(p)?;
        plan.sort(p)?;
        plan.check_size(p)?;
        Ok(plan)
    }

    fn register(&mut self, n: &Node) -> Result<(), String> {
        match n.op.as_str() {
            "input" => {
                self.inputs.insert(n.name.clone().unwrap());
            }
            "time" => self.clock = true,
            "state" if !self.state.insert(n.name.clone().unwrap()) => {
                return Err("duplicate state slot".into());
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_roots(&self, p: &Program) -> Result<(), String> {
        if self.state.iter().ne(p.next.keys()) {
            return Err("each state slot needs exactly one next binding".into());
        }
        for (name, id) in p.outputs.iter().chain(&p.next) {
            identifier(name)?;
            if !p.nodes.contains_key(id) {
                return Err(format!("{name}: missing node {id}"));
            }
        }
        Ok(())
    }

    // Iterative so even an adversarial dependency chain fits a Wasm stack.
    fn sort(&mut self, p: &Program) -> Result<(), String> {
        while self.order.len() < p.nodes.len() {
            let start = self.order.len();
            for (id, n) in &p.nodes {
                if self.keys.contains_key(id) {
                    continue;
                }
                if let Some(dep) = n.args.iter().find(|a| !p.nodes.contains_key(*a)) {
                    return Err(format!("{id}: missing dependency {dep}"));
                }
                if n.args.iter().all(|a| self.keys.contains_key(a)) {
                    self.keys.insert(id.clone(), address(n, p.size, &self.keys));
                    self.order.push(id.clone());
                }
            }
            if start == self.order.len() {
                return Err("cycle: use state and next for explicit feedback".into());
            }
        }
        Ok(())
    }

    fn check_size(&self, p: &Program) -> Result<(), String> {
        let mut vectors = BTreeSet::new();
        for id in &self.order {
            let n = &p.nodes[id];
            if matches!(n.op.as_str(), "index" | "u" | "data")
                || n.args.iter().any(|a| vectors.contains(a))
            {
                vectors.insert(id.clone());
            }
        }
        if p.next.values().any(|id| vectors.contains(id)) {
            return Err("state must be scalar".into());
        }
        let count = vectors.len()
            + p.outputs
                .values()
                .filter(|id| vectors.contains(*id))
                .count();
        if count * p.size > 8_388_608 {
            return Err("program exceeds 8388608 vector elements".into());
        }
        Ok(())
    }
}
