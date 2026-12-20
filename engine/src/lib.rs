//! Host-independent, incremental numeric programs. The host supplies time
//! and named inputs. Branch by cloning an Engine; computed buffers stay shared.
mod edit;
mod math;
mod plan;
mod strict;
pub use strict::parse_unique;
#[cfg(test)]
mod tests;
use plan::{Key, Plan};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub type Inputs = BTreeMap<String, f64>;
pub type Outputs = BTreeMap<String, Vec<f64>>;
type Buffer = Arc<Vec<f64>>;

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Node {
    op: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    values: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Program {
    version: u32,
    size: usize,
    nodes: BTreeMap<String, Node>,
    outputs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    next: BTreeMap<String, String>,
}

struct Compiled {
    program: Program,
    plan: Plan,
}

#[derive(Default, Clone)]
pub struct Engine {
    live: Option<Arc<Compiled>>,
    cache: BTreeMap<Key, Buffer>,
    state: Inputs,
    revision: u64,
    evaluated: usize,
}

#[derive(Debug, Serialize)]
pub struct Receipt {
    pub revision: u64,
    pub reused: usize,
    pub changed: usize,
    pub removed: usize,
}

impl Engine {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn evaluated(&self) -> usize {
        self.evaluated
    }
    pub fn state(&self) -> &Inputs {
        &self.state
    }
    fn current(&self) -> Result<&Compiled, String> {
        self.live
            .as_deref()
            .ok_or_else(|| "no program loaded".into())
    }
    pub fn export(&self) -> Result<String, String> {
        serde_json::to_string(&self.current()?.program).map_err(|e| e.to_string())
    }
    pub fn inspect(&self) -> Result<Value, String> {
        let c = self.current()?;
        let keys: BTreeMap<_, _> = c
            .plan
            .keys
            .iter()
            .map(|(id, key)| (id, edit::hex(key)))
            .collect();
        Ok(
            json!({"revision":self.revision,"definitions":keys,"inputs":c.plan.inputs,"clock":c.plan.clock,
                  "state":self.state,"outputs":c.program.outputs,"evaluated":self.evaluated}),
        )
    }
    pub fn load_str(&mut self, source: &str) -> Result<Receipt, String> {
        self.replace(self.revision, source)
    }
    /// Atomic structural edit. Slot names preserve live values, even if the
    /// initializer changes. Removed slots and unreachable caches are released.
    pub fn replace(&mut self, expected: u64, source: &str) -> Result<Receipt, String> {
        if expected != self.revision {
            return Err(format!("stale revision; current {}", self.revision));
        }
        if source.len() > 1024 * 1024 {
            return Err("program exceeds 1 MiB".into());
        }
        let program: Program = parse_unique(source.as_bytes()).map_err(|e| e.to_string())?;
        if serde_json::to_vec(&program)
            .map_err(|e| e.to_string())?
            .len()
            > 1024 * 1024
        {
            return Err("canonical program exceeds 1 MiB".into());
        }
        let plan = Plan::compile(&program)?;
        let old = self.live.as_ref().map(|c| &c.plan.keys);
        let prior: BTreeSet<_> = old.into_iter().flat_map(|m| m.values()).copied().collect();
        let next: BTreeSet<_> = plan.keys.values().copied().collect();
        let reused = plan.keys.values().filter(|k| prior.contains(*k)).count();
        let removed = prior.difference(&next).count();
        let changed = plan.keys.len() - reused;
        if self
            .live
            .as_ref()
            .is_none_or(|c| c.program != program || c.plan.keys != plan.keys)
        {
            self.revision += 1;
            self.cache.retain(|k, _| next.contains(k));
            self.state.retain(|k, _| plan.state.contains(k));
            for n in program.nodes.values().filter(|n| n.op == "state") {
                self.state
                    .entry(n.name.clone().unwrap())
                    .or_insert(n.value.unwrap());
            }
            self.live = Some(Arc::new(Compiled { program, plan }));
            self.evaluated = 0;
        }
        Ok(Receipt {
            revision: self.revision,
            reused,
            changed,
            removed,
        })
    }
    /// Preview without advancing state.
    pub fn frame(&mut self, time: f64, inputs: &Inputs) -> Result<Outputs, String> {
        self.run(time, inputs, false)
    }
    /// Return the pre-step outputs and commit all next values simultaneously.
    pub fn step(&mut self, time: f64, inputs: &Inputs) -> Result<Outputs, String> {
        self.run(time, inputs, true)
    }
    fn run(&mut self, time: f64, inputs: &Inputs, advance: bool) -> Result<Outputs, String> {
        let c = self.current()?;
        if !time.is_finite() || inputs.values().any(|v| !v.is_finite()) {
            return Err("time and inputs must be finite".into());
        }
        if c.plan.inputs.iter().ne(inputs.keys()) {
            return Err(format!("expected inputs {:?}", c.plan.inputs));
        }
        let mut frame = Frame {
            values: BTreeMap::new(),
            dirty: BTreeSet::new(),
            old: &self.cache,
        };
        for id in &c.plan.order {
            let n = &c.program.nodes[id];
            let value = match n.op.as_str() {
                "input" => Some(inputs[n.name.as_ref().unwrap()]),
                "time" => Some(time),
                "state" => Some(self.state[n.name.as_ref().unwrap()]),
                _ => n.value,
            };
            frame
                .compute(c, id, value)
                .map_err(|e| format!("{id}: {e}"))?;
        }
        let read = |id: &String| &frame.values[&c.plan.keys[id]];
        let outputs = c
            .program
            .outputs
            .iter()
            .map(|(name, id)| (name.clone(), read(id).as_ref().clone()))
            .collect();
        if advance {
            self.state = c
                .program
                .next
                .iter()
                .map(|(slot, id)| (slot.clone(), read(id)[0]))
                .collect();
        }
        self.evaluated = frame.dirty.len();
        self.cache = frame.values;
        Ok(outputs)
    }
}

struct Frame<'a> {
    old: &'a BTreeMap<Key, Buffer>,
    values: BTreeMap<Key, Buffer>,
    dirty: BTreeSet<Key>,
}

impl Frame<'_> {
    fn compute(&mut self, c: &Compiled, id: &str, scalar: Option<f64>) -> Result<(), String> {
        let key = c.plan.keys[id];
        if self.values.contains_key(&key) {
            return Ok(());
        }
        let node = &c.program.nodes[id];
        let deps: Vec<_> = node.args.iter().map(|arg| c.plan.keys[arg]).collect();
        if let Some(old) = self.old.get(&key)
            && scalar.is_none_or(|x| x.to_bits() == old[0].to_bits())
            && deps.iter().all(|d| !self.dirty.contains(d))
        {
            self.values.insert(key, old.clone());
            return Ok(());
        }
        let result = if let Some(data) = &node.values {
            data.clone()
        } else if let Some(value) = scalar {
            vec![value]
        } else {
            let args: Vec<_> = deps.iter().map(|d| self.values[d].as_slice()).collect();
            math::evaluate(&node.op, &args, c.program.size)?
        };
        self.values.insert(key, Arc::new(result));
        self.dirty.insert(key);
        Ok(())
    }
}

pub fn summarize(outputs: &Outputs) -> Value {
    let mut stats = json!({});
    for (name, data) in outputs {
        stats[name] = json!({"len":data.len(),"min":data.iter().copied().reduce(f64::min),"max":data.iter().copied().reduce(f64::max)});
    }
    stats
}

pub fn guide() -> Value {
    let ops: BTreeMap<_, _> = math::OPS.iter().map(|op| (*op, math::arity(op))).collect();
    json!({"format":".holo","version":1,"operators_by_arity":ops,
      "nodes":"const(value), data(values of length size), time (seconds), input(name), state(name,value), or op with args referencing node IDs. u is inclusive 0..1, index starts at zero. Scalars broadcast.",
      "cli":"holo eval FILE --inputs '{}' --inspect; --png FILE for x/y/z, --wav FILE for audio. holo live takes one JSON request per line.",
      "live":["load: revision + program","inspect: definition addresses, state and inputs","patch: edit {expect:{id:address or null},nodes:{id:replacement or null}}","sample: time, inputs, advance (default false)","export: program","checkpoint: current state as initializers"],
      "feedback":"next maps every state slot name to a scalar node ID. frame previews; step advances simultaneously after sampling.",
      "limits":{"bytes":1048576,"nodes":512,"outputs":32,"size":1048576,"vector_elements":8388608},
      "example":{"version":1,"size":64,"nodes":{"a":{"op":"u"},"w":{"op":"sin","args":["a"]}},"outputs":{"signal":"w"}}})
}
